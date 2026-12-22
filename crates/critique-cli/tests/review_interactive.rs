//! `review` answers item by item: the first item and its prompt are shown
//! before any answer is written, while stdin stays open (a terminal).

use std::io::{Read, Write};
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::sync::mpsc;
use std::time::Duration;

/// `critique review doc.md` in `dir`, returned once its first prompt shows.
fn review_until_prompt(dir: &Path) -> (Child, String) {
    let mut child = Command::new(env!("CARGO_BIN_EXE_critique"))
        .args(["review", "--color", "never", "doc.md"])
        .current_dir(dir)
        .env("HOME", dir)
        .env_remove("XDG_CONFIG_HOME")
        .env_remove("CRITIQUE_COMPAT_DZ_REVIEW")
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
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
    (child, String::from_utf8_lossy(&seen).into_owned())
}

#[test]
fn review_prompts_before_stdin_is_closed() {
    let dir = tempfile::TempDir::new().unwrap();
    std::fs::write(dir.path().join("doc.md"), "Text {++added++} here.\n").unwrap();
    let (mut child, seen) = review_until_prompt(dir.path());
    assert!(seen.contains("added"));
    let mut stdin = child.stdin.take().unwrap();
    stdin.write_all(b"a\n").unwrap();
    drop(stdin);
    assert!(child.wait().unwrap().success());
    assert_eq!(
        std::fs::read_to_string(dir.path().join("doc.md")).unwrap(),
        "Text added here.\n"
    );
}

/// The answers apply to the text read before the first prompt: writing it
/// back would drop what an editor saved in the meantime.
#[test]
fn review_keeps_a_file_changed_while_it_waits() {
    // `a` ends the file, `a` then `q` quits: both write the answers.
    for answers in ["a\n", "a\nq\n"] {
        let dir = tempfile::TempDir::new().unwrap();
        let doc = dir.path().join("doc.md");
        std::fs::write(&doc, "Text {++added++} here.\n\n{++more++}\n").unwrap();
        let (mut child, _) = review_until_prompt(dir.path());
        let edited = "Text {++added++} here.\n\n{++more++}\n\nSaved by an editor.\n";
        std::fs::write(&doc, edited).unwrap();
        let mut stdin = child.stdin.take().unwrap();
        stdin.write_all(answers.as_bytes()).unwrap();
        drop(stdin);
        let out = child.wait_with_output().unwrap();
        assert_eq!(std::fs::read_to_string(&doc).unwrap(), edited);
        assert_eq!(out.status.code(), Some(1), "{out:?}");
        assert_eq!(
            String::from_utf8_lossy(&out.stderr),
            "error: invalid_args\ndoc.md changed during the review: its answers were not applied, run review again\n"
        );
    }
}
