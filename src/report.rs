//! `apollo-app report`: what a report about a bug needs, to paste into it. Also without a window or a
//! core, and it starts none.
//!
//! Only what is written here comes out: versions, words of ours and counts. Never a name, a path, a
//! text from a file or a message: those can say what the person works on.

use crate::{control, core_bin, mods, settings};
use serde_json::{Value, json};
use std::time::Duration;

pub fn run(args: &[String]) -> i32 {
    if !args.is_empty() {
        eprintln!("usage: apollo-app report");
        return 2;
    }
    print!("{}", text(&lines()));
    0
}

fn text(lines: &[(&str, String)]) -> String {
    lines.iter().map(|(what, is)| format!("{what:<14}{is}\n")).collect()
}

fn lines() -> Vec<(&'static str, String)> {
    let mut out = vec![
        (crate::brand::NAME, format!("{}{}", env!("CARGO_PKG_VERSION"), if option_env!("APOLLO_RELEASE").is_some() { "" } else { ", built from source" })),
        ("apollo-core", core()),
        ("System", system()),
    ];
    if let Some(shell) = std::env::var("SHELL").ok().and_then(|path| shell(&path)) {
        out.push(("Shell", shell.into()));
    }
    let checked = crate::check::look();
    out.push(("Settings", state(&checked)));
    out.push(("Own files", own()));
    let person = std::fs::read_to_string(settings::path()).ok().and_then(|text| settings::parse_person(&text).ok()).unwrap_or_default();
    out.push(("Updates", format!("{}{}", if person.updates == settings::UpdateMode::Off { "off" } else { "on" }, if crate::update::disabled_by_env() { ", disabled by APOLLO_APP_NO_UPDATE" } else { "" })));
    let errors = std::fs::read_to_string(mods::app_dir().join(crate::logs::FILE)).ok().map(|log| log.lines().filter(|l| l.split_whitespace().nth(1) == Some("error")).count());
    out.push(("Log", errors.map_or("none".into(), |n| count(n, "error"))));
    match control::ask(&json!({ "ls": true })) {
        Ok(world) => out.push(("Window", format!("open, with {}", contents(&world)))),
        Err(_) => out.push(("Window", "not open".into())),
    }
    out
}

fn count(n: usize, what: &str) -> String {
    format!("{n} {what}{}", if n == 1 { "" } else { "s" })
}

/// A version is digits, dots and a short tag. What else a program says of itself stays out.
fn version(said: &str) -> Option<&str> {
    let ok = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '+');
    (said.len() <= 32 && said.starts_with(|c: char| c.is_ascii_digit()) && said.chars().all(ok)).then_some(said)
}

fn core() -> String {
    let choices = settings::load_connection_choices().unwrap_or_default();
    crate::wsl::init(choices.wsl);
    let within = if crate::wsl::active().is_some() { ", in WSL" } else { "" };
    let bin = match core_bin::find(choices.core.as_deref()) {
        Ok(Some(bin)) => bin,
        Ok(None) => return format!("not found{within}"),
        Err(_) => return format!("cannot be looked for{within}"),
    };
    let have = core_bin::version(&bin);
    let have = have.as_deref().and_then(|v| version(v.rsplit(' ').next()?)).unwrap_or("of an unknown version");
    core_bin::use_core(bin);
    // `server status` would start one that does not run. This starts none.
    let sessions = mods::run_blocking("apc", &["server".into(), "ls".into(), "--json".into()], None, Duration::from_secs(5))
        .ok().and_then(|(_, out, _)| serde_json::from_str::<Value>(&out).ok()).unwrap_or_default();
    format!("{have}{}{within}", runs(&sessions, have, std::env::var("APC_SESSION").ok().as_deref()))
}

/// Whether the core of this session runs. After an update, the one that runs can be older than the program.
fn runs(sessions: &Value, have: &str, session: Option<&str>) -> String {
    let name = session.map(str::trim).filter(|s| !s.is_empty()).unwrap_or("default");
    let Some(all) = sessions["sessions"].as_array() else { return ", does not say if it runs".into() };
    let Some(one) = all.iter().find(|s| s["session"] == name && s["running"] == true) else { return ", not running".into() };
    let older = one["version"].as_str().and_then(version).filter(|v| *v != have).map(|v| format!(" as {v}")).unwrap_or_default();
    let terminals = one["terminals"].as_u64().map(|n| format!(" with {}", count(n as usize, "terminal"))).unwrap_or_default();
    format!(", running{older}{terminals}")
}

fn system() -> String {
    let said = |program: &str, args: &[&str]| {
        let args: Vec<String> = args.iter().map(|a| a.to_string()).collect();
        // Never a program of the WSL guest: this is about the system the window is on.
        crate::spawn::command(program).args(args).stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null()).output().ok()
            .map(|out| String::from_utf8_lossy(&out.stdout).trim().to_owned())
    };
    let (name, release) = if cfg!(target_os = "macos") {
        ("macOS".to_owned(), said("/usr/bin/sw_vers", &["-productVersion"]))
    } else if cfg!(windows) {
        // `Microsoft Windows [Version 10.0.26100.1]`, whatever the language.
        ("Windows".to_owned(), said("cmd", &["/c", "ver"]).and_then(|v| Some(v.rsplit_once(' ')?.1.trim_end_matches(']').to_owned())))
    } else {
        let release = std::fs::read_to_string("/etc/os-release").unwrap_or_default();
        let of = |key: &str| release.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('=')).map(|v| v.trim_matches('"').to_owned());
        let word = |id: &String| id.len() <= 20 && id.chars().all(|c| c.is_ascii_alphanumeric() || c == '-');
        (of("ID").filter(word).unwrap_or_else(|| std::env::consts::OS.into()), of("VERSION_ID"))
    };
    let release = release.as_deref().and_then(version).map(|v| format!(" {v}")).unwrap_or_default();
    format!("{name}{release}, {}", std::env::consts::ARCH)
}

/// The shell, if it is one that everybody knows.
fn shell(path: &str) -> Option<&'static str> {
    let name = path.rsplit(['/', '\\']).next()?;
    ["sh", "bash", "zsh", "fish", "nu", "pwsh", "dash", "ksh", "tcsh"].into_iter().find(|known| *known == name)
}

/// The three files by their names, which are the app's. A theme or a layout has one from the person.
fn state(checked: &crate::check::Checked) -> String {
    if checked.files == 0 { return "none yet".into(); }
    let unknown = if checked.notes.is_empty() { String::new() } else { format!(", {}", count(checked.notes.len(), "unknown setting")) };
    let wrong: std::collections::BTreeSet<_> = checked.wrong.iter().map(|(file, _)| file.as_str()).collect();
    if wrong.is_empty() { return format!("all right{unknown}"); }
    let (named, others): (Vec<&str>, Vec<&str>) = wrong.into_iter().partition(|file| !file.contains('/'));
    let mut said: Vec<String> = named.iter().map(|file| (*file).to_owned()).collect();
    for (folder, what) in [("themes/", "theme"), ("layouts/", "layout")] {
        let n = others.iter().filter(|file| file.starts_with(folder)).count();
        if n > 0 { said.push(count(n, what)); }
    }
    format!("errors in {}{unknown}", said.join(", "))
}

fn own() -> String {
    let names = |folder: &str| -> Vec<String> {
        std::fs::read_dir(mods::app_dir().join(folder)).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok()).filter(|n| !n.starts_with('.')).collect()
    };
    let json = |folder: &str| names(folder).into_iter().filter_map(|n| n.strip_suffix(".json").map(str::to_owned)).collect::<Vec<_>>();
    let mods = names("mods").iter().filter(|n| !mods::ships_mod(n)).count();
    let layouts = json("layouts").iter().filter(|n| !crate::window::shipped_layouts().contains(&n.as_str())).count();
    let themes = json("themes").iter().filter(|n| !settings::ships_theme(n)).count();
    format!("{}, {}, {}", count(mods, "mod"), count(layouts, "layout"), count(themes, "theme"))
}

/// Counts from what `apollo-app ls` says.
fn contents(world: &Value) -> String {
    let spaces = world["spaces"].as_array().map(Vec::as_slice).unwrap_or_default();
    let tabs: Vec<&Value> = spaces.iter().filter_map(|s| s["tabs"].as_array()).flatten().collect();
    let terminals = tabs.iter().filter_map(|t| t["terminals"].as_array()).map(Vec::len).sum();
    let mut machines: Vec<&str> = spaces.iter().filter_map(|s| s["machine"].as_str()).collect();
    machines.sort();
    machines.dedup();
    format!("{}, {}, {}, {}", count(spaces.len(), "space"), count(tabs.len(), "tab"), count(terminals, "terminal"), count(machines.len(), "other machine"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_versions_and_counts_come_out() {
        let world = json!({"recent":[{"name":"SECRET"}],"spaces":[
            {"name":"SECRET","folder":"/SECRET","machine":"SECRET","tabs":[{"name":"SECRET","terminals":[{"app":"SECRET"},{}]},{"terminals":[]}]},
            {"name":"SECRET","machine":null,"tabs":[]},
        ]});
        assert_eq!(contents(&world), "2 spaces, 2 tabs, 2 terminals, 1 other machine");
        assert_eq!(contents(&json!({"error":"SECRET"})), "0 spaces, 0 tabs, 0 terminals, 0 other machines");

        for said in ["SECRET", "0.1.0 /SECRET", "0.1.0\nSECRET", ""] { assert_eq!(version(said), None, "{said:?}"); }
        assert_eq!(version("0.1.0-rc.1"), Some("0.1.0-rc.1"));
        assert_eq!((shell("/opt/SECRET/zsh"), shell("/opt/SECRET")), (Some("zsh"), None));

        let mut checked = crate::check::Checked { files: 4, ..Default::default() };
        assert_eq!(state(&checked), "all right");
        checked.notes = vec![("settings.json".into(), "SECRET".into())];
        assert_eq!(state(&checked), "all right, 1 unknown setting");
        checked.wrong = ["keys.json", "keys.json", "layouts/SECRET.json", "themes/a.json", "themes/b.json"].map(|file| (file.into(), "SECRET".into())).into();
        assert_eq!(state(&checked), "errors in keys.json, 2 themes, 1 layout, 1 unknown setting");
    }

    #[test]
    fn it_says_which_core_runs() {
        let sessions = json!({"sessions":[
            {"session":"SECRET","running":true,"version":"0.3.0","terminals":9},
            {"session":"default","running":true,"version":"0.1.0","terminals":1},
            {"session":"old","running":false},
        ]});
        assert_eq!(runs(&sessions, "0.1.0", None), ", running with 1 terminal");
        assert_eq!(runs(&sessions, "0.2.0", Some(" ")), ", running as 0.1.0 with 1 terminal");
        assert_eq!(runs(&sessions, "0.2.0", Some("old")), ", not running");
        assert_eq!(runs(&json!({"sessions":[]}), "0.2.0", None), ", not running");
        assert_eq!(runs(&Value::Null, "0.2.0", None), ", does not say if it runs");
    }
}
