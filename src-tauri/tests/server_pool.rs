//! A browser opens several connections at once and keeps them open, and each one holds a thread.
//! The stock tiny_http 0.12.0 pool counted threads it had already woken as free, so a burst left
//! some connections in the queue forever and the page never finished loading.
#[allow(dead_code)]
#[path = "../vendor/tiny_http/src/util/task_pool.rs"]
mod task_pool;

use std::sync::{mpsc, Arc, Condvar, Mutex};
use std::time::Duration;

#[test]
fn a_burst_of_connections_all_get_a_thread() {
    const BURST: usize = 8;
    for round in 0..20 {
        let pool = task_pool::TaskPool::new();
        std::thread::sleep(Duration::from_millis(30)); // let the first threads go idle
        let open = Arc::new((Mutex::new(true), Condvar::new()));
        let (started, seen) = mpsc::channel();
        for _ in 0..BURST {
            let (open, started) = (open.clone(), started.clone());
            pool.spawn(Box::new(move || {
                let _ = started.send(());
                let mut held = open.0.lock().unwrap();
                while *held {
                    held = open.1.wait(held).unwrap();
                }
            }));
        }
        let running = (0..BURST).take_while(|_| seen.recv_timeout(Duration::from_secs(3)).is_ok()).count();
        *open.0.lock().unwrap() = false;
        open.1.notify_all();
        assert_eq!(running, BURST, "round {round}: some connections never got a thread");
    }
}
