//! Every option the parser accepts (`args::allowed`) shows in the help.

use std::process::Command;

fn help(args: &[&str]) -> String {
    let out = Command::new(env!("CARGO_BIN_EXE_critique"))
        .args(args)
        .arg("--help")
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8_lossy(&out.stdout).into_owned()
}

#[test]
fn help_lists_the_git_diff_options() {
    for prefix in [&[][..], &["me"][..]] {
        let cmd = |name: &'static str| [prefix, &[name]].concat();
        let review = help(&cmd("review"));
        for flag in [
            "--git",
            "--diff",
            "--diff-conversations",
            "--list-diff-conversations",
        ] {
            assert!(
                review.contains(&format!("      {flag}\n")),
                "review {flag}: {review}"
            );
        }
        for name in ["list", "status"] {
            let text = help(&cmd(name));
            for flag in ["--git", "--diff"] {
                assert!(
                    text.contains(&format!("      {flag}\n")),
                    "{name} {flag}: {text}"
                );
            }
        }
    }
}
