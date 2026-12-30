//! What comes back by itself, on a real apollo-core: `scripts/on-core` runs these, each with a core of
//! its own. A window is set up as a person would, then it or what it runs on ends, and a window in a
//! process of its own shows the same.
use super::*;
use crate::{resume::{self, crash, pids}};
use std::process::Command;

const CONVERSATION: &str = "11111111-2222-3333-4444-555555555555";
const ZSH: &str = "/bin/zsh";
/// Ends with an error on a hangup, as zsh does. Any other shell dies of it, and the core knows then.
pub(super) const SHELL: [&str; 3] = ["/bin/sh", "-c", "trap 'exit 1' HUP; while :; do sleep 0.1; done"];

pub(super) struct Before { pub(super) look: Look, pub(super) core: Arc<Core>, pub(super) shown: Value }

/// What a person sees: spaces, tabs, splits with their sizes, names, folders, pages and agents.
pub(super) fn shown(look: &mut Look) -> Value {
    look.edit(|this, _, _| {
        let layout = json!(this.documents[""].shared.layout().workspaces);
        let home = super::super::home();
        let panes: Vec<_> = this.model.spaces.iter().flat_map(|s| s.tabs.iter().map(move |t| (s, t))).flat_map(|(s, t)| {
            let (this, home) = (&*this, &home);
            t.root.panes().into_iter().map(move |p| json!({
                "space": this.model.space_name(s, home), "tab": Model::tab_name(s, t), "pane": p.title.clone().unwrap_or_else(|| this.model.default_pane_name(s, p, home)),
                "agent": p.terminal().and_then(|a| this.agent_name(a)), // macOS says /private/var for /var, once the program was asked.
                "folder": p.terminal().and_then(|a| this.cwds.get(a)).map(|cwd| std::fs::canonicalize(cwd).unwrap_or_else(|_| cwd.into())),
            }))
        }).collect();
        let pages: Vec<_> = this.chrome.walk().iter().map(|n| json!([n.id, n.hidden, n.active_child().map(|c| &c.id)])).collect();
        let agents: Vec<_> = mods::published("agents").as_array().into_iter().flatten().map(|a| json!([a["address"], this.agent_name(a["address"].as_str().unwrap())])).collect();
        let front: Vec<_> = this.model.spaces.iter().map(|s| json!([s.id, s.active, s.tabs.iter().map(|t| &t.focused).collect::<Vec<_>>()])).collect();
        json!({ "layout": layout, "panes": panes, "pages": pages, "agents": agents, "front": [this.model.active, front] })
    })
}

pub(super) fn set_up() -> Option<Before> {
    std::env::var_os("APOLLO_ON_CORE")?;
    let home = mods::home();
    let bin = resume::stand_in(&home, "claude");
    std::fs::write(home.join("next"), CONVERSATION).unwrap();
    let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
    // A login shell on a Mac sets its own.
    for profile in [".profile", ".zprofile"] { std::fs::write(home.join(profile), format!("PATH='{path}'\n")).unwrap(); }
    // SAFETY: nothing else runs yet; one test per process.
    unsafe {
        std::env::set_var("PATH", path);
        if std::path::Path::new(ZSH).exists() { std::env::set_var("SHELL", ZSH); }
    }
    for folder in ["code/storefront/src", "code/docs", "code/infra"] { std::fs::create_dir_all(home.join(folder)).unwrap(); }
    let (mut look, core) = on_core::start()?;
    let folder = |name: &str| home.join("code").join(name);
    look.run("space.new", json!({ "name": "storefront", "folder": folder("storefront") }));
    look.wait();
    look.run("tab.rename", json!({ "name": "dev server" }));
    look.run("pane.split", json!({ "direction": "right", "argv": SHELL }));
    look.wait();
    look.run("pane.rename", json!({ "name": "logs" }));
    look.run("pane.split", json!({ "direction": "down", "argv": SHELL }));
    look.wait();
    look.run("pane.resize", json!({ "direction": "up", "px": 90 }));
    look.run("pane.resize", json!({ "direction": "left", "px": 130 }));
    look.run("pane.split", json!({ "direction": "right", "mod": "files" }));
    look.run("tab.new", json!({ "argv": ["claude"] }));
    look.wait();
    look.run("tab.new", json!({ "name": "review", "mod": "changes" }));
    // Without a name: it is called after its folder.
    look.run("space.new", json!({ "folder": folder("docs") }));
    look.wait();
    look.run("space.new", json!({ "name": "infra", "folder": folder("infra") }));
    look.wait();
    let last = look.edit(|this, _, _| this.model.spaces[2].id.clone());
    look.run("space.move", json!({ "id": last, "index": 1 }));
    look.run("layout.select", json!({ "stack": "panel-body", "child": "files" }));
    look.run("layout.show", json!({ "id": "panel" }));
    let agents = |look: &mut Look| look.edit(|_, _, _| mods::published("agents").as_array().unwrap().iter().map(|a| a["address"].as_str().unwrap().to_owned()).collect::<Vec<_>>());
    until(&mut look, "the agent", |look| agents(look).len() == 1);
    let agent = agents(&mut look)[0].clone();
    look.run("agent.rename", json!({ "terminal": agent, "name": "Fix Login" }));
    let child = core.call("terminal.run", json!({ "argv": stand_in("codex"), "caller": agent })).unwrap()["address"].as_str().unwrap().to_owned();
    until(&mut look, "its child", |look| agents(look).len() == 2);
    look.run("agent.rename", json!({ "terminal": child, "name": "Second Look" }));
    // The window tells core every few seconds how its agents come back.
    let end = Instant::now() + Duration::from_secs(9);
    while Instant::now() < end { look.wait(); }
    let shown = shown(&mut look);
    assert_eq!((shown["layout"].as_array().unwrap().len(), shown["agents"].as_array().unwrap().len()), (3, 2), "{shown:#}");
    Some(Before { look, core, shown })
}

/// What a window that is opened now shows, in a process of its own.
pub(super) fn next_window() -> Value {
    let file = mods::home().join("next-window.json");
    let _ = std::fs::remove_file(&file);
    let ran = Command::new(std::env::current_exe().unwrap()).args(["--exact", "window::look::restore::the_next_window", "--nocapture", "--test-threads=1"]).env("APOLLO_NEXT_WINDOW", &file).output().unwrap();
    assert!(ran.status.success(), "{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap()
}

#[::std::prelude::v1::test]
fn the_next_window() {
    let Some(file) = std::env::var_os("APOLLO_NEXT_WINDOW") else { return };
    let (mut look, _core) = on_core::start().unwrap();
    let mut last = Value::Null;
    for _ in 0..12 {
        look.wait();
        let now = shown(&mut look);
        if now == last && look.edit(|this, _, _| !this.live.is_empty()) { break; }
        last = now;
    }
    look.wait();
    std::fs::write(file, shown(&mut look).to_string()).unwrap();
}

/// The same, but for the agents that ended with their programs.
pub(super) fn same(now: &Value, before: &Value, children: bool, when: &str) {
    let mut before = before.clone();
    if !children { before["agents"].as_array_mut().unwrap().retain(|a| a[1] != "Second Look"); }
    for part in ["layout", "panes", "front", "pages", "agents"] {
        assert_eq!(now[part], before[part], "{part}, {when}:\n{:#}\nwas\n{:#}", now[part], before[part]);
    }
}

/// How often the agent was started, and with what the last time.
fn started() -> Vec<String> {
    std::fs::read_to_string(mods::home().join("started")).unwrap().lines().map(|l| l.split_once(' ').unwrap().1.to_owned()).collect()
}

pub(super) fn in_its_conversation() {
    let end = Instant::now() + Duration::from_secs(30);
    while started().len() < 2 && Instant::now() < end { std::thread::sleep(Duration::from_millis(100)); }
    assert_eq!(started(), ["".to_owned(), format!("--resume {CONVERSATION}")]);
}

fn signal(name: &str, pid: u64) { let _ = Command::new("kill").args(["-s", name, &pid.to_string()]).status(); }

fn gone(pid: u64) {
    let end = Instant::now() + Duration::from_secs(20);
    while Command::new("kill").args(["-0", &pid.to_string()]).stderr(std::process::Stdio::null()).status().unwrap().success() {
        assert!(Instant::now() < end, "{pid} does not end");
        std::thread::sleep(Duration::from_millis(20));
    }
}

pub(super) fn restarted(look: &mut Look) {
    until(look, "the window is connected again", |look| look.edit(|this, _, _| this.core.call_timeout("terminal.list", json!({}), Duration::from_secs(1)).is_ok()));
    for _ in 0..3 { look.wait(); }
}

#[::std::prelude::v1::test]
fn everything_is_there_after_the_window_closed_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    before.look.edit(|this, window, cx| this.drain_documents(window, cx));
    drop(before.look);
    same(&next_window(), &before.shown, true, "a new window");
    assert_eq!(started().len(), 1, "the agent ran on");
}

#[::std::prelude::v1::test]
fn everything_is_there_after_core_restarted_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    assert!(Command::new("apc").args(["server", "restart"]).output().unwrap().status.success());
    restarted(&mut before.look);
    same(&shown(&mut before.look), &before.shown, true, "the same window");
    drop(before.look);
    same(&next_window(), &before.shown, true, "a new window");
    assert_eq!(started().len(), 1, "the agent ran on");
}

/// As `apc update` does: another program takes the place of the one that runs, and core restarts into it.
#[::std::prelude::v1::test]
fn everything_is_there_after_core_was_updated_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    let new = mods::home().join("bin/apollo-core");
    std::fs::copy(crate::core_bin::path(), &new).unwrap();
    std::os::unix::fs::symlink("apollo-core", new.with_file_name("apc")).unwrap();
    assert!(Command::new(new.with_file_name("apc")).args(["server", "restart"]).output().unwrap().status.success());
    restarted(&mut before.look);
    same(&shown(&mut before.look), &before.shown, true, "the same window");
    drop(before.look);
    same(&next_window(), &before.shown, true, "a new window");
    assert_eq!(started().len(), 1, "the agent ran on");
}

#[::std::prelude::v1::test]
fn everything_is_there_after_core_was_killed_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    let (core, _) = pids(&before.core);
    signal("KILL", core);
    restarted(&mut before.look);
    same(&shown(&mut before.look), &before.shown, true, "the same window");
    drop(before.look);
    same(&next_window(), &before.shown, true, "a new window");
    assert_eq!(started().len(), 1, "the agent ran on");
}

/// Every program ended with it. An agent another one started ends with that one.
#[::std::prelude::v1::test]
fn everything_is_there_after_core_and_its_holder_were_killed_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    crash(&before.core);
    restarted(&mut before.look);
    in_its_conversation();
    before.look.wait();
    same(&shown(&mut before.look), &before.shown, false, "the same window");
    drop(before.look);
    same(&next_window(), &before.shown, false, "a new window");
    assert_eq!(started().len(), 2, "once");
}

/// The computer shuts down: the system ends everybody in any order. Here first the programs, which
/// the window sees, then core.
#[::std::prelude::v1::test]
fn everything_is_there_after_the_computer_was_shut_down_on_a_real_core() {
    let Some(mut before) = set_up() else { return };
    let (core, holders) = pids(&before.core);
    let list = before.core.call("terminal.list", json!({})).unwrap()["terminals"].as_array().unwrap().clone();
    for terminal in &list {
        for pid in [&terminal["foreground"]["pid"], &terminal["pid"]] { signal("HUP", pid.as_u64().unwrap()); }
    }
    let hung_up = Instant::now();
    until(&mut before.look, "the window saw the shells end, and saved it", |_| {
        let core = Core::connect().unwrap();
        let list = core.call("terminal.list", json!({ "all": true })).unwrap();
        let ended: Vec<_> = list["terminals"].as_array().unwrap().iter().filter(|t| t["reason"] == "exited" && t["keep"] == true).map(|t| t["address"].clone()).collect();
        let saved = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap()["value"]["workspaces"].to_string();
        // The two of `SHELL`, and with zsh the three that are plain shells.
        ended.len() >= if std::path::Path::new(ZSH).exists() { 5 } else { 2 } && ended.iter().all(|t| !saved.contains(&format!("\"terminal\":{t}")))
    });
    assert!(hung_up.elapsed() < Duration::from_secs(4), "too slow to be one shutdown: {:?}", hung_up.elapsed());
    drop(before.look);
    signal("TERM", core);
    gone(core);
    for holder in holders { signal("KILL", holder); }
    same(&next_window(), &before.shown, false, "a new window");
    in_its_conversation();
}
