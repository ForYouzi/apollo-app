//! What tests on a real core (`scripts/on-core`) need from each system: a shell, a program that waits,
//! and the end of a process.
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;

/// On Windows the one of Git, by its path: any `sh` on the PATH could be WSL's.
const GIT: &str = r"C:\Program Files\Git\usr\bin";

pub fn sh() -> String { program("sh") }

fn program(name: &str) -> String { if cfg!(windows) { format!(r"{GIT}\{name}.exe") } else { format!("/bin/{name}") } }

/// How to run a script for sh, which is written to this file.
pub fn script_file(file: &Path, text: &str) -> Vec<String> {
    // On Windows `sort` and `find` could be those of the system, and bash's own `read`, no other program,
    // ends when the terminal gets another size.
    let own = if cfg!(windows) { "PATH=/usr/bin:$PATH\nread() { until builtin read \"$@\"; do sleep 0.1; done; }\n" } else { "" };
    std::fs::write(file, format!("{own}{text}")).unwrap();
    vec![sh(), file.to_str().unwrap().into()]
}

/// The same script as a program of its own: what to start.
pub fn script_program(file: &Path, text: &str) -> PathBuf {
    #[cfg(unix)]
    {
        std::fs::write(file, format!("#!/bin/sh\n{text}")).unwrap();
        std::fs::set_permissions(file, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        file.into()
    }
    #[cfg(windows)]
    {
        let run = script_file(&file.with_extension("sh"), text);
        let program = file.with_extension("cmd");
        std::fs::write(&program, format!("@\"{}\" %*\r\n", run.join("\" \""))).unwrap();
        program
    }
}

/// The same for one line. Windows has it in a file too: Git's sh takes backslashes out of an argument.
pub fn script(line: impl AsRef<str>) -> Vec<String> {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    if cfg!(not(windows)) { return vec![sh(), "-c".into(), line.as_ref().into()]; }
    let name = format!("line-{}-{}.sh", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
    script_file(&crate::mods::home().join(name), line.as_ref())
}

pub fn sleeper() -> Vec<String> { vec![program("sleep"), "600".into()] }

/// Ends a process at once, by its number.
pub fn kill(pid: u64) {
    let (kill, before): (_, &[&str]) = if cfg!(windows) { ("taskkill", &["/F", "/PID"]) } else { ("kill", &["-s", "KILL"]) };
    assert!(Command::new(kill).args(before).arg(pid.to_string()).status().unwrap().success(), "{pid}");
}

/// These words typed in the shell of the system.
pub fn typed(words: &[String]) -> String {
    if cfg!(windows) { format!("& '{}'", words.join("' '")) } else { words.join(" ") }
}

/// `apc` with these words, from the PATH.
pub fn apc(args: &[&str]) {
    let ran = Command::new("apc").args(args).stdin(std::process::Stdio::null()).output().unwrap();
    assert!(ran.status.success(), "apc {args:?}: {}", String::from_utf8_lossy(&ran.stderr));
}

/// What the terminals of the core show now, for a test that gives up.
pub fn screens() -> String {
    let Ok(core) = crate::apc::Core::connect() else { return "no core answers".into() };
    let list = core.call("terminal.list", json!({ "all": true })).unwrap_or_default();
    list["terminals"].as_array().into_iter().flatten().map(|t| {
        let text = core.call("terminal.read", json!({ "terminal": t["address"] })).unwrap_or_default();
        let lines: Vec<_> = text["text"].as_str().unwrap_or_default().trim_end().lines().collect();
        let runs = core.call("terminal.processes", json!({ "terminal": t["address"] })).unwrap_or_default();
        let runs: Vec<_> = runs["processes"].as_array().into_iter().flatten().map(|p| format!("{} of {}, since {}: {}", p["pid"], p["parent"], p["started_ms"], p["argv"])).collect();
        format!("\n{} {} {} {}\n  in front: {}\n  runs: {}\n    {}", t["address"], t["state"], t["exit_code"], t["argv"], t["foreground"], runs.join("\n        "), lines[lines.len().saturating_sub(12)..].join("\n    "))
    }).collect()
}

/// Installs the core that is used on a stand-in for another machine: where it is there.
pub fn install_there(home: &Path) -> PathBuf { copy_core(&home.join(if cfg!(windows) { r"AppData\Local\Programs\apollo-core" } else { ".local/bin" })) }

/// What such a machine needs before its variables. Its shell is sh, on Windows that of Git.
pub fn there(home: &Path) -> String {
    if cfg!(windows) { format!("cd '{0}' && exec env USERPROFILE='{0}' LOCALAPPDATA='{0}\\AppData\\Local' APPDATA='{0}\\AppData\\Roaming'", home.display()) } else { "exec env".into() }
}

/// The core that is used, installed in this folder too: where it is there.
pub fn copy_core(to: &Path) -> PathBuf {
    let from = crate::core_bin::path();
    let end = std::env::consts::EXE_SUFFIX;
    std::fs::create_dir_all(to).unwrap();
    let core = to.join(format!("apollo-core{end}"));
    std::fs::copy(&from, &core).unwrap();
    #[cfg(unix)]
    std::os::unix::fs::symlink("apollo-core", to.join("apc")).unwrap();
    #[cfg(windows)]
    {
        std::fs::hard_link(&core, to.join("apc.exe")).unwrap();
        std::fs::create_dir_all(to.join(r"conpty\x64")).unwrap();
        for file in [r"conpty\conpty.dll", r"conpty\x64\OpenConsole.exe"] { std::fs::copy(from.with_file_name(file), to.join(file)).unwrap(); }
    }
    core
}
