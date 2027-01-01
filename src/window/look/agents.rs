//! Agents and their names on a real apollo-core (`scripts/on-core`): what a hook says brings each
//! back in its conversation, here and on another machine, and a name means one agent in every client.
use super::{on_core::{self, reached, start}, *};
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

/// Core says which agent is in front, with its process, and that there is none any more. Core's own tests have Windows.
#[cfg(unix)]
#[::std::prelude::v1::test]
fn core_says_which_agent_is_in_front_on_a_real_core() {
    let Some((mut look, _core)) = start() else { return };
    let program = mods::home().join("amp");
    std::fs::copy("/bin/sh", &program).unwrap();
    let live = |look: &mut Look| look.edit(|this, _, _| this.live.values().next().cloned().unwrap_or_default());
    // Its shell stays when it ends.
    look.run("space.new", json!({ "argv": ["/bin/sh"] }));
    until(&mut look, "the shell is in front", |look| live(look)["foreground"]["pid"].is_u64() && live(look).get("agent") == Some(&Value::Null));
    assert!(agents(&mut look).is_empty());
    look.wait();
    let keys = format!("{}\n", program.display());
    look.edit(|this, _, _| { let t = this.live.keys().next().unwrap().clone(); this.core.call("terminal.send", json!({ "terminal": t, "text": keys })).unwrap(); });
    until(&mut look, "core found it", |look| { let record = live(look); record["agent"]["kind"] == "amp" && record["agent"]["pid"] == record["foreground"]["pid"] });
    until(&mut look, "it is in the list", |look| agents(look).len() == 1);
    look.edit(|this, _, _| { let t = this.live.keys().next().unwrap().clone(); this.core.call("terminal.send", json!({ "terminal": t, "text": "exit\n" })).unwrap(); });
    until(&mut look, "it is gone", |look| live(look)["agent"].is_null() && agents(look).is_empty());
}

/// The names of everything that this window shows, for each terminal with a pane, and what the core says.
fn names_of_all(look: &mut Look, core: &Core) -> (Value, Value) {
    let here = look.edit(|_, _, _| {
        let (spaces, panes, agents) = (mods::published("spaces"), mods::published("panes"), mods::published("agents"));
        let spaces = spaces.as_array().unwrap();
        panes.as_array().unwrap().iter().map(|pane| {
            let (space, tab) = spaces.iter().find_map(|space| Some((space, space["tabs"].as_array()?.iter().find(|tab| tab["id"] == pane["tab"])?))).unwrap();
            let agent = agents.as_array().unwrap().iter().find(|agent| agent["address"] == pane["terminal"]);
            assert!(agent.is_none_or(|agent| agent["names"] == pane["names"]), "{agent:?} {pane}");
            json!([pane["terminal"], pane["names"]["agent"], pane["names"]["short"], tab["title"], space["name"]])
        }).collect::<Vec<_>>()
    });
    let there: Vec<_> = here.iter().map(|one| {
        let names = &core.call("terminal.get", json!({ "terminal": one[0] })).unwrap()["names"];
        json!([one[0], names["agent"], names["short"], names["tab"], names["workspace"]])
    }).collect();
    (json!(here), json!(there))
}

/// The window, the core and with it `apc ls` and messages between agents have one name for each agent, tab and space.
fn everything_has_one_name(on: Option<&str>) {
    let Some((mut look, core)) = start() else { return };
    let machine = on.map(|name| {
        let machine = on_core::Machine::new();
        core.call_timeout("machine.add", json!({ "via": machine.via(), "name": name }), Duration::from_secs(30)).unwrap();
        look.wait();
        machine
    });
    let root = mods::home().join("named");
    for folder in ["shop/.git", "shop/src", "docs/.git"] { std::fs::create_dir_all(root.join(folder)).unwrap(); }
    let folder = root.join("shop/src");
    // What is typed into it is the title of its session.
    let agent = script_file(&root.join("agent.sh"), "printf '\\033]7501;state=idle:app=claude-code\\033\\\\ready\\n'\nwhile read -r title; do printf '\\033]2;%s\\007' \"$title\"; done\n");
    // The terminals of the space: the first is a shell, the second the agent. What each step expects of them: the
    // whole and the short name, the tab and the space.
    let step = |look: &mut Look, what: &str, expected: &[[&str; 4]]| {
        until(look, what, |look| {
            let (here, there) = names_of_all(look, &core);
            here == there && here.as_array().unwrap().iter().map(|one| json!([one[1], one[2], one[3], one[4]])).collect::<Vec<_>>() == expected.iter().map(|one| json!(one)).collect::<Vec<_>>()
        });
    };
    look.run("space.new", json!({ "folder": folder, "argv": [sh()], "machine": on.unwrap_or_default() }));
    step(&mut look, "a shell", &[["shop \u{b7} shop #1", "shop #1", "shop #1", "shop"]]);
    look.run("tab.new", json!({ "folder": folder, "argv": agent }));
    until(&mut look, "the agent", |look| agents(look).len() == 1);
    let terminal = agents(&mut look)[0].clone();
    let shell = |space: &str| [format!("{space} \u{b7} shop #1"), "shop #1".into(), "shop #1".into(), space.to_owned()];
    let both = |look: &mut Look, what: &str, shell: [String; 4], agent: [&str; 4]| step(look, what, &[shell.each_ref().map(String::as_str), agent]);
    both(&mut look, "an agent without a title", shell("shop"), ["shop \u{b7} shop #2", "shop #2", "shop #2", "shop"]);
    look.keys("F i x space i t enter");
    both(&mut look, "the title of its session", shell("shop"), ["shop \u{b7} Fix it", "Fix it", "Fix it", "shop"]);
    let listed = std::process::Command::new("apc").args(["ls", "--json"]).output().unwrap();
    let listed: Value = serde_json::from_slice(&listed.stdout).unwrap();
    let of = listed["terminals"].as_array().unwrap().iter().find(|one| one["address"] == terminal.as_str()).unwrap();
    assert_eq!(["agent_name", "tab_name", "workspace_name"].map(|name| of[name].as_str().unwrap()), ["shop \u{b7} Fix it", "Fix it", "shop"], "{of}");
    look.keys("P l a n space i t enter");
    both(&mut look, "another title", shell("shop"), ["shop \u{b7} Plan it", "Plan it", "Plan it", "shop"]);
    // Each name that a person gives, and what is left when it is taken away again.
    look.run("space.rename", json!({ "name": "Store" }));
    both(&mut look, "a named space", shell("Store"), ["Store \u{b7} Plan it", "Plan it", "Plan it", "Store"]);
    look.run("tab.rename", json!({ "name": "deploy" }));
    both(&mut look, "a named tab with one agent", shell("Store"), ["deploy", "deploy", "deploy", "Store"]);
    look.run("pane.rename", json!({ "name": "server" }));
    both(&mut look, "a named pane", shell("Store"), ["server", "server", "deploy", "Store"]);
    look.run("agent.rename", json!({ "terminal": terminal, "name": "App dev" }));
    both(&mut look, "a named agent", shell("Store"), ["App dev", "App dev", "deploy", "Store"]);
    look.run("tab.rename", json!({ "name": "" }));
    both(&mut look, "its tab is called after it", shell("Store"), ["App dev", "App dev", "App dev", "Store"]);
    look.run("agent.rename", json!({ "terminal": terminal, "name": "" }));
    look.run("pane.rename", json!({ "name": "" }));
    look.run("space.rename", json!({ "name": "" }));
    both(&mut look, "no names", shell("shop"), ["shop \u{b7} Plan it", "Plan it", "Plan it", "shop"]);
    // The space goes where its first terminal goes. Not on another machine with Windows: core sees no `cd` in a Git
    // shell that other shells started (https://github.com/apollo-dev-tools/apollo-core/issues/78).
    if cfg!(windows) && on.is_some() { return; }
    look.run("tab.select", json!({ "index": 1 }));
    look.settle();
    look.keys("c d space . . / . . / d o c s enter");
    both(&mut look, "another checkout", ["docs \u{b7} docs #1", "docs #1", "docs #1", "docs"].map(str::to_owned), ["docs \u{b7} Plan it", "Plan it", "Plan it", "docs"]);
    // Its program ends, and the shell that stays goes on in the folder it has, and elsewhere. On Windows that is PowerShell.
    look.keys("e x i t enter");
    both(&mut look, "the shell that stays", shell("shop"), ["shop \u{b7} Plan it", "Plan it", "Plan it", "shop"]);
    look.keys("c d space . . / . . / d o c s enter");
    both(&mut look, "that shell in another checkout", ["docs \u{b7} docs #1", "docs #1", "docs #1", "docs"].map(str::to_owned), ["docs \u{b7} Plan it", "Plan it", "Plan it", "docs"]);
    // The same in a new terminal, which has only the shell of its machine.
    look.run("space.new", json!({ "folder": folder, "machine": on.unwrap_or_default() }));
    let last = |look: &mut Look, short: &str| {
        let (here, there) = names_of_all(look, &core);
        here == there && here.as_array().is_some_and(|all| all.len() == 3 && all[2][2] == short)
    };
    until(&mut look, "a new terminal", |look| last(look, "shop #1"));
    look.settle();
    look.keys("c d space . . / . . / d o c s enter");
    until(&mut look, "the new terminal in another checkout", |look| last(look, "docs #1"));
    drop(machine);
}

#[::std::prelude::v1::test]
fn everything_has_one_name_on_a_real_core() { everything_has_one_name(None); }

#[::std::prelude::v1::test]
fn everything_on_another_machine_has_one_name_on_a_real_core() { everything_has_one_name(Some("box")); }
