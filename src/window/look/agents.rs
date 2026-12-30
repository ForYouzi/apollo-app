//! Agents and their names on a real apollo-core (`scripts/on-core`): what a hook says brings each
//! back in its conversation, here and on another machine, and a name means one agent in every client.
use super::{on_core::{reached, start}, *};
use crate::{integration, names, resume};

const HERE: &str = "11111111-2222-3333-4444-555555555555";
const THERE: &str = "22222222-3333-4444-5555-666666666666";
const HOOK: &str = if cfg!(windows) { "apollo-agent-state.ps1" } else { "apollo-agent-state.sh" };

fn labels(core: &Core, terminal: &str) -> Value {
    core.call("terminal.get", json!({ "terminal": terminal })).map(|t| t["labels"].clone()).unwrap_or_default()
}

/// How a stand-in was started, each time.
fn started(home: &std::path::Path) -> Vec<String> {
    std::fs::read_to_string(home.join("started")).unwrap_or_default().lines().map(|l| l.split_once(' ').unwrap().1.to_owned()).collect()
}

/// A stand-in for an agent that its shell finds, in a home where it was used before.
fn install(home: &std::path::Path, kind: &str, conversation: &str) {
    let bin = resume::stand_in(home, kind);
    std::fs::write(home.join("next"), conversation).unwrap();
    std::fs::create_dir_all(home.join(format!(".{kind}"))).unwrap();
    // A login shell on a Mac sets its own. On Windows scripts/on-core puts the folder on the PATH of the account.
    if cfg!(windows) { return; }
    for profile in [".profile", ".zprofile"] { std::fs::write(home.join(profile), format!("PATH='{}'\n", resume::path_with(&bin))).unwrap(); }
}

fn agents(look: &mut Look) -> Vec<String> {
    look.edit(|_, _, _| mods::published("agents").as_array().unwrap().iter().map(|a| a["address"].as_str().unwrap().to_owned()).collect())
}

fn name(look: &mut Look, terminal: &str) -> Option<String> { look.edit(|this, _, _| this.agent_name(terminal).map(str::to_owned)) }

#[::std::prelude::v1::test]
fn agents_of_two_kinds_are_back_here_and_on_another_machine_on_a_real_core() {
    if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
    let home = mods::home();
    let there = home.join("box");
    install(&home, "claude", HERE);
    let Some((mut look, core)) = start() else { return };
    let machine = on_core::Machine::new();
    install(&there, "codex", THERE);
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();

    // The hooks go in as with `apollo-app integration`.
    let settings = home.join(".claude/settings.json");
    let mine = "{\n  \"theme\" : \"dark\",\n  \"hooks\": {\"Stop\": [ {\"hooks\": []} ]}\n}\n";
    std::fs::write(&settings, mine).unwrap();
    for (agent, on) in [("claude", None), ("codex", Some("box"))] { integration::does(&core, &["install", agent], on).unwrap(); }
    // On Windows its line in the settings is encoded.
    let state = integration::does(&core, &["status"], None).unwrap();
    assert!(state.iter().any(|line| line.starts_with("claude: current (v")), "{state:?}");
    assert!(there.join(".codex").join(HOOK).exists() && !home.join(".codex").exists());

    look.run("space.new", json!({ "name": "storefront", "folder": home, "argv": ["claude", "--model", "opus", "the first message"] }));
    look.run("space.new", json!({ "name": "remote", "machine": "box", "argv": ["codex", "--yolo"] }));
    until(&mut look, "both agents", |look| agents(look).len() == 2);
    let (local, remote) = { let mut all = agents(&mut look); all.sort_by_key(|a| a.contains('/')); (all[0].clone(), all[1].clone()) };
    until(&mut look, "their hooks", |_| labels(&core, &local)["apollo.conversation"] == format!("claude/{HERE}") && labels(&core, &remote)["apollo.conversation"] == format!("codex/{THERE}"));
    until(&mut look, "how they start again", |_| [&local, &remote].iter().all(|t| labels(&core, t)["apollo.resume"].as_str().is_some_and(|l| l.contains("{conversation}"))));
    // One name on each machine: they are two agents.
    for terminal in [&local, &remote] { look.run("agent.rename", json!({ "terminal": terminal, "name": "Fix login" })); }
    until(&mut look, "their names", |look| [&local, &remote].iter().all(|t| name(look, t).as_deref() == Some("Fix login")));
    look.wait();
    assert_eq!((started(&home).len(), started(&there).len()), (1, 1));

    let crash = |core: &Core| {
        let status = reached("apc server status --json").output().unwrap();
        let status: Value = serde_json::from_slice(&status.stdout).unwrap();
        for pid in status["holders"].as_array().unwrap().iter().map(|h| &h["pid"]).chain([&status["pid"]]) {
            kill(pid.as_u64().unwrap());
        }
        resume::crash(core);
    };
    // Twice, and between the two losses the agents have said nothing yet.
    for folder in [&home, &there] { std::fs::write(folder.join("quiet"), "").unwrap(); }
    let mut core = core;
    for times in [2, 3] {
        let before = [&local, &remote].map(|t| labels(&core, t)["apollo.conversation-pid"].clone());
        crash(&core);
        until(&mut look, "both are started again", |_| started(&home).len() == times && started(&there).len() == times);
        assert_eq!(started(&home).last().unwrap(), &format!("--model opus --resume {HERE}"));
        assert_eq!(started(&there).last().unwrap(), &format!("resume {THERE} --yolo"));
        until(&mut look, "their names are back", |look| [&local, &remote].iter().all(|t| name(look, t).as_deref() == Some("Fix login")));
        core = Core::connect().unwrap();
        until(&mut look, "the conversations are theirs", |_| [&local, &remote].iter().zip(&before).all(|(t, before)| { let now = &labels(&core, t)["apollo.conversation-pid"]; now.is_string() && now != before }));
        // Core gives up on one that is lost within ten seconds of coming back.
        let at = Instant::now();
        while at.elapsed() < Duration::from_secs(11) { look.wait(); }
        assert_eq!((started(&home).len(), started(&there).len()), (times, times), "once");
    }

    // Out again: the person's file is as it was.
    integration::does(&core, &["uninstall", "claude"], None).unwrap();
    assert_eq!(std::fs::read_to_string(&settings).unwrap(), mine);
    assert!(!home.join(".claude/hooks").join(HOOK).exists());
}

/// A folder that can go while programs are in it. On Windows only a link to one can.
fn make_folder(folder: &std::path::Path) {
    let to = if cfg!(windows) { folder.with_extension("real") } else { folder.into() };
    std::fs::create_dir(&to).unwrap();
    if cfg!(windows) { assert!(std::process::Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).args([folder, &to]).status().unwrap().success()); }
}

/// Two agents whose folders are gone when core comes back: each waits in its pane with its
/// conversation. One goes on by itself when its folder is there again, the other in another folder.
#[::std::prelude::v1::test]
fn agents_whose_folders_are_gone_wait_for_them_on_a_real_core() {
    if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
    let home = mods::home();
    install(&home, "claude", HERE);
    let Some((mut look, core)) = start() else { return };
    let folders = ["api", "web"].map(|name| home.join(name));
    let mut terminals = Vec::new();
    for (folder, conversation) in folders.iter().zip([HERE, THERE]) {
        make_folder(folder);
        std::fs::write(home.join("next"), conversation).unwrap();
        look.run("space.new", json!({ "name": folder.file_name().unwrap().to_str().unwrap(), "folder": folder, "argv": ["claude", "--model", "opus"] }));
        until(&mut look, "the agent", |look| agents(look).len() == terminals.len() + 1);
        let new = agents(&mut look).into_iter().find(|t| !terminals.contains(t)).unwrap();
        until(&mut look, "its conversation", |_| started(&home).len() == terminals.len() + 1);
        terminals.push(new);
    }
    // The window tells core every few seconds how its agents come back.
    let at = Instant::now();
    while at.elapsed() < Duration::from_secs(9) { look.wait(); }
    let panes = |look: &mut Look| look.edit(|this, _, _| terminals.iter().map(|t| this.model.pane_of(t)).collect::<Vec<_>>());
    let toasts = |look: &mut Look| look.edit(|this, _, _| this.overlays.iter().filter(|o| o.kind == OverlayKind::Toast)
        .filter_map(|o| o.instance.as_ref()?.props["body"].as_str().map(str::to_owned)).filter(|body| body.contains("is gone")).collect::<Vec<_>>());
    let before = panes(&mut look);
    assert!(before.iter().all(Option::is_some));

    for folder in &folders { std::fs::remove_dir(folder).unwrap(); }
    resume::crash(&core);
    let missing = |look: &mut Look, t: &str| look.edit(|this, _, _| this.live.get(t).and_then(|r| r["missing_folder"].as_str().map(str::to_owned)));
    until(&mut look, "both wait", |look| terminals.iter().zip(&folders).all(|(t, f)| missing(look, t).as_deref() == f.to_str()));
    look.wait();
    let told = toasts(&mut look);
    assert_eq!(told.len(), 2, "each once: {told:?}");
    assert!(folders.iter().all(|f| told.iter().any(|body| body.contains(f.to_str().unwrap()))), "{told:?}");
    assert_eq!((started(&home).len(), panes(&mut look)), (2, before.clone()), "none was started, and both keep their panes");

    std::fs::create_dir(&folders[0]).unwrap();
    until(&mut look, "the first goes on", |_| started(&home).len() == 3);
    assert_eq!(started(&home)[2], format!("--model opus --resume {HERE}"));
    let other = home.join("moved");
    std::fs::create_dir(&other).unwrap();
    look.run("terminal.start_again", json!({ "terminal": terminals[1], "folder": other }));
    until(&mut look, "the second goes on", |_| started(&home).len() == 4);
    assert_eq!(started(&home)[3], format!("--model opus --resume {THERE}"));
    until(&mut look, "neither waits", |look| terminals.iter().all(|t| missing(look, t).is_none()));
    let core = Core::connect().unwrap();
    for (terminal, folder) in terminals.iter().zip([&folders[0], &other]) {
        let record = core.call("terminal.get", json!({ "terminal": terminal })).unwrap();
        assert_eq!(std::fs::canonicalize(record["cwd"].as_str().unwrap()).unwrap(), std::fs::canonicalize(folder).unwrap(), "{record}");
    }
    look.wait();
    assert_eq!((panes(&mut look), toasts(&mut look).len()), (before, 2), "where they were, and nothing more was said");
}

/// A hook changes the settings of a person only if they still are what the plan was made from.
#[::std::prelude::v1::test]
fn a_file_that_somebody_changed_meanwhile_is_not_written_over_on_a_real_core() {
    use base64::{Engine as _, engine::general_purpose::STANDARD};
    let Some((mut look, core)) = start() else { return };
    let machine = on_core::Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    for (on, home) in [(None, mods::home()), (Some("box"), mods::home().join("box"))] {
        let path = home.join("settings.json");
        let write = |text: &str, only: Value| {
            let done = integration::write(&core, &path, text, only, on).map_err(|e| e.to_string());
            (done, std::fs::read_to_string(&path).unwrap())
        };
        let still = |old: &str| json!({ "replaces": STANDARD.encode(old) });
        let refused = |(done, now): (Result<(), String>, String), theirs: &str| {
            assert!(done.unwrap_err().contains("was changed meanwhile"), "{on:?}");
            assert_eq!(now, theirs, "{on:?}");
        };
        assert_eq!(write("ours", json!({ "create": true })), (Ok(()), "ours".into()));
        std::fs::write(&path, "theirs").unwrap();
        refused(write("again", json!({ "create": true })), "theirs");
        refused(write("again", still("ours")), "theirs");
        assert_eq!(write("both", still("theirs")), (Ok(()), "both".into()));
        std::fs::write(&path, "").unwrap();
        refused(write("again", still("both")), "");
        refused(write("again", json!({ "create": true })), "");
        assert_eq!(write("new", still("")), (Ok(()), "new".into()));
    }
}

#[::std::prelude::v1::test]
fn a_name_means_one_agent_in_every_client_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    look.run("space.new", json!({ "name": "storefront", "argv": stand_in("claude") }));
    until(&mut look, "the first agent", |look| agents(look).len() == 1);
    look.run("pane.split", json!({ "direction": "right", "argv": stand_in("codex") }));
    until(&mut look, "the second agent", |look| agents(look).len() == 2);
    let mut all = agents(&mut look);
    all.sort();
    let [first, second] = &all[..] else { panic!("{all:?}") };
    look.run("agent.rename", json!({ "terminal": first, "name": "Fix login" }));
    until(&mut look, "its name", |look| name(look, first).as_deref() == Some("Fix login"));
    let refused = look.edit(|this, window, cx| this.run_as("agent.rename", json!({ "terminal": second, "name": "Fix login" }), false, window, cx));
    assert_eq!(refused["error"], names::TAKEN);
    // The box of a person says it too, and stays.
    look.run("terminal.peek", json!({ "terminal": "Fix login" }));
    look.close();
    look.edit(|this, window, cx| this.run("agent.rename", json!({ "terminal": second }), window, cx));
    look.settle();
    look.keys("F i x space l o g i n enter");
    look.take("name-in-use");
    let open = |look: &mut Look| look.edit(|this, _, _| this.overlays.iter().any(|o| o.id == "rename"));
    assert!(open(&mut look), "it is still open");
    look.keys("s enter");
    until(&mut look, "another name", |look| !open(look) && name(look, second).as_deref() == Some("Fix logins"));
    look.run("agent.rename", json!({ "terminal": second, "name": "" }));
    until(&mut look, "no name", |look| name(look, second).is_none());

    // Apollo TUI gives a name in the document, and this window shows it. No clock moves meanwhile.
    let given = |name: &'static str| {
        let agent = names::Agent { terminal: second.clone(), kind: Some("codex".into()), session: None, label: None };
        names::change(&core, "", None, |names| { names.give(name, agent.running(), None); Ok(()) }).unwrap();
        Instant::now()
    };
    let at = given("Tests");
    while name(&mut look, second).as_deref() != Some("Tests") {
        look.cx.run_until_parked();
        assert!(at.elapsed() < Duration::from_secs(1), "too late");
        std::thread::sleep(Duration::from_millis(1));
    }
    println!("a name from another client: {} ms", at.elapsed().as_millis());
    until(&mut look, "its label", |_| labels(&core, second)["apollo.name"] == "Tests" && labels(&core, second)["apollo.name-kind"] == "codex");
    // One that knows only labels: the older terminal keeps the name.
    core.call("terminal.label", json!({ "terminal": second, "labels": { "apollo.name": "Fix login" } })).unwrap();
    until(&mut look, "a number behind it", |look| name(look, second).as_deref() == Some("Fix login 2"));
    until(&mut look, "on the label too", |_| labels(&core, second)["apollo.name"] == "Fix login 2");
    assert_eq!(name(&mut look, first).as_deref(), Some("Fix login"));

    // It ends: its name is free, and gone from the document with its terminal.
    core.call("terminal.kill", json!({ "terminal": first })).unwrap();
    until(&mut look, "it is gone", |look| agents(look).len() == 1);
    look.run("agent.rename", json!({ "terminal": "Fix login 2", "name": "Fix login" }));
    until(&mut look, "the free name", |look| name(look, second).as_deref() == Some("Fix login"));
    until(&mut look, "nothing is left of the first", |_| {
        let (names, _) = names::read(&core, "").unwrap();
        names.live.len() == 1 && names.dormant.is_empty()
    });
}
