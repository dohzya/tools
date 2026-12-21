//! `review` answers item by item: the first item and its prompt are shown
//! before any answer is written, while stdin stays open (a terminal).

use std::io::{Read, Write};
use std::process::{Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

#[test]
fn review_prompts_before_stdin_is_closed() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("doc.md"), "Text {++added++} here.\n").unwrap();
    let mut child = Command::new(env!("CARGO_BIN_EXE_critique"))
        .args(["review", "--color", "never", "doc.md"])
        .current_dir(dir.path())
        .env("HOME", dir.path())
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CRITIQUE_COMPAT_DZ_REVIEW")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let mut stdout = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        let mut buf = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut buf) {
            if n == 0 || tx.send(buf[..n].to_vec()).is_err() {
                break;
            }
        }
    });
    let mut seen = Vec::new();
    let prompted = loop {
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(chunk) => {
                seen.extend(chunk);
                if String::from_utf8_lossy(&seen).contains("Action") {
                    break true;
                }
            }
            Err(_) => break false,
        }
    };
    if !prompted {
        let _ = child.kill();
        let _ = child.wait();
        panic!(
            "no prompt while stdin is open, got: {:?}",
            String::from_utf8_lossy(&seen)
        );
    }
    assert!(String::from_utf8_lossy(&seen).contains("added"));
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"a\n").unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("doc.md")).unwrap(),
        "Text added here.\n"
    );
}
