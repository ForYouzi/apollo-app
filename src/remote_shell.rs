//! The shell a person uses: for agents on another machine, and for the lines of their own keys.

pub fn check(commands: &[String]) -> Vec<String> {
    let posix = "for c; do unalias -- \"$c\" 2>/dev/null; command -v \"$c\" >/dev/null 2>&1 && printf 'apollo-has:%s\\n' \"$c\"; done; printf '\\napollo-check-complete\\n'";
    in_shell(posix, "for c in $argv[2..]; command -v $c >/dev/null 2>&1; and printf 'apollo-has:%s\\n' $c; end; printf '\\napollo-check-complete\\n'", posix, commands.to_vec())
}

pub fn launch(command: Vec<String>) -> Vec<String> {
    let take = if command.iter().any(|word| word.contains('\\')) { TAKE_WORDS } else { "" };
    in_shell(&format!("{take}\"$@\"; exec \"$0\" -li"), "set -e APOLLO_WORDS; command $argv[2..]; exec $argv[1] -li", &format!("{take}\"$@\"; exec \"${{SHELL:-sh}}\" -i"), command)
}

/// The words of a command, quoted for a shell, when one has a backslash. As arguments they would be
/// others on Windows: see `LINE`. Fish has no such shell, and takes the arguments. Only the script of
/// such a command reads it, and that always comes with it.
const WORDS: &str = "APOLLO_WORDS";
const TAKE_WORDS: &str = r#"[ -z "$APOLLO_WORDS" ] || eval "set -- $APOLLO_WORDS"; unset APOLLO_WORDS; "#;

/// The variable that goes with what `launch` made of a command. None: its arguments arrive as they are.
pub fn variable(argv: &[String]) -> Option<(String, String)> {
    let words = argv.get(4..).filter(|words| words.iter().any(|word| word.contains('\\')) && launch(words.to_vec()) == argv)?;
    Some((WORDS.into(), words.iter().map(|word| format!("'{}'", word.replace('\'', r"'\''"))).collect::<Vec<_>>().join(" ")))
}

/// The variable that a person's line comes in, gone before the line runs. As an argument it would be
/// another one on Windows: Git's sh reads `\\` there as one backslash.
pub const LINE: &str = "APOLLO_LINE";
const TAKE: &str = r#"set -- "$APOLLO_LINE"; unset APOLLO_LINE; "#;
const TAKE_IN_FISH: &str = "set -l line $APOLLO_LINE; set -e APOLLO_LINE; ";

/// The line in `LINE`, as if typed in the person's shell. It ends with the line.
pub fn line() -> Vec<String> {
    let posix = format!("{TAKE}eval \"$1\"");
    in_shell(&posix, &format!("{TAKE_IN_FISH}eval $line"), &posix, Vec::new())
}

/// Before it, a shell may greet, or complain that it has no terminal.
const LINE_STARTS: &str = "\napollo-line-starts\n";

/// The same without a terminal, for what it writes (`written`).
pub fn background() -> Vec<String> {
    let script = |take: &str, eval: &str| format!("{take}printf '\\napollo-line-starts\\n'; printf '\\napollo-line-starts\\n' >&2; {eval}");
    // Around it, or bash says "logout" when the line ends itself.
    let posix = script(TAKE, "(eval \"$1\")");
    in_shell(&posix, &script(TAKE_IN_FISH, "eval $line"), &posix, Vec::new())
}

/// What a line in the background wrote, without what its shell said before.
pub fn written(output: &str) -> &str {
    output.split_once(LINE_STARTS).map_or(output, |(_, own)| own)
}

/// Select the shell there, not the viewer's shell. The core may have started
/// with only the SSH session's minimal PATH; load login and interactive profiles
/// before checking or launching. Only our fixed scripts become shell source.
fn in_shell(posix: &str, fish: &str, fallback: &str, args: Vec<String>) -> Vec<String> {
    let quote = |s: &str| s.replace('\'', "'\\''");
    let script = format!(
        r#"shell=${{SHELL:-/bin/sh}}
case "${{shell##*/}}" in
  fish) exec "$shell" -lic '{}' "$shell" "$@" ;;
  sh|bash|zsh|dash|ksh) exec "$shell" -lic '{}' "$shell" "$@" ;;
  *) exec sh -c '{}' sh "$@" ;;
esac"#,
        quote(fish),
        quote(posix),
        quote(fallback),
    );
    // Keep the command at argv[4..]: the Windows fallback reads it there when
    // sh is unavailable. Passing it separately also preserves literal arguments.
    let mut argv = vec!["sh".into(), "-c".into(), script, "sh".into()];
    argv.extend(args);
    argv
}

/// With the sh that a test on a real core has, on Windows that of Git.
#[cfg(test)]
#[test]
fn a_line_with_backslashes_and_quotes_runs_as_it_was_written() {
    const TEXT: &str = r#"printf '%s\n' '\\server\share' "it's \"so\"" "[$APOLLO_LINE]" 'C:\a\\b'"#;
    for argv in [line(), background()] {
        let out = std::process::Command::new(crate::on_core::sh()).args(&argv[1..]).env("SHELL", "/bin/sh").env("HOME", crate::test_tmp()).env(LINE, TEXT).output().unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        assert!(said.ends_with("\\\\server\\share\nit's \"so\"\n[]\nC:\\a\\\\b\n"), "{said:?} {:?}", String::from_utf8_lossy(&out.stderr));
    }
}

/// The first message to an agent, the same way.
#[cfg(test)]
#[test]
fn a_command_with_backslashes_and_quotes_starts_as_it_was_written() {
    let words = ["printf", r"%s\n", r"\\server\share", r#"it's "so" $HOME"#, r"C:\a\\b\", "", "next\nline"].map(String::from).to_vec();
    let argv = launch(words);
    let (name, value) = variable(&argv).unwrap();
    // As over a line to Windows, where Git's sh has read the arguments.
    let read: Vec<_> = argv[1..4].iter().cloned().chain(argv[4..].iter().map(|word| word.replace(r"\\", r"\"))).collect();
    for args in [&argv[1..], &read[..]] {
        let out = std::process::Command::new(crate::on_core::sh()).args(args).env("SHELL", "/bin/sh").env("HOME", crate::test_tmp()).env(&name, &value).stdin(std::process::Stdio::null()).output().unwrap();
        let said = String::from_utf8(out.stdout).unwrap();
        assert!(said.contains("\\\\server\\share\nit's \"so\" $HOME\nC:\\a\\\\b\\\n\nnext\nline\n"), "{said:?} {:?}", String::from_utf8_lossy(&out.stderr));
    }
    let plain = launch(vec!["printf".into(), "%s".into(), "it's / so".into()]);
    assert_eq!(variable(&plain), None, "nothing to save");
    // Somebody else's variable of that name is none of its business.
    let out = std::process::Command::new(crate::on_core::sh()).args(&plain[1..]).env("SHELL", "/bin/sh").env("HOME", crate::test_tmp()).env(&name, "echo no; echo no").stdin(std::process::Stdio::null()).output().unwrap();
    let said = String::from_utf8_lossy(&out.stdout).into_owned();
    assert!(said.contains("it's / so") && !said.contains("no"), "{said:?}");
    assert_eq!(variable(&["sh".into(), "-c".into(), r"printf '\\'".into(), "sh".into(), r"\\".into()]), None, "a command of somebody else");
}

#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use std::path::PathBuf;
    use std::process::{Command, Output, Stdio};
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct Home(PathBuf);

    impl Home {
        fn new() -> Self {
            use std::os::unix::fs::PermissionsExt;
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!("apollo-shell-{}-{} 'home", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed)));
            std::fs::create_dir_all(dir.join("agent bin")).unwrap();
            let login = "export APOLLO_TEST_LOGIN=loaded\nexport APOLLO_TEST_BIN=\"$HOME/agent bin\"\n";
            let interactive = "export PATH=\"$APOLLO_TEST_BIN:$PATH\"\nprintf 'rc greeting without newline'\nsleep 0.1\nfixture_function() { :; }\nalias missing_agent='printf alias'\n";
            for (file, text) in [
                (".zprofile", login.to_owned()),
                (".zshrc", interactive.to_owned()),
                (".bash_profile", format!("{login}. \"$HOME/.bashrc\"\n")),
                (".bashrc", format!("case $- in *i*) ;; *) return;; esac\n{interactive}")),
            ] {
                std::fs::write(dir.join(file), text).unwrap();
            }
            let agent = dir.join("agent bin/fixture_agent");
            std::fs::write(&agent, "#!/bin/sh\nprintf '<%s>\\n' \"$APOLLO_TEST_LOGIN\" \"$@\"\n").unwrap();
            std::fs::set_permissions(agent, std::fs::Permissions::from_mode(0o755)).unwrap();
            Self(dir)
        }

        fn run(&self, argv: Vec<String>, shell: Option<&str>) -> Output { self.command(argv, shell).output().unwrap() }

        fn command(&self, argv: Vec<String>, shell: Option<&str>) -> Command {
            let mut cmd = Command::new(&argv[0]);
            cmd.args(&argv[1..])
                .env_clear()
                .env("HOME", &self.0)
                .env("ZDOTDIR", &self.0)
                .env("PATH", "/usr/bin:/bin:/usr/sbin:/sbin")
                .env("TERM", "dumb")
                .stdin(Stdio::null());
            if let Some(shell) = shell {
                cmd.env("SHELL", shell);
            }
            // Interactive zsh otherwise opens the test runner's controlling tty.
            use std::os::unix::process::CommandExt;
            unsafe extern "C" {
                fn setsid() -> std::ffi::c_int;
            }
            unsafe {
                cmd.pre_exec(|| {
                    if setsid() == -1 {
                        return Err(std::io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
            cmd
        }
    }

    impl Drop for Home {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    fn finds_agents(shell: &str) {
        let home = Home::new();
        let commands = ["fixture_agent", "fixture_function", "missing_agent", "missing'command;false"].map(String::from);
        let out = home.run(check(&commands), Some(shell));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(stdout.contains("apollo-has:fixture_agent\n"), "{stdout:?}: {}", String::from_utf8_lossy(&out.stderr));
        assert!(stdout.contains("apollo-has:fixture_function\n"), "{stdout:?}");
        assert!(!stdout.contains("apollo-has:missing"), "{stdout:?}");
    }

    fn launches_agent(shell: &str) {
        let home = Home::new();
        let cmd = ["fixture_agent", "a 'quoted' task; $(not-a-command)\nnext line", ""].map(String::from).to_vec();
        let out = home.run(launch(cmd), Some(shell));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(stdout.contains("<loaded>\n<a 'quoted' task; $(not-a-command)\nnext line>\n<>\n"), "{stdout:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    #[test]
    fn bash_detects_agents_from_login_and_interactive_profiles() {
        finds_agents("/bin/bash");
    }

    #[test]
    fn bash_launches_agents_with_literal_arguments() {
        launches_agent("/bin/bash");
    }

    #[test]
    fn zsh_detects_agents_from_login_and_interactive_profiles() {
        if std::path::Path::new("/bin/zsh").exists() {
            finds_agents("/bin/zsh");
        }
    }

    #[test]
    fn zsh_launches_agents_with_literal_arguments() {
        if std::path::Path::new("/bin/zsh").exists() {
            launches_agent("/bin/zsh");
        }
    }

    #[test]
    fn fish_detects_and_launches_agents_with_literal_arguments() {
        let shell = "/usr/bin/fish";
        if !std::path::Path::new(shell).exists() {
            return;
        }
        let home = Home::new();
        let config = home.0.join(".config/fish");
        std::fs::create_dir_all(&config).unwrap();
        std::fs::write(config.join("config.fish"), "if status is-interactive\nset -gx PATH \"$HOME/agent bin\" $PATH\necho rc greeting\nsleep 0.1\nend\n").unwrap();
        let out = home.run(check(&["fixture_agent".into(), "missing_agent".into()]), Some(shell));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(stdout.contains("apollo-has:fixture_agent\n"), "{stdout:?}");
        assert!(!stdout.contains("apollo-has:missing"), "{stdout:?}");
        let out = home.run(launch(vec!["fixture_agent".into(), "a 'quoted' task; $(not-a-command)".into(), "".into()]), Some(shell));
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert!(stdout.contains("<a 'quoted' task; $(not-a-command)>\n<>\n"), "{stdout:?}");
    }

    #[test]
    fn missing_shell_keeps_working_with_sh() {
        let home = Home::new();
        let out = home.run(check(&["printf".into()]), None);
        assert!(String::from_utf8(out.stdout).unwrap().contains("apollo-has:printf\n"));
        let out = home.run(launch(vec!["/usr/bin/printf".into(), "%s".into(), "literal 'argument'".into()]), None);
        // The account's own shell may still greet (zsh on macOS runners).
        let stdout = String::from_utf8(out.stdout).unwrap();
        assert_eq!(stdout.replace("rc greeting without newline", ""), "literal 'argument'", "{stdout:?}");
    }

    /// In a terminal or without one: with its aliases and its code, and the latter tells its own text from the greeting.
    fn runs_a_line(shell: &str) {
        let home = Home::new();
        const TEXT: &str = r#"missing_agent "it's $HOME"; fixture_agent 'a b' '\\server\share' "[$APOLLO_LINE]" && (echo wrong >&2; exit 7)"#;
        for (argv, greeting) in [(line(), true), (background(), false)] {
            let out = home.command(argv, Some(shell)).env(LINE, TEXT).output().unwrap();
            let (stdout, stderr) = (String::from_utf8(out.stdout).unwrap(), String::from_utf8(out.stderr).unwrap());
            assert_eq!(out.status.code(), Some(7), "{shell}: {stdout:?} {stderr:?}");
            assert!(stdout.contains("greeting") && stderr.ends_with("wrong\n"), "{shell}: {stdout:?} {stderr:?}");
            if greeting { assert!(stdout.ends_with("alias<loaded>\n<a b>\n<\\\\server\\share>\n<[]>\n"), "{shell}: {stdout:?}"); }
            else { assert_eq!((written(&stdout), written(&stderr)), ("alias<loaded>\n<a b>\n<\\\\server\\share>\n<[]>\n", "wrong\n"), "{shell}"); }
        }
    }

    #[test]
    fn a_persons_line_runs_as_if_typed_in_their_shell() {
        runs_a_line("/bin/bash");
        if cfg!(target_os = "macos") { runs_a_line("/bin/zsh"); }
    }

    #[test]
    fn absolute_command_overrides_keep_paths_and_arguments_literal() {
        let home = Home::new();
        let agent = home.0.join("agent bin/fixture_agent").to_string_lossy().into_owned();
        let out = home.run(launch(vec![agent, "$(not-a-command); 'literal'".into()]), Some("/bin/bash"));
        assert!(String::from_utf8(out.stdout).unwrap().contains("<loaded>\n<$(not-a-command); 'literal'>\n"));
    }

    #[test]
    fn remote_shell_paths_with_spaces_are_not_split() {
        use std::os::unix::fs::symlink;
        let home = Home::new();
        let shell = home.0.join("bash");
        symlink("/bin/bash", &shell).unwrap();
        let shell = shell.to_str().unwrap();
        let out = home.run(check(&["fixture_agent".into()]), Some(shell));
        assert!(String::from_utf8(out.stdout).unwrap().contains("apollo-has:fixture_agent\n"));
        let out = home.run(launch(vec!["fixture_agent".into(), "literal".into()]), Some(shell));
        assert!(String::from_utf8(out.stdout).unwrap().contains("<loaded>\n<literal>\n"));
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn non_posix_login_shells_keep_the_existing_sh_launcher() {
        let home = Home::new();
        std::fs::write(home.0.join(".tcshrc"), "# scratch shell home\n").unwrap();
        let out = home.run(check(&["printf".into()]), Some("/bin/tcsh"));
        assert!(String::from_utf8(out.stdout).unwrap().contains("apollo-has:printf\n"));
        let out = home.run(launch(vec!["/usr/bin/printf".into(), "%s".into(), "literal 'argument'".into()]), Some("/bin/tcsh"));
        assert!(String::from_utf8(out.stdout).unwrap().contains("literal 'argument'"));
    }

    #[test]
    fn remote_commands_keep_windows_fallback_arguments() {
        let command = vec!["codex".into(), "a 'quoted' task".into(), "".into()];
        let argv = launch(command.clone());
        assert_eq!(argv[0], "sh");
        assert_eq!(argv[4..], command);
    }
}
