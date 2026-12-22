//! Live end-to-end tests against the REAL claude CLI (no mocks).
//!
//! They spend real usage, so they only run with HQ_LIVE=1:
//!   set HQ_LIVE=1 && cargo test --test live_claude -- --test-threads=1 --nocapture
//! Every run uses --model haiku, a fresh temp working folder, and NOTCH_DIR
//! pointed at a temp folder so a real one never sees test sessions.

use hq_lib::bridge::{default_claude_path, Conversation, Decision, Event, Sink, SpawnOpts};
use std::path::PathBuf;
use std::sync::mpsc::{channel, Receiver};
use std::sync::Arc;
use std::time::{Duration, Instant};

fn live() -> bool {
    std::env::var("HQ_LIVE").map(|v| v == "1").unwrap_or(false)
}

fn workdir(name: &str) -> (PathBuf, PathBuf) {
    // Not under %TEMP% so the sessions show in HQ's default list during QA.
    let base = std::env::var("HQ_TEST_ROOT").map(PathBuf::from).unwrap_or_else(|_| std::env::temp_dir());
    let d = base.join(format!("hq-live-{name}-{}", std::process::id()));
    let notch = d.join("notch");
    std::fs::create_dir_all(&notch).unwrap();
    (d, notch)
}

fn start(cwd: &std::path::Path, notch: &std::path::Path, resume: Option<String>) -> (Conversation, Receiver<Event>) {
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let sink: Sink = Arc::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    let opts = SpawnOpts {
        exe: default_claude_path(),
        cwd: cwd.to_path_buf(),
        resume,
        model: Some("haiku".into()),
        env: vec![("NOTCH_DIR".into(), notch.display().to_string())],
        ..Default::default()
    };
    (Conversation::spawn(opts, sink).expect("spawn claude"), rx)
}

/// Collect events until a Result (or Exited), answering permissions with `on_perm`.
fn turn(conv: &Conversation, rx: &Receiver<Event>, secs: u64, mut on_perm: impl FnMut(&Event) -> Option<Decision>) -> Vec<Event> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    let mut out = vec![];
    while Instant::now() < deadline {
        let Ok(e) = rx.recv_timeout(Duration::from_millis(250)) else { continue };
        if let Event::Permission { request_id, .. } = &e {
            if let Some(d) = on_perm(&e) {
                conv.answer(request_id, d).expect("answer");
            }
        }
        let done = matches!(e, Event::Result { .. } | Event::Exited { .. });
        out.push(e);
        if done {
            break;
        }
    }
    out
}

fn final_text(evs: &[Event]) -> String {
    evs.iter()
        .find_map(|e| if let Event::Result { text, .. } = e { Some(text.clone()) } else { None })
        .unwrap_or_default()
}

#[test]
fn pong_permission_resume_and_stop() {
    if !live() {
        eprintln!("skipped: set HQ_LIVE=1 to run the live claude tests");
        return;
    }
    let (cwd, notch) = workdir("main");
    let (conv, rx) = start(&cwd, &notch, None);

    // 1. pong, streamed.
    conv.send_user("Reply with exactly: pong").unwrap();
    let evs = turn(&conv, &rx, 120, |_| None);
    let deltas: String = evs.iter().filter_map(|e| if let Event::TextDelta { text } = e { Some(text.as_str()) } else { None }).collect();
    let sid = evs.iter().find_map(|e| if let Event::Init { session_id, .. } = e { Some(session_id.clone()) } else { None });
    let res = final_text(&evs);
    println!("1 pong: deltas={deltas:?} result={res:?} session={sid:?}");
    assert!(res.to_lowercase().contains("pong"), "result was {res:?}");
    assert!(deltas.to_lowercase().contains("pong"), "streamed deltas were {deltas:?}");
    let sid = sid.expect("init session id");

    // 2. Same process, second turn: a Write that needs permission, approved by us.
    conv.send_user("Use the Write tool to create the file hq-probe.txt in the current folder containing exactly: ok. Do nothing else.").unwrap();
    let mut asked = 0;
    let evs = turn(&conv, &rx, 120, |e| {
        if let Event::Permission { tool, .. } = e {
            asked += 1;
            println!("2 permission asked for {tool}");
            Some(Decision::Allow { answers: None })
        } else {
            None
        }
    });
    let wrote = std::fs::read_to_string(cwd.join("hq-probe.txt")).unwrap_or_default();
    let tools: Vec<String> = evs.iter().filter_map(|e| if let Event::Tool { summary, .. } = e { Some(summary.clone()) } else { None }).collect();
    println!("2 tools={tools:?} asked={asked} file={wrote:?}");
    assert!(asked >= 1, "expected a permission request");
    assert_eq!(wrote.trim(), "ok");
    assert!(tools.iter().any(|t| t.starts_with("Write")));

    // 3. Stop: interrupt a long answer.
    conv.send_user("Count from 1 to 400, one number per line, no other text.").unwrap();
    let t0 = Instant::now();
    let mut stopped_at = None;
    let mut evs = vec![];
    while t0.elapsed() < Duration::from_secs(90) {
        let Ok(e) = rx.recv_timeout(Duration::from_millis(200)) else { continue };
        if stopped_at.is_none() && matches!(e, Event::TextDelta { .. }) {
            conv.interrupt().unwrap();
            stopped_at = Some(Instant::now());
        }
        let done = matches!(e, Event::Result { .. } | Event::Exited { .. });
        evs.push(e);
        if done {
            break;
        }
    }
    let stop_secs = stopped_at.map(|s| s.elapsed().as_secs_f32());
    let res = evs.iter().rev().find(|e| matches!(e, Event::Result { .. })).cloned();
    println!("3 stop: interrupt->result {stop_secs:?}s, result={res:?}");
    assert!(stopped_at.is_some(), "never streamed text to interrupt");
    assert!(res.is_some(), "no result after interrupt");
    assert!(!conv.is_busy());
    conv.kill();

    // 4. Resume in a NEW process: it must remember turn 1.
    let (conv2, rx2) = start(&cwd, &notch, Some(sid.clone()));
    conv2.send_user("What single word did you reply with in your very first answer in this conversation? Answer with just that word.").unwrap();
    let evs = turn(&conv2, &rx2, 120, |_| None);
    let res = final_text(&evs);
    let sid2 = evs.iter().find_map(|e| if let Event::Result { session_id, .. } = e { Some(session_id.clone()) } else { None });
    println!("4 resume: result={res:?} session={sid2:?} (was {sid})");
    assert!(res.to_lowercase().contains("pong"), "resume lost context: {res:?}");
    conv2.kill();
}

#[test]
fn crash_before_result_is_reported() {
    // Not a claude run: a real program that exits non-zero right away stands in
    // for a CLI crash, to prove HQ reports it instead of hanging.
    let (cwd, _) = workdir("crash");
    let (tx, rx) = channel();
    let tx = std::sync::Mutex::new(tx);
    let sink: Sink = Arc::new(move |e| {
        let _ = tx.lock().unwrap().send(e);
    });
    let exe = PathBuf::from(std::env::var("SystemRoot").unwrap_or("C:\\Windows".into())).join("System32").join("where.exe");
    let conv = Conversation::spawn(SpawnOpts { exe, cwd, ..Default::default() }, sink).unwrap();
    let _ = conv.send_user("hi");
    let mut exited = None;
    let t0 = Instant::now();
    while t0.elapsed() < Duration::from_secs(20) {
        if let Ok(e @ Event::Exited { .. }) = rx.recv_timeout(Duration::from_millis(200)) {
            exited = Some(e);
            break;
        }
    }
    println!("crash: {exited:?}");
    match exited {
        Some(Event::Exited { code, .. }) => assert_ne!(code, Some(0)),
        x => panic!("no Exited event: {x:?}"),
    }
    assert!(!conv.is_alive());
    assert!(conv.send_user("again").is_err());
}
