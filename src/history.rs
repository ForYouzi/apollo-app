//! What a terminal has printed, in the person's editor, on the machine of that terminal.
use crate::apc::{self, Core};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::{Map, Value, json};
use std::{io::Write, process::Stdio, time::Duration};

/// `$VISUAL`, `$EDITOR`, then the ones Changes opens files with, in its order
/// (`defaults/mods/changes/editors.js`): the command, and where a Mac has it without one.
const EDITORS: &[(&str, &str)] = &[
    ("code", "Visual Studio Code.app/Contents/Resources/app/bin/code"),
    ("cursor", "Cursor.app/Contents/Resources/app/bin/cursor"),
    ("zed", "Zed.app/Contents/MacOS/cli"),
    ("subl", "Sublime Text.app/Contents/SharedSupport/bin/subl"),
    ("xed", "Xcode.app/Contents/Developer/usr/bin/xed"),
    ("nvim", ""),
    ("vim", ""),
    ("hx", ""),
];
/// These have a window of their own. The others run in a terminal.
const WINDOWS: [&str; 5] = ["code", "cursor", "zed", "subl", "xed"];

pub enum Opened {
    /// What a new tab on that machine has to run, and the variables it needs.
    InTab { argv: Vec<String>, env: Map<String, Value> },
    ByItself,
}

/// Writes its input to a file that only this person can read, finds the editor as the person's shell
/// knows it, and opens one with a window. Says what to run in a tab for the others.
/// `$1`: "here", or an editor with a window would open on a screen that nobody sees.
const FIND: &str = r#"umask 077
where=$1
f=$(mktemp "${TMPDIR:-/tmp}/apollo-history.XXXXXX") && cat >"$f" || exit 1
all=$("${SHELL:-/bin/sh}" -lic env </dev/null 2>/dev/null)
get() { printf '%s\n' "$all" | sed -n "s/^$1=//p" | tail -n 1; }
path=$(get PATH); PATH=${path:-$PATH}
own=$(get VISUAL); own=${own:-$(get EDITOR)}; own=${own:-${VISUAL:-$EDITOR}}
window() { case " WINDOWS " in *" ${1##*/} "*) return 0 ;; esac; return 1; }
e= first=
if [ -n "$own" ]; then
  eval "set -- $own"
  if [ "$where" = here ] || ! window "$1"; then e=$own first=$1; fi
fi
try() {
  [ -z "$e" ] || return 0
  if [ "$where" != here ] && window "$1"; then return 0; fi
  if [ "$1" != xed ] && command -v "$1" >/dev/null 2>&1; then e=$1 first=$1; return 0; fi
  [ -n "$2" ] || return 0
  for d in /Applications "$HOME/Applications"; do
    if [ -x "$d/$2" ]; then e="'$d/$2'" first=$1; return 0; fi
  done
}
TRY
[ -n "$e" ] || e=vi first=vi
if window "$first"; then
  eval "$e \"\$f\"" </dev/null >/dev/null 2>&1 &
else
  # Core starts the tab, and on Windows it can't read the PATH of Git's sh.
  printf '%s\n' "$f" "$e" "$(cygpath -wp "$PATH" 2>/dev/null || printf %s "$PATH")"
fi"#;

/// The file goes with its editor.
const EDIT: &str = r#"trap 'rm -f "$1"' EXIT; trap 'exit 129' HUP TERM; eval "$2 \"\$1\"""#;

fn find() -> String {
    let tries: Vec<_> = EDITORS.iter().map(|(name, app)| format!("try {name} '{app}'")).collect();
    FIND.replace("WINDOWS", &WINDOWS.join(" ")).replace("TRY", &tries.join("\n"))
}

/// Core takes so much at once, and an editor is slow with more: the newest.
const MOST: usize = 8 << 20;

fn newest(text: &str) -> &str {
    let Some(from) = text.len().checked_sub(MOST) else { return text };
    let after = text.as_bytes()[from..].iter().position(|b| *b == b'\n').map_or(text.len(), |at| from + at + 1);
    &text[after..]
}

pub fn open(core: &Core, terminal: &str) -> Result<Opened, String> {
    // A program that draws its own screen is scrolled through for it.
    let read = core.call_timeout("terminal.read", json!({ "terminal": terminal, "lines": u32::MAX }), Duration::from_secs(60)).map_err(|e| format!("{e:#}"))?;
    let text = newest(read["text"].as_str().unwrap_or_default());
    match terminal.split_once('/') {
        Some((machine, _)) => there(core, machine, text),
        None if cfg!(windows) && crate::wsl::active().is_none() => native(text),
        None => {
            let command = if crate::wsl::active().is_some() { crate::wsl::command("sh", None) } else { crate::spawn::detached_command("sh") };
            opened(&run(command, text)?)
        }
    }
}

fn there(core: &Core, machine: &str, text: &str) -> Result<Opened, String> {
    let find = json!({ "on": machine, "argv": ["sh", "-c", find(), "sh", "there"], "input": STANDARD.encode(text), "timeout": 30 });
    let answer = core.call_timeout("machine.exec", find, Duration::from_secs(70)).map_err(|e| match apc::error_data(&e, "cause") {
        Some("no_program") => format!("{machine} has no sh, and a history opens with it"),
        _ => format!("{e:#}"),
    })?;
    if answer["code"] != 0 { return Err(format!("{machine} could not keep the history in a file")); }
    let said = STANDARD.decode(answer["stdout"].as_str().unwrap_or_default()).unwrap_or_default();
    opened(&String::from_utf8_lossy(&said))
}

fn run(mut command: std::process::Command, text: &str) -> Result<String, String> {
    let failed = |e: std::io::Error| format!("cannot keep the history in a file: {e}");
    let mut child = command.args(["-c", &find(), "sh", "here"]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().map_err(failed)?;
    child.stdin.take().unwrap().write_all(text.as_bytes()).map_err(failed)?;
    let out = child.wait_with_output().map_err(failed)?;
    if !out.status.success() { return Err("cannot keep the history in a file".into()); }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn opened(said: &str) -> Result<Opened, String> {
    let mut lines = said.lines();
    let Some(file) = lines.next() else { return Ok(Opened::ByItself) };
    let (Some(editor), Some(path)) = (lines.next(), lines.next()) else { return Err("the shell there did not say which editor".into()) };
    Ok(Opened::InTab {
        argv: ["sh", "-c", EDIT, "sh", file, editor].map(str::to_owned).into(),
        env: Map::from_iter([("PATH".to_owned(), path.into())]),
    })
}

/// Windows has no sh: the app keeps the file itself, and leaves it to Windows to remove it.
fn native(text: &str) -> Result<Opened, String> {
    let file = std::env::temp_dir().join(format!("apollo-history-{}-{}.txt", std::process::id(), crate::model::now_ms()));
    std::fs::write(&file, text).map_err(|e| format!("cannot keep the history in a file: {e}"))?;
    let own = ["VISUAL", "EDITOR"].iter().find_map(|name| std::env::var(name).ok()).map(|own| words(&own)).filter(|own| !own.is_empty());
    let there = |name: &str| std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).any(|dir| ["exe", "cmd", "bat"].iter().any(|end| dir.join(name).with_extension(end).is_file()));
    let mut argv = own.or_else(|| EDITORS.iter().find(|(name, _)| there(name)).map(|(name, _)| vec![(*name).to_owned()])).unwrap_or_else(|| vec!["notepad".into()]);
    let name = argv[0].rsplit(['/', '\\']).next().unwrap_or_default().to_ascii_lowercase();
    let window = ["notepad"].iter().chain(&WINDOWS).any(|known| name.split('.').next() == Some(known));
    argv.push(file.to_string_lossy().into_owned());
    // PowerShell also starts what is a .cmd.
    let argv = vec!["powershell.exe".to_owned(), "-NoLogo".into(), "-NoProfile".into(), "-Command".into(), crate::programs::powershell_line(&argv)];
    if !window { return Ok(Opened::InTab { argv, env: Map::new() }); }
    crate::spawn::command(&argv[0]).args(&argv[1..]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn()
        .map(|_| Opened::ByItself).map_err(|e| format!("cannot start the editor: {e}"))
}

/// The words of `$EDITOR`: a path with spaces is in quotes, and options can follow.
fn words(line: &str) -> Vec<String> {
    let (mut words, mut word, mut quoted, mut any) = (Vec::new(), String::new(), false, false);
    for c in line.chars() {
        match c {
            '"' => (quoted, any) = (!quoted, true),
            c if c.is_whitespace() && !quoted => if std::mem::take(&mut any) { words.push(std::mem::take(&mut word)); },
            c => { word.push(c); any = true; }
        }
    }
    if any { words.push(word); }
    words
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_knows_the_editors_that_changes_knows_in_the_same_order() {
        let list = include_str!("../defaults/mods/changes/editors.js").split("const EDITORS = [").nth(1).unwrap().split("];").next().unwrap();
        let field = |line: &str, name: &str| line.split(&format!("{name}: \"")).nth(1).map(|rest| rest.split('"').next().unwrap().to_owned()).unwrap_or_default();
        let theirs: Vec<_> = list.lines().filter(|l| l.contains("bin:")).map(|l| (field(l, "bin"), field(l, "app"), !l.contains("term: true"))).collect();
        let ours: Vec<_> = EDITORS.iter().map(|(bin, app)| ((*bin).to_owned(), (*app).to_owned(), WINDOWS.contains(bin))).collect();
        assert_eq!(ours, theirs);
    }

    #[test]
    fn a_long_history_keeps_its_newest_lines() {
        assert_eq!(newest("one\ntwo"), "one\ntwo");
        let long = format!("{}\nlast\u{fc}\n", "\u{fc}".repeat(MOST / 2));
        assert_eq!(newest(&long), "last\u{fc}\n");
    }

    #[test]
    fn an_editor_of_windows_may_have_quotes_and_options() {
        assert_eq!(words(r#""C:\Program Files\Vim\vim.exe" -n  -u NONE "#), [r"C:\Program Files\Vim\vim.exe", "-n", "-u", "NONE"]);
        assert_eq!(words("  "), [""; 0]);
    }

    #[cfg(unix)]
    mod unix {
        use super::*;
        use std::os::unix::fs::PermissionsExt;
        use std::path::{Path, PathBuf};

        /// A home whose shell says what the person set, with editors that note what they get.
        struct Home(PathBuf);

        impl Home {
            fn new(name: &str, set: &str, editors: &[&str]) -> Home {
                let home = Home(crate::test_tmp().join(format!("apollo-history-{name}-{}", std::process::id())));
                let bin = home.0.join("my bin");
                std::fs::create_dir_all(home.0.join("tmp")).unwrap();
                std::fs::create_dir_all(&bin).unwrap();
                home.program("shell", &format!("export PATH=\"{}:$PATH\"\n{set}\necho hello; exec /bin/sh -c \"$2\"", bin.display()));
                for editor in editors { home.program(&format!("my bin/{editor}"), "for last; do :; done; { echo \"$0 $*\"; ls -l \"$last\" | cut -c1-10; cat \"$last\"; } >\"$HOME/got\""); }
                home
            }

            fn program(&self, name: &str, script: &str) {
                let file = self.0.join(name);
                std::fs::write(&file, format!("#!/bin/sh\n{script}\n")).unwrap();
                std::fs::set_permissions(&file, PermissionsExt::from_mode(0o755)).unwrap();
            }

            fn command(&self, program: &str) -> std::process::Command {
                let mut command = std::process::Command::new(program);
                command.env_clear().env("HOME", &self.0).env("SHELL", self.0.join("shell")).env("PATH", "/usr/bin:/bin").env("TMPDIR", self.0.join("tmp"));
                command
            }

            fn find(&self, place: &str) -> Opened {
                let mut command = self.command("sh");
                command.args(["-c", &find(), "sh", place]).stdin(Stdio::piped()).stdout(Stdio::piped());
                let mut child = command.spawn().unwrap();
                child.stdin.take().unwrap().write_all(b"first\nit's the last\n").unwrap();
                opened(&String::from_utf8(child.wait_with_output().unwrap().stdout).unwrap()).unwrap()
            }

            /// What the editor got, once it did.
            fn got(&self) -> String {
                for _ in 0..200 {
                    if let Some(got) = std::fs::read_to_string(self.0.join("got")).ok().filter(|got| got.contains("last\n")) { return got; }
                    std::thread::sleep(Duration::from_millis(20));
                }
                panic!("no editor got it");
            }

            fn files(&self) -> usize { std::fs::read_dir(self.0.join("tmp")).unwrap().count() }

            /// As a tab does.
            fn edit(&self, tab: Opened) -> String {
                let Opened::InTab { argv, env } = tab else { panic!("it opened by itself") };
                assert_eq!(self.files(), 1);
                assert!(self.command(&argv[0]).args(&argv[1..]).env("PATH", env["PATH"].as_str().unwrap()).status().unwrap().success());
                assert_eq!(self.files(), 0, "the file goes with its editor");
                self.got()
            }
        }

        impl Drop for Home {
            fn drop(&mut self) { let _ = std::fs::remove_dir_all::<&Path>(&self.0); }
        }

        #[test]
        fn the_editor_a_person_set_gets_the_history_and_no_one_else_can_read_it() {
            let home = Home::new("own", "export EDITOR=vim VISUAL=\"ed-it -n 'a b'\"", &["ed-it", "vim"]);
            let got = home.edit(home.find("here"));
            assert!(got.contains("/ed-it -n a b ") && got.contains("-rw-------") && got.ends_with("first\nit's the last\n"), "{got}");
            let home = Home::new("editor", "export EDITOR=ed-it", &["ed-it", "nvim"]);
            assert!(home.edit(home.find("there")).contains("/ed-it "));
        }

        /// Core looks for the program of the tab there, and knows only folders as Windows writes them.
        #[test]
        fn a_tab_on_windows_gets_a_path_that_windows_can_read() {
            let home = Home::new("windows", "export EDITOR=ed-it", &["ed-it"]);
            home.program("my bin/cygpath", "[ \"$1\" = -wp ] && printf '%s' 'C:\\bin;C:\\Windows'");
            let Opened::InTab { env, .. } = home.find("there") else { panic!("it opened by itself") };
            assert_eq!(env["PATH"], r"C:\bin;C:\Windows");
        }

        #[test]
        fn without_one_it_is_the_first_that_changes_would_open() {
            let home = Home::new("found", "", &["subl", "nvim"]);
            // One with a window opens by itself, and keeps its file.
            if !Path::new("/Applications/Visual Studio Code.app").exists() && !Path::new("/Applications/Cursor.app").exists() && !Path::new("/Applications/Zed.app").exists() {
                assert!(matches!(home.find("here"), Opened::ByItself));
                assert!(home.got().contains("/subl "));
                assert_eq!(home.files(), 1);
            }
            // On another machine nobody would see that window.
            let home = Home::new("afar", "export VISUAL=/opt/bin/code", &["code", "nvim"]);
            assert!(home.edit(home.find("there")).contains("/nvim "));
        }
    }
}
