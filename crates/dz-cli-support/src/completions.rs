//! Shell completion scripts registered for a binary and a link to it
//! (`worklog` and `wl`, `markdown-surgeon` and `md`): clap_complete only
//! registers the name it generates for.

use clap_complete::Shell;

/// Completion script of `cmd` for `bin`, also registered for `alias`.
pub fn generate(shell: Shell, cmd: &mut clap::Command, bin: &str, alias: &str) -> String {
    let mut out = Vec::new();
    clap_complete::generate(shell, cmd, bin, &mut out);
    let script = String::from_utf8_lossy(&out).into_owned();
    let registers = |line: &str, start: &str| {
        let t = line.trim_start();
        t.starts_with(start) && t.ends_with(&format!(" {bin}"))
    };
    let lines = |f: &dyn Fn(&str) -> bool| {
        script
            .lines()
            .map(|l| {
                if f(l) {
                    format!("{l} {alias}\n")
                } else {
                    format!("{l}\n")
                }
            })
            .collect::<String>()
    };
    match shell {
        // The generated function keys on the command word it is given ($1).
        Shell::Bash => lines(&|l| registers(l, "complete -F ")),
        // compinit reads the names on the first line of a file in $fpath.
        Shell::Zsh => lines(&|l| l == format!("#compdef {bin}") || registers(l, "compdef ")),
        // fish loads `<name>.fish` for the name typed: install the script
        // under both names.
        Shell::Fish => format!("{script}complete -c {alias} -w {bin}\n"),
        Shell::Elvish => format!(
            "{script}set edit:completion:arg-completer[{alias}] = $edit:completion:arg-completer[{bin}]\n"
        ),
        Shell::PowerShell => script.replace(
            &format!("-CommandName '{bin}'"),
            &format!("-CommandName '{bin}', '{alias}'"),
        ),
        _ => script,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    fn script(shell: Shell) -> String {
        let mut cmd = clap::Command::new("my-tool")
            .subcommand(clap::Command::new("start"))
            .subcommand(clap::Command::new("stop"));
        generate(shell, &mut cmd, "my-tool", "mt")
    }

    fn has(shell: &str) -> bool {
        Command::new(shell).arg("-c").arg("true").output().is_ok()
    }

    #[test]
    fn bash_registers_both_names() {
        let s = script(Shell::Bash);
        if !has("bash") {
            assert!(s.contains("-o default my-tool mt\n"), "{s}");
            return;
        }
        let out = Command::new("bash")
            .args(["-c", r#"eval "$1"; complete -p my-tool mt"#, "_", &s])
            .output()
            .unwrap();
        assert!(out.status.success(), "{out:?}");
    }

    #[test]
    fn zsh_registers_both_names() {
        let s = script(Shell::Zsh);
        assert_eq!(s.lines().next(), Some("#compdef my-tool mt"));
        assert!(s.contains("    compdef _my-tool my-tool mt\n"), "{s}");
        if !has("zsh") {
            return;
        }
        let dir = tempfile::TempDir::new().unwrap();
        let dump = dir.path().join("zcompdump").to_string_lossy().into_owned();
        let out = Command::new("zsh")
            .args([
                "-f",
                "-c",
                r#"autoload -U compinit; compinit -u -d "$2"; eval "$1"; print -r -- "$_comps[my-tool] $_comps[mt]""#,
                "_",
                &s,
                &dump,
            ])
            .output()
            .unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "_my-tool _my-tool\n",
            "{out:?}"
        );
    }

    #[test]
    fn fish_completes_the_alias() {
        let s = script(Shell::Fish);
        assert!(s.ends_with("complete -c mt -w my-tool\n"), "{s}");
        if !has("fish") {
            return;
        }
        let out = Command::new("fish")
            .args([
                "--no-config",
                "-c",
                "echo $argv[1] | source; complete -C 'mt st'",
            ])
            .arg(&s)
            .output()
            .unwrap();
        let listed = String::from_utf8_lossy(&out.stdout);
        assert!(
            listed.contains("start") && listed.contains("stop"),
            "{out:?}"
        );
    }

    #[test]
    fn elvish_and_powershell_register_both_names() {
        assert!(script(Shell::Elvish).ends_with(
            "set edit:completion:arg-completer[mt] = $edit:completion:arg-completer[my-tool]\n"
        ));
        assert!(script(Shell::PowerShell).contains("-CommandName 'my-tool', 'mt' "));
    }
}
