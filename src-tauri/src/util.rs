//! Small helpers shared by the tab, phone and web code.

use sha2::{Digest, Sha256};
use std::path::Path;
use std::process::Command;

/// `n` random bytes from the operating system, as hex.
pub fn rand_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    getrandom::fill(&mut b).expect("the system random source failed");
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// A code people can type: no 0/O, 1/I/L.
pub fn rand_code(n: usize) -> String {
    const A: &[u8] = b"23456789ABCDEFGHJKMNPQRSTUVWXYZ";
    let mut out = String::new();
    while out.len() < n {
        let mut b = [0u8; 1];
        getrandom::fill(&mut b).expect("the system random source failed");
        // 31 letters: drop the top bytes so every letter is equally likely.
        if (b[0] as usize) < 256 / A.len() * A.len() {
            out.push(A[b[0] as usize % A.len()] as char);
        }
    }
    out
}

pub fn sha_hex(s: &str) -> String {
    Sha256::digest(s.as_bytes()).iter().map(|x| format!("{x:02x}")).collect()
}

/// Compare without leaking where the first difference is.
pub fn same(a: &str, b: &str) -> bool {
    a.len() == b.len() && a.bytes().zip(b.bytes()).fold(0u8, |d, (x, y)| d | (x ^ y)) == 0
}

pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// Write through a temp file, so a crash never leaves half a file behind.
pub fn write_atomic(p: &Path, text: &str) -> Result<(), String> {
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
    }
    let tmp = p.with_extension(format!("{}.tmp", rand_hex(4)));
    std::fs::write(&tmp, text).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, p).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        e.to_string()
    })
}

/// True for a path that may live on another computer: `\\host\share`, `//host/share`,
/// `\\?\UNC\...`, a device path. On Windows just looking at one sends your login hash to that
/// host, so paths that come from a tab, a reply or a phone are checked before touching the disk.
pub fn network_path(p: &str) -> bool {
    let s = p.trim().trim_matches('"').trim().replace('/', "\\");
    if s.starts_with(r"\??\") {
        return true;
    }
    let Some(rest) = s.strip_prefix(r"\\") else { return false };
    // \\?\C:\... is a plain local path in its long form.
    match rest.strip_prefix(r"?\") {
        Some(local) => {
            let b = local.as_bytes();
            !(b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':')
        }
        None => true,
    }
}

/// A command that never flashes a console window on Windows.
pub fn quiet(exe: &Path) -> Command {
    #[allow(unused_mut)]
    let mut c = Command::new(exe);
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        c.creation_flags(0x0800_0000);
    }
    c
}

pub fn url_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' => match b.get(i + 1..i + 3).and_then(|h| std::str::from_utf8(h).ok()).and_then(|h| u8::from_str_radix(h, 16).ok()) {
                Some(v) => {
                    out.push(v);
                    i += 3;
                    continue;
                }
                None => out.push(b'%'),
            },
            b'+' => out.push(b' '),
            c => out.push(c),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// One value out of `a=1&b=2`.
pub fn query(q: &str, key: &str) -> Option<String> {
    q.split('&').filter_map(|kv| kv.split_once('=')).find(|(k, _)| *k == key).map(|(_, v)| url_decode(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn network_paths() {
        for p in [r"\\h\s", "//h/s", r"\/h/s", r"\\?\UNC\h\s", r"\\?\unc\h\s", r"\\.\pipe\x", r"\??\UNC\h\s", " //h/s", "\"//h/s\"", r"\\?\GLOBALROOT\x"] {
            assert!(network_path(p), "{p}");
        }
        for p in ["C:/a", r"C:\a\\b", "/home/me/a.png", "~/x", "", r"\\?\C:\a", "a//b"] {
            assert!(!network_path(p), "{p}");
        }
    }

    #[test]
    fn helpers() {
        assert_eq!(rand_hex(8).len(), 16);
        assert_ne!(rand_hex(8), rand_hex(8));
        let c = rand_code(8);
        assert!(c.len() == 8 && !c.contains(['0', 'O', '1', 'I', 'L']));
        assert_eq!(sha_hex("abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
        assert!(same("ab", "ab") && !same("ab", "ac") && !same("ab", "abc"));
        assert_eq!(query("a=1&p=C%3A%2Fx+y%25&z", "p").unwrap(), "C:/x y%");
        assert_eq!(url_decode("100%"), "100%");
        assert_eq!(url_decode("%é"), "%é");
    }
}
