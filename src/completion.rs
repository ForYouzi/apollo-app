//! `apollo-app completion <shell>`: a script that completes `apollo-app` in a shell. The app's commands
//! and their arguments come from `commands.rs`, so a new one is in it by itself.

use crate::commands::COMMANDS;

pub const SHELLS: &[&str] = &["zsh", "bash", "fish", "powershell"];

/// What a word of the command line leaves to complete after it.
#[derive(Clone, Copy, PartialEq)]
enum Next {
    Nothing,
    /// A command and its arguments.
    Command,
    Shell,
    File,
    Folder,
}

/// The words `apollo-app` takes. `--help` says the same (a test checks it).
const VERBS: &[(&str, Next, &str)] = &[
    ("ls", Next::Nothing, "spaces, their tabs and terminals"),
    ("do", Next::Command, "run a command"),
    ("commands", Next::Nothing, "every command, its arguments, what it does"),
    ("status", Next::Nothing, "what the window shows, and any errors"),
    ("shot", Next::File, "save the current window frame"),
    ("check", Next::Folder, "load a mod once and report what's wrong"),
    ("check-settings", Next::Nothing, "say what is wrong in the settings files"),
    ("report", Next::Nothing, "versions, system and counts for a report about a bug"),
    ("mod", Next::Nothing, "mods from GitHub: install, update, remove, list"),
    ("integration", Next::Nothing, "the hooks of agents: install, uninstall, update, status"),
    ("import", Next::Folder, "bring settings, keys, layouts, themes and mods from another home"),
    ("completion", Next::Shell, "a script that completes these in a shell"),
    ("--skill", Next::Nothing, "Agent Skill: driving the window"),
    ("--version", Next::Nothing, "the version"),
    ("--help", Next::Nothing, "how to use it"),
];

const USAGE: &str = r#"usage: apollo-app completion zsh|bash|fish|powershell

It prints a script. Load it when the shell starts:
  zsh         source <(apollo-app completion zsh)         in ~/.zshrc, after compinit
  bash        eval "$(apollo-app completion bash)"         in ~/.bashrc
  fish        apollo-app completion fish | source         in ~/.config/fish/config.fish
  powershell  apollo-app completion powershell | Out-String | Invoke-Expression      in $PROFILE
"#;

pub fn run(args: &[String]) -> i32 {
    match args {
        [ask] if matches!(ask.as_str(), "-h" | "--help" | "help") => {
            print!("{USAGE}");
            0
        }
        [shell] if let Some(script) = script(shell) => {
            print!("{script}");
            0
        }
        _ => {
            eprint!("{USAGE}");
            2
        }
    }
}

/// The start of a command's text, without what is in brackets: short enough for a list.
fn gist(about: &str) -> String {
    let (mut text, mut depth) = (String::new(), 0);
    for c in about.chars() {
        match c {
            '(' => {
                depth += 1;
                if text.ends_with(' ') { text.pop(); }
            }
            ')' => depth -= 1,
            _ if depth == 0 => text.push(c),
            _ => {}
        }
    }
    let end = [". ", "; ", ": "].iter().filter_map(|stop| text.find(stop)).min().unwrap_or(text.len());
    text.truncate(end);
    text.trim_end_matches('.').to_owned()
}

fn verbs(next: Next) -> impl Iterator<Item = &'static str> {
    VERBS.iter().filter(move |v| v.1 == next).map(|v| v.0)
}

fn flags(c: &crate::commands::Command, between: &str) -> String {
    c.args.iter().map(|a| format!("--{}", a.name)).collect::<Vec<_>>().join(between)
}

fn script(shell: &str) -> Option<String> {
    match shell {
        "zsh" => Some(zsh()),
        "bash" => Some(bash()),
        "fish" => Some(fish()),
        "powershell" => Some(powershell()),
        _ => None,
    }
}

/// In single quotes, for zsh and bash.
fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

fn zsh() -> String {
    let list = |items: &mut dyn Iterator<Item = (&str, String)>| items.map(|(name, about)| format!("        {}\n", quoted(&format!("{name}:{about}")))).collect::<String>();
    let words = list(&mut VERBS.iter().map(|v| (v.0, v.2.to_owned())));
    let commands = list(&mut COMMANDS.iter().map(|c| (c.name, gist(c.about))));
    let args: String = COMMANDS.iter().filter(|c| !c.args.is_empty()).map(|c| format!("        {} {}\n", c.name, quoted(&flags(c, " ")))).collect();
    let (shells, file, folder) = (SHELLS.join(" "), verbs(Next::File).collect::<Vec<_>>().join("|"), verbs(Next::Folder).collect::<Vec<_>>().join("|"));
    format!(r#"#compdef apollo-app
_apollo-app() {{
    local -a verbs commands
    local -A flags
    verbs=(
{words}    )
    commands=(
{commands}    )
    flags=(
{args}    )
    if (( CURRENT == 2 )); then
        _describe -t commands 'apollo-app' verbs
        return
    fi
    case $words[2] in
        do)
            if (( CURRENT == 3 )); then
                _describe -t commands 'command' commands
            elif (( CURRENT % 2 == 0 )); then
                compadd -- ${{=flags[$words[3]]}}
            elif [[ $words[CURRENT-1] == --folder ]]; then
                _files -/
            fi ;;
        completion) (( CURRENT == 3 )) && compadd -- {shells} ;;
        {file}) (( CURRENT == 3 )) && _files ;;
        {folder}) (( CURRENT == 3 )) && _files -/ ;;
    esac
}}
# As a file in a folder of $fpath it is the function itself; read with `source` it only names it.
if [[ $funcstack[1] == _apollo-app ]]; then
    _apollo-app "$@"
else
    compdef _apollo-app apollo-app
fi
"#)
}

/// Also for the bash 3.2 of macOS.
fn bash() -> String {
    let words = VERBS.iter().map(|v| v.0).collect::<Vec<_>>().join(" ");
    let commands = COMMANDS.iter().map(|c| c.name).collect::<Vec<_>>().join(" ");
    let args: String = COMMANDS.iter().filter(|c| !c.args.is_empty()).map(|c| format!("                    {}) words='{}' ;;\n", c.name, flags(c, " "))).collect();
    let shells = SHELLS.join(" ");
    format!(r#"_apollo_app() {{
    local words=
    COMPREPLY=()
    if [ "$COMP_CWORD" -eq 1 ]; then
        words='{words}'
    else
        case "${{COMP_WORDS[1]}}" in
            do)
                if [ "$COMP_CWORD" -eq 2 ]; then
                    words='{commands}'
                elif [ $((COMP_CWORD % 2)) -eq 1 ]; then
                    case "${{COMP_WORDS[2]}}" in
{args}                    esac
                fi ;;
            completion) [ "$COMP_CWORD" -eq 2 ] && words='{shells}' ;;
        esac
    fi
    COMPREPLY=($(compgen -W "$words" -- "${{COMP_WORDS[COMP_CWORD]}}"))
}}
# Where it knows no word, bash completes files.
complete -o default -F _apollo_app apollo-app
"#)
}

fn fish() -> String {
    let quoted = |text: &str| format!("'{}'", text.replace('\\', r"\\").replace('\'', r"\'"));
    let list = |items: &mut dyn Iterator<Item = (&str, String)>| items.map(|(name, about)| format!(" \\\n            {} {}", quoted(name), quoted(&about))).collect::<String>();
    let words = list(&mut VERBS.iter().map(|v| (v.0, v.2.to_owned())));
    let commands = list(&mut COMMANDS.iter().map(|c| (c.name, gist(c.about))));
    let args: String = COMMANDS.iter().filter(|c| !c.args.is_empty()).map(|c| format!("                case {}\n                    printf '%s\\n' {}\n", c.name, flags(c, " "))).collect();
    let (shells, file, folder) = (SHELLS.join(" "), verbs(Next::File).collect::<Vec<_>>().join(" "), verbs(Next::Folder).collect::<Vec<_>>().join(" "));
    format!(r#"function __apollo_app_complete
    # The words before the one that is typed.
    set -l words (commandline -opc)
    set -l count (count $words)
    if test $count -eq 1
        printf '%s\t%s\n'{words}
        return
    end
    switch $words[2]
        case do
            if test $count -eq 2
                printf '%s\t%s\n'{commands}
            else if test (math $count % 2) -eq 1
                switch $words[3]
{args}                end
            else if test "$words[-1]" = --folder
                __fish_complete_directories (commandline -ct)
            end
        case completion
            test $count -eq 2; and printf '%s\n' {shells}
        case {file}
            test $count -eq 2; and __fish_complete_path (commandline -ct)
        case {folder}
            test $count -eq 2; and __fish_complete_directories (commandline -ct)
    end
end
complete -c apollo-app -f -a '(__apollo_app_complete)'
"#)
}

fn powershell() -> String {
    let quoted = |text: &str| format!("'{}'", text.replace('\'', "''"));
    let list = |items: &mut dyn Iterator<Item = (&str, String)>| items.map(|(name, about)| format!("        {} = {}\n", quoted(name), quoted(&about))).collect::<String>();
    let words = list(&mut VERBS.iter().map(|v| (v.0, v.2.to_owned())));
    let commands = list(&mut COMMANDS.iter().map(|c| (c.name, gist(c.about))));
    let args: String = COMMANDS.iter().filter(|c| !c.args.is_empty()).map(|c| format!("        {} = {}\n", quoted(c.name), quoted(&flags(c, " ")))).collect();
    let shells = SHELLS.join(" ");
    format!(r#"Register-ArgumentCompleter -Native -CommandName 'apollo-app', 'apollo-app.exe' -ScriptBlock {{
    param($word, $line, $cursor)
    $verbs = [ordered]@{{
{words}    }}
    $commands = [ordered]@{{
{commands}    }}
    $flags = @{{
{args}    }}
    # The words before the one that is typed.
    $before = @($line.CommandElements | Where-Object {{ $_.Extent.EndOffset -lt $cursor }} | ForEach-Object {{ $_.ToString() }})
    $found = [ordered]@{{}}
    if ($before.Count -eq 1) {{
        $found = $verbs
    }} elseif ($before[1] -eq 'do' -and $before.Count -eq 2) {{
        $found = $commands
    }} elseif ($before[1] -eq 'do' -and $before.Count % 2 -eq 1 -and $flags[$before[2]]) {{
        $flags[$before[2]] -split ' ' | ForEach-Object {{ $found[$_] = $_ }}
    }} elseif ($before[1] -eq 'completion' -and $before.Count -eq 2) {{
        '{shells}' -split ' ' | ForEach-Object {{ $found[$_] = $_ }}
    }}
    # Where it knows no word, PowerShell completes files.
    $found.GetEnumerator() | Where-Object {{ $_.Key.StartsWith($word) }} | ForEach-Object {{
        [System.Management.Automation.CompletionResult]::new($_.Key, $_.Key, 'ParameterValue', $_.Value)
    }}
}}
"#)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;

    #[test]
    fn the_words_are_those_of_the_help() {
        let mut of_help: Vec<&str> = crate::HELP.lines().filter_map(|l| l.strip_prefix("  apollo-app ")?.split_whitespace().next()).filter(|w| *w != "open").collect();
        of_help.dedup();
        let ours: Vec<&str> = VERBS.iter().map(|v| v.0).filter(|w| *w != "--help").collect();
        assert_eq!(ours, of_help);
    }

    #[test]
    fn every_command_and_argument_is_in_every_script() {
        for shell in SHELLS {
            let script = script(shell).unwrap();
            for c in COMMANDS {
                assert!(script.contains(c.name), "{shell}: {}", c.name);
                assert!(c.args.is_empty() || script.contains(&flags(c, " ")), "{shell}: {}", c.name);
            }
        }
        assert!(script("tcsh").is_none());
        assert!(COMMANDS.iter().all(|c| !gist(c.about).is_empty() && !gist(c.about).contains(['(', ')', '\n'])));
        assert_eq!(gist("Give a terminal (a (sub) agent) a pane: a new tab. Or not."), "Give a terminal a pane");
    }

    /// What a shell's own completion says for a line. Without that shell here: none.
    fn asked(program: &str, args: &[&str], test: &str) -> Option<Vec<String>> {
        let out = Command::new(program).args(args).arg(test).output().ok()?;
        assert!(out.status.success() && out.stderr.is_empty(), "{program}: {}", String::from_utf8_lossy(&out.stderr));
        Some(String::from_utf8(out.stdout).unwrap().lines().map(|l| l.trim_end().to_owned()).collect())
    }

    #[cfg(unix)]
    #[test]
    fn bash_completes() {
        for bash in ["/bin/bash", "bash"] {
            let complete = |words: &[&str]| {
                let line = words.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(" ");
                asked(bash, &["--norc", "-c"], &format!("{}\nCOMP_WORDS=({line}); COMP_CWORD={}; _apollo_app; printf '%s\\n' \"${{COMPREPLY[@]}}\"", bash_script(), words.len() - 1))
            };
            let Some(first) = complete(&["apollo-app", "c"]) else { continue };
            assert_eq!(first, ["commands", "check", "check-settings", "completion"]);
            assert_eq!(complete(&["apollo-app", "do", "tab.set"]).unwrap(), ["tab.settle"]);
            assert_eq!(complete(&["apollo-app", "do", "space.color", ""]).unwrap(), ["--id", "--color"]);
            assert_eq!(complete(&["apollo-app", "do", "space.color", "--id", ""]).unwrap(), [""], "a value is the person's");
            assert_eq!(complete(&["apollo-app", "do", "space.color", "--id", "x", "--c"]).unwrap(), ["--color"]);
            assert_eq!(complete(&["apollo-app", "completion", "z"]).unwrap(), ["zsh"]);
        }
    }

    #[cfg(unix)]
    fn bash_script() -> String {
        script("bash").unwrap()
    }

    #[cfg(unix)]
    #[test]
    fn zsh_completes() {
        // zsh's own functions only run in its line editor: stand-ins say what they were asked.
        let complete = |words: &[&str]| {
            let line = words.iter().map(|w| quoted(w)).collect::<Vec<_>>().join(" ");
            let stand_ins = "compdef() { :; }; _describe() { print -rl -- ${(P)4}; }; compadd() { shift; print -rl -- $@; }; _files() { print files $@; }\n";
            asked("zsh", &["-f", "-c"], &format!("{stand_ins}{}\nwords=({line}); CURRENT={}; _apollo-app; true", script("zsh").unwrap(), words.len()))
        };
        let Some(first) = complete(&["apollo-app", ""]) else { return };
        assert!(first.contains(&"do:run a command".to_owned()), "{first:?}");
        assert_eq!(first.len(), VERBS.len());
        assert!(complete(&["apollo-app", "do", ""]).unwrap().contains(&"tab.settle:Put a tab away on this screen".to_owned()));
        assert_eq!(complete(&["apollo-app", "do", "space.color", ""]).unwrap(), ["--id", "--color"]);
        assert_eq!(complete(&["apollo-app", "do", "space.new", "--folder", ""]).unwrap(), ["files -/"]);
        assert_eq!(complete(&["apollo-app", "check", ""]).unwrap(), ["files -/"]);
        assert_eq!(complete(&["apollo-app", "completion", ""]).unwrap(), SHELLS);
    }

    #[test]
    fn fish_completes() {
        let complete = |line: &str| {
            asked("fish", &["--no-config", "-c"], &format!("{}\ncomplete -C {}", script("fish").unwrap(), quoted(line)))
        };
        let Some(first) = complete("apollo-app c") else { return };
        assert_eq!(first.iter().map(|l| l.split('\t').next().unwrap()).collect::<Vec<_>>(), ["check", "check-settings", "commands", "completion"]);
        assert_eq!(complete("apollo-app do tab.set").unwrap(), ["tab.settle\tPut a tab away on this screen"]);
        assert_eq!(complete("apollo-app do space.color --").unwrap(), ["--color", "--id"]);
        assert_eq!(complete("apollo-app do space.color --id x --c").unwrap(), ["--color"]);
        assert_eq!(complete("apollo-app do space.color --id ").unwrap(), [""; 0]);
        assert_eq!(complete("apollo-app completion z").unwrap(), ["zsh"]);
    }

    #[test]
    fn powershell_completes() {
        for program in ["pwsh", "powershell"] {
            let complete = |line: &str| {
                asked(program, &["-NoProfile", "-NonInteractive", "-Command"], &format!(
                    "{}\n[System.Management.Automation.CommandCompletion]::CompleteInput('{line}', {}, $null).CompletionMatches | ForEach-Object {{ $_.CompletionText }}",
                    script("powershell").unwrap(), line.len()))
            };
            let Some(first) = complete("apollo-app c") else { continue };
            assert_eq!(first, ["commands", "check", "check-settings", "completion"]);
            assert_eq!(complete("apollo-app do tab.set").unwrap(), ["tab.settle"]);
            assert_eq!(complete("apollo-app do space.color ").unwrap(), ["--id", "--color"]);
            // Windows PowerShell (5.1) asks no script about a word that is only dashes.
            if program == "pwsh" { assert_eq!(complete("apollo-app do space.color --").unwrap(), ["--id", "--color"]); }
            assert_eq!(complete("apollo-app do space.color --id x --c").unwrap(), ["--color"]);
            assert_eq!(complete("apollo-app completion z").unwrap(), ["zsh"]);
        }
    }
}
