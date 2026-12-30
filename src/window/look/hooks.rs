//! Hooks of mods on a real apollo-core (`scripts/on-core`), with the window and without one.
use super::{on_core::start, *};

#[::std::prelude::v1::test]
fn hooks_of_a_mod_run_with_and_without_a_window_on_a_real_core() {
    if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
    let (dir, heard) = (mods::app_dir().join("mods/notes"), mods::home().join("heard"));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(&heard, "").unwrap();
    // Beside it all that each was told, for a test that fails.
    let line = format!("echo \"$APOLLO_PLUGIN_EVENT $APOLLO_WORKSPACE_ID $APOLLO_TAB_ID $APOLLO_PANE_ID\" >>'{0}'; echo \"$APOLLO_PLUGIN_EVENT_JSON\" >>'{0}.json'", heard.display());
    let tell = json!(script_file(&mods::home().join("tell.sh"), &line));
    let hook = |on: &str| format!("[[events]]\non = \"{on}\"\ncommand = {tell}\n");
    let events = ["tab.created", "tab.focused", "pane.closed", "pane.exited", "pane.agent_status_changed"].map(hook).concat();
    let manifest = dir.join("apollo-plugin.toml");
    std::fs::write(&manifest, format!("[[startup]]\ncommand = {tell}\n{events}")).unwrap();
    let (mut look, core) = start().unwrap();
    // Each once, whatever the order.
    let mut said = Vec::new();
    let mut hears = |look: Option<&mut Look>, new: &[&str]| {
        said.extend(new.iter().map(|line| (*line).to_owned()));
        said.sort();
        let lines = || { let mut all: Vec<_> = std::fs::read_to_string(&heard).unwrap().lines().map(|line| line.trim_end().to_owned()).collect(); all.sort(); all };
        let end = Instant::now() + Duration::from_secs(30);
        let mut look = look;
        while lines() != said {
            if let Some(look) = look.as_mut() { look.wait(); }
            assert!(Instant::now() < end, "{:?}, not {said:?}: {}{}", lines(), std::fs::read_to_string(heard.with_extension("json")).unwrap_or_default(), crate::on_core::screens());
            std::thread::sleep(Duration::from_millis(50));
        }
        // And no second time.
        std::thread::sleep(Duration::from_millis(500));
        assert_eq!(lines(), said);
    };
    hears(Some(&mut look), &["startup"]);
    look.run("space.new", json!({ "name": "work", "argv": sleeper() }));
    hears(Some(&mut look), &["tab.created w1 w1:t1"]);
    let shell = look.edit(|this, _, _| this.model.address_of("w1:p1").unwrap());
    look.run("tab.new", json!({ "argv": script("read x") }));
    hears(Some(&mut look), &["tab.created w1 w1:t2", "tab.focused w1 w1:t2"]);
    look.run("pane.split", json!({ "direction": "right", "argv": sleeper() }));
    look.wait();
    look.run("pane.close", json!({}));
    hears(Some(&mut look), &["pane.closed w1  w1:p3"]);

    // The window is closed. An agent works, and a program ends by itself.
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    drop(look);
    let method = "terminal.report";
    for state in ["working", "blocked"] {
        core.call(method, json!({ "terminal": shell, "app": "codex", "state": state })).unwrap();
        std::thread::sleep(Duration::from_secs(3));
    }
    hears(None, &["pane.agent_status_changed w1 w1:t1 w1:p1"; 2]);
    let program = core.call("terminal.list", json!({})).unwrap()["terminals"].as_array().unwrap().iter().find(|t| t["labels"]["apollo.pane"] == "w1:p2").unwrap()["address"].clone();
    // It leaves a shell behind, which ends too.
    for line in ["x", "exit"] {
        core.call("terminal.send", json!({ "terminal": program, "text": line })).unwrap();
        std::thread::sleep(Duration::from_secs(2));
    }
    hears(None, &["pane.exited w1 w1:t2 w1:p2"]);

    // What they did is there for the next window, and a mod that goes takes its hooks along.
    let mut look = open("core", mods::app_dir(), Default::default(), |_| Core::connect().unwrap());
    look.wait();
    let asks = |look: &mut Look, name: &str, args: Value| {
        let (reply, answer) = std::sync::mpsc::channel();
        look.edit(|this, window, cx| this.handle(Request::Control { cmd: json!({ "do": name, "args": args }), reply }, window, cx));
        let end = Instant::now() + Duration::from_secs(20);
        loop {
            if let Ok(answer) = answer.try_recv() { return answer; }
            assert!(Instant::now() < end, "{name}");
            look.wait();
        }
    };
    let list = asks(&mut look, "hooks.list", json!({}));
    assert_eq!(list["hooks"].as_array().unwrap().iter().filter(|h| h["id"] == "notes" && h["client"] == "app" && h["runs"] == true).count(), 6, "{list}");
    let runs = asks(&mut look, "hooks.runs", json!({ "id": "notes", "limit": 3 }));
    let runs = runs["runs"].as_array().unwrap();
    assert!(runs.len() == 3 && runs.iter().all(|run| run["state"] == "done" && run["exit_code"] == 0), "{runs:?}");
    std::fs::remove_file(&manifest).unwrap();
    look.edit(|this, _, cx| this.read_hooks(cx));
    let script = || core.call("terminal.get", json!({ "terminal": "apollo-hooks" })).is_ok_and(|t| t["state"] == "live");
    let end = Instant::now() + Duration::from_secs(30);
    while script() { look.wait(); assert!(Instant::now() < end, "the script goes with the last hook"); }
    // One that comes now is too late for the start of this session.
    let late = mods::app_dir().join("mods/late");
    std::fs::create_dir_all(&late).unwrap();
    std::fs::write(late.join("apollo-plugin.toml"), format!("[[startup]]\ncommand = {tell}\n[[events]]\non = \"tab.created\"\ncommand = {tell}\n")).unwrap();
    look.edit(|this, _, cx| this.read_hooks(cx));
    let end = Instant::now() + Duration::from_secs(30);
    while !script() { look.wait(); assert!(Instant::now() < end, "the script runs for it"); }
    let before = std::fs::read_to_string(&heard).unwrap();
    look.run("tab.new", json!({ "argv": sleeper() }));
    until(&mut look, "its own event", |_| std::fs::read_to_string(&heard).unwrap() != before);
    let new = std::fs::read_to_string(&heard).unwrap()[before.len()..].to_owned();
    assert!(new.starts_with("tab.created ") && !new.contains("startup"), "{new}");
}
