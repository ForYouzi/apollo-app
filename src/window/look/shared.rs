//! The layout that this window shares with Apollo TUI and other windows, on a real apollo-core
//! (`scripts/on-core`): what one leaves the other goes on with, a change is in the other within
//! half a second, and what a client that died left half done is finished.
use super::{on_core::start, *};
use apollo_layout::{Intent, Layout, Made, Pane, Spot, Split, What, Writer, label_changes, start_labels};

/// Another client, as Apollo TUI is one: it knows the core and the layout, nothing of the window.
struct Other { core: Arc<Core>, on: Option<&'static str>, by: Writer, ops: usize }

impl Other {
    fn new(on: Option<&'static str>) -> Other {
        let core = Core::connect().unwrap();
        let by = Writer::here(core.hello["core"]["id"].as_str().unwrap());
        Other { core, on, by, ops: 0 }
    }

    /// One whose process ended.
    fn dead(on: Option<&'static str>) -> Other {
        let mut ended = std::process::Command::new("true").spawn().unwrap();
        ended.wait().unwrap();
        let mut other = Other::new(on);
        other.by.pid = ended.id();
        other
    }

    fn at(&self, terminal: &str) -> String { crate::mirror::qualify(terminal, self.on) }

    fn layout(&self) -> (Layout, u64) {
        let document = self.core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT, "on": self.on })).unwrap();
        (Layout::read(document["value"].clone()).unwrap(), document["version"].as_u64().unwrap())
    }

    /// The change is written. What has to end, and the ids that it made.
    fn write(&self, intent: &Intent) -> (Vec<String>, Made) {
        loop {
            let (before, version) = self.layout();
            let done = before.apply(intent).unwrap();
            match self.core.call("doc.set", json!({ "name": apollo_layout::DOCUMENT, "on": self.on, "version": version, "value": done.layout })) {
                Err(e) if crate::apc::error_kind(&e) == Some("conflict") => continue,
                written => { written.unwrap(); }
            }
            for (terminal, labels) in label_changes(&before, &done.layout) {
                let labels: serde_json::Map<_, _> = labels.into_iter().map(|(name, value)| (name.to_owned(), value.unwrap_or_default().into())).collect();
                self.core.call("terminal.label", json!({ "terminal": self.at(&terminal), "labels": labels })).unwrap();
            }
            return (done.kill, done.made);
        }
    }

    fn begin(&mut self, to: Spot) -> String {
        self.ops += 1;
        let op = format!("other-{}", self.ops);
        let mut content = Pane::new(String::new());
        content.terminal = None;
        self.write(&Intent::Begin { op: op.clone(), content: Box::new(content), to, by: self.by.clone(), now_ms: model::now_ms() });
        op
    }

    fn started(&self, op: &str) -> String {
        let mut labels = json!(start_labels(&self.layout().0, op));
        labels["apollo.by"] = "tui".into();
        let run = json!({ "argv": ["/bin/sh", "-c", "echo here; while read line; do echo \"got $line\"; done"], "keep": true, "recovery": "manual", "literal": true, "labels": labels, "on": self.on });
        let address = self.core.call("terminal.run", run).unwrap()["address"].as_str().unwrap().to_owned();
        crate::mirror::local(&address, self.on).to_owned()
    }

    fn open(&mut self, to: Spot) -> (String, String) {
        let op = self.begin(to);
        let terminal = self.started(&op);
        let (_, made) = self.write(&Intent::Started { op, terminal: terminal.clone(), now_ms: model::now_ms() });
        (made.pane.unwrap(), terminal)
    }

    fn close(&self, what: What) -> Vec<String> {
        self.write(&Intent::Close { what, layout: None, by: self.by.clone(), now_ms: model::now_ms() }).0
    }

    fn runs(&self, terminal: &str) -> bool {
        self.core.call("terminal.get", json!({ "terminal": self.at(terminal) })).is_ok_and(|t| t["state"] == "live")
    }
}

fn workspace(name: &str) -> Spot {
    Spot::NewWorkspace { cwd: "/tmp".into(), name: Some(name.into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, at: None }
}

fn beside(pane: &str, split: Split, ratio: f32) -> Spot { Spot::Beside { pane: pane.into(), split, ratio, before: false } }

fn tab(workspace: &str, name: &str) -> Spot { Spot::NewTab { workspace: workspace.into(), name: Some(name.into()), automatic: false, asked_for: None, at: None } }

/// Spaces, tabs and what is beside what, with the terminals.
fn seen(look: &mut Look) -> Value {
    fn part(node: &Node) -> Value {
        match node.terminal() {
            Some(terminal) => json!(terminal),
            None => json!([node.axis().map(|a| if a == Axis::Row { "right" } else { "down" }), node.children().iter().map(part).collect::<Vec<_>>()]),
        }
    }
    look.edit(|this, _, _| json!(this.model.spaces.iter().map(|s| json!([s.name, s.tabs.iter().map(|t| json!([t.name, part(&t.root)])).collect::<Vec<_>>()])).collect::<Vec<_>>()))
}

/// Until the window has it on its screen. No clock moves meanwhile: nothing here waits for a timer.
fn shown_after(look: &mut Look, what: &str, so: impl Fn(&AppWindow) -> bool) -> Duration {
    let start = Instant::now();
    loop {
        look.cx.run_until_parked();
        if look.edit(|this, _, _| so(this)) { break; }
        assert!(start.elapsed() < Duration::from_secs(10), "never: {what}");
        std::thread::sleep(Duration::from_millis(1));
    }
    look.image();
    start.elapsed()
}

/// The owner's first wish: close one, open the other, and go on.
#[::std::prelude::v1::test]
fn what_another_client_left_goes_on_here_and_back_on_a_real_core() {
    if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
    // Apollo TUI worked here, and is closed.
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    let mut other = Other::new(None);
    let (first, a) = other.open(workspace("storefront"));
    let (_, b) = other.open(beside(&first, Split::Right, 0.3));
    let (third, c) = other.open(beside(&first, Split::Down, 0.5));
    other.write(&Intent::Rename { what: What::Pane(third.clone()), name: Some("logs".into()) });
    let (_, d) = other.open(tab("w1", "review"));
    let (_, e) = other.open(workspace("docs"));
    let (mut look, core) = start().unwrap();
    look.wait();
    let left = json!([["storefront", [["", ["right", [["down", [a, c]], b]]], ["review", ["right", [d]]]]], ["docs", [["", ["right", [e]]]]]]);
    assert_eq!(seen(&mut look), left);
    // Reading it changed nothing, and its programs are the ones it left.
    let before = other.layout();
    look.wait();
    assert_eq!((other.layout().1, &before.0.closing, &before.0.pending), (before.1, &Default::default(), &Default::default()));
    core.call("terminal.send", json!({ "terminal": c, "text": "typed" })).unwrap();
    look.wait();
    let text = look.edit(|this, _, cx| this.terms.values().find(|t| t.address == c).unwrap().view.read(cx).test_vt(|vt| vt.text_rows(0, 10).rows.iter().flat_map(|r| r.cells.iter().map(|c| c.text.clone())).collect::<String>()));
    assert!(text.contains("got typed"), "{text}");
    // On it goes here: a split, a tab, a name, and one that closes.
    let pane = |look: &mut Look, terminal: &str| look.edit(|this, _, _| this.model.pane_of(terminal)).unwrap();
    let at = pane(&mut look, &b);
    look.run("pane.split", json!({ "pane": at, "direction": "down", "argv": ["/bin/sh", "-c", "sleep 600"] }));
    look.wait();
    look.run("pane.rename", json!({ "pane": at, "name": "tests" }));
    let at = pane(&mut look, &d);
    look.run("pane.close", json!({ "pane": at }));
    look.run("tab.new", json!({ "name": "server", "argv": ["/bin/sh", "-c", "sleep 600"] }));
    look.wait();
    // This window is closed, and Apollo TUI opened again.
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    let here = seen(&mut look);
    drop(look);
    let (layout, _) = other.layout();
    assert!(layout.pending.is_empty() && layout.closing.is_empty(), "{layout:?}");
    assert!(!other.runs(&d));
    let names: Vec<_> = layout.workspaces.iter().map(|s| (s.name.as_deref().unwrap(), s.tabs.iter().map(|t| (t.name.as_deref().unwrap_or(""), t.layout.panes().iter().map(|p| t.panes[*p].terminal.clone().unwrap()).collect::<Vec<_>>())).collect::<Vec<_>>())).collect();
    assert_eq!(names[0].1[0].1[..3], [a, c, b], "{here}");
    assert_eq!((names[0].1[0].1.len(), names[0].1.len(), names[0].1[1].0, names[1].0), (4, 2, "server", "docs"), "{here}");
    assert!(layout.terminals().iter().all(|t| other.runs(t)), "all of them run on");
    let label = |pane: &str| layout.workspaces[0].tabs[0].panes[pane].label.clone();
    assert_eq!(label(&third).as_deref(), Some("logs"));
}

/// Apollo TUI is closed and this window opened: every terminal has the size of its pane here, and
/// nobody has to click it. While another client shows it, that one's size stays.
#[::std::prelude::v1::test]
fn what_another_client_left_has_the_size_of_this_window_on_a_real_core() {
    if std::env::var_os("APOLLO_ON_CORE").is_none() { return; }
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    let mut other = Other::new(None);
    let (first, a) = other.open(workspace("storefront"));
    let (_, b) = other.open(beside(&first, Split::Right, 0.5));
    let (_, c) = other.open(beside(&first, Split::Down, 0.5));
    let [first, second, _third] = [&a, &b, &c].map(|t| other.core.attach(t, 50, 17, json!({ "cell": [8, 16] }), false, true, "tui").unwrap());
    // It is closed, but for one that a second window of it shows.
    for closed in [first, second] { other.core.detach(closed.channel); }
    let (mut look, core) = start().unwrap();
    look.wait();
    let mut sizes = |terminal: &str| {
        let there = core.call("terminal.get", json!({ "terminal": terminal })).unwrap();
        let (shown, pane) = look.edit(|this, _, cx| this.terms.values().find(|t| t.address == terminal).unwrap().view.read(cx).test_sizes());
        assert_eq!(json!([shown.0, shown.1]), json!([there["cols"], there["rows"]]));
        (shown, pane)
    };
    for terminal in [&a, &b] {
        let (shown, pane) = sizes(terminal);
        assert!(shown == pane && shown != (50, 17), "{terminal}: {shown:?} in {pane:?}");
    }
    assert_eq!(sizes(&c).0, (50, 17));
}

/// The owner's number: half a second. From the change to the drawn frame, both ways.
#[::std::prelude::v1::test]
fn a_change_is_in_the_other_client_within_half_a_second_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let mut other = Other::new(None);
    let (pane, _) = other.open(workspace("storefront"));
    look.wait();
    let mut times = Vec::new();
    // There, seen here.
    for turn in 0..5 {
        let name = format!("turn {turn}");
        other.write(&Intent::Rename { what: What::Workspace("w1".into()), name: Some(name.clone()) });
        times.push(("a name from there", shown_after(&mut look, "the name", |this| this.model.spaces[0].name == name)));
        let (_, terminal) = other.open(beside(&pane, Split::Right, 0.5));
        times.push(("a split from there", shown_after(&mut look, "the pane", |this| this.model.pane_of(&terminal).is_some_and(|p| this.terms.contains_key(&p)))));
    }
    // Here, seen there: from the command to the event that core sends.
    let (_, events, _) = core.subscribe().unwrap();
    let told = |look: &mut Look, version: u64| {
        let start = Instant::now();
        while other.layout().1 <= version {
            look.cx.run_until_parked();
            assert!(start.elapsed() < Duration::from_secs(10), "never written");
            while events.try_recv().is_ok() {}
        }
        start.elapsed()
    };
    for turn in 0..5 {
        let version = other.layout().1;
        look.run("space.rename", json!({ "id": "w1", "name": format!("here {turn}") }));
        times.push(("a name from here", told(&mut look, version)));
        assert_eq!(other.layout().0.workspaces[0].name, Some(format!("here {turn}")));
        look.wait();
    }
    for (what, time) in &times { println!("{what}: {} ms", time.as_millis()); }
    let slow: Vec<_> = times.iter().filter(|(_, time)| *time > Duration::from_millis(500)).collect();
    // A machine of GitHub, which others use as well, may stop for a moment, once.
    let once = std::env::var_os("CI").is_some() && slow.len() == 1 && slow[0].1 < Duration::from_secs(2);
    if once { println!("over the 500 ms, once: {slow:?}"); }
    assert!(slow.is_empty() || once, "{slow:?}");
}

/// A client that dies after each step of a start and of a close: nothing is lost, nothing runs on
/// without a place, and what a person has is never ended.
#[::std::prelude::v1::test]
fn what_a_client_that_died_left_half_done_is_finished_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let mut alive = Other::new(None);
    let (pane, kept) = alive.open(workspace("storefront"));
    look.wait();
    let mut dead = Other::dead(None);
    // Its place is written, and the program never started.
    dead.begin(beside(&pane, Split::Right, 0.5));
    // The program runs, and nobody wrote that.
    let op = dead.begin(tab("w1", "tests"));
    let started = dead.started(&op);
    // Closed, but not ended.
    let (doomed, ends) = dead.open(beside(&pane, Split::Down, 0.5));
    assert_eq!(dead.close(What::Pane(doomed)), [ends.clone()]);
    assert!(dead.runs(&ends));
    // Written, and its labels were not.
    let (_, bare) = dead.open(tab("w1", "bare"));
    core.call("terminal.label", json!({ "terminal": bare, "labels": { "apollo.pane": "", "apollo.pane-name": "" } })).unwrap();
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        look.wait();
        let (layout, _) = alive.layout();
        // One whose program was never seen can still be coming: that one waits a minute.
        if !alive.runs(&ends) && layout.pending.len() <= 1 && layout.closing.is_empty() && layout.terminals().contains(&started.as_str()) { break; }
        assert!(Instant::now() < end, "{layout:#?}");
    }
    let shown = seen(&mut look);
    let mut tabs = shown[0][1].as_array().unwrap().clone();
    tabs.sort_by_key(Value::to_string);
    assert_eq!((shown.as_array().unwrap().len(), tabs), (1, vec![json!(["", ["right", [kept]]]), json!(["bare", ["right", [bare]]]), json!(["tests", ["right", [started]]])]));
    assert!(alive.runs(&kept) && alive.runs(&started) && alive.runs(&bare));
    // The other one is still there and starts something: nobody takes that from it.
    let op = alive.begin(tab("w1", "slow"));
    let slow = alive.started(&op);
    for _ in 0..6 { look.wait(); }
    let (layout, _) = alive.layout();
    assert!(layout.pending.contains_key(&op) && alive.runs(&slow) && !layout.terminals().contains(&slow.as_str()));
    alive.write(&Intent::Started { op, terminal: slow.clone(), now_ms: model::now_ms() });
    look.wait();
    assert!(look.edit(|this, _, _| this.model.pane_of(&slow).is_some()));
}

/// Another client died after it wrote a place, and before core heard that this program goes on. And a pane
/// that Apollo TUI imported waits for its first window.
#[::std::prelude::v1::test]
fn a_program_with_a_place_goes_on_and_an_imported_one_starts_once_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let mut other = Other::new(None);
    let (pane, starter) = other.open(workspace("storefront"));
    let run = |more: Value| {
        let mut run = json!({ "argv": ["/bin/sh", "-c", "sleep 600"], "literal": true });
        run.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        core.call("terminal.run", run).unwrap()["address"].as_str().unwrap().to_owned()
    };
    let adopt = |terminal: &str| { other.write(&Intent::Adopt { terminal: terminal.into(), content: Box::new(Pane::new(terminal.into())), to: beside(&pane, Split::Right, 0.5) }); };
    let get = |terminal: &str| core.call("terminal.get", json!({ "terminal": terminal })).unwrap();
    let helper = run(json!({ "parent": starter, "die_with_parent": true }));
    assert_eq!((&get(&helper)["keep"], &get(&helper)["die_with_parent"]), (&json!(false), &json!(true)));
    adopt(&helper);
    until(&mut look, "it goes on", |_| { let t = get(&helper); t["keep"] == true && t["die_with_parent"] != true && t["labels"]["apollo.untied"] == "1" });
    other.close(What::Pane(pane.clone())).iter().for_each(|t| drop(core.call("terminal.kill", json!({ "terminal": t })).unwrap()));
    look.wait();
    assert!(!other.runs(&starter) && get(&helper)["pid"].is_u64());

    // The app never asks this itself.
    let park = |terminal: &str| { let method = "terminal.park"; core.call(method, json!({ "terminals": [terminal] })).unwrap(); };
    let imported = run(json!({ "keep": true, "recovery": "manual", "labels": { "tui.import": "work/w1", "tui.import.run": "x" } }));
    park(&imported);
    for _ in 0..3 { look.wait(); }
    assert_eq!(get(&imported)["waiting"], true, "nothing shows it yet");
    other.write(&Intent::Adopt { terminal: imported.clone(), content: Box::new(Pane::new(imported.clone())), to: tab("w1", "imported") });
    until(&mut look, "its program", |_| get(&imported)["pid"].is_u64() && get(&imported)["labels"]["tui.import.run"].is_null());
    assert!(look.edit(|this, _, _| this.model.pane_of(&imported).is_some()));
    // A person puts it aside: it waits.
    park(&imported);
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end { look.wait(); }
    assert_eq!(get(&imported)["waiting"], true);
}

/// Apollo TUI imported agents of an older server, and the app is opened first: they go on with their
/// conversations and options, each once.
#[cfg(unix)]
#[::std::prelude::v1::test]
fn an_imported_agent_goes_on_with_its_conversation_on_a_real_core() {
    use apollo_agents::{Agent, Os, processes::Owner, resume::{self, CONVERSATION_LABEL, PID_LABEL, RESUME_LABEL}};
    let Some((mut look, core)) = start() else { return };
    let home = mods::home();
    let bin = crate::resume::stand_in(&home, "claude");
    let started = || std::fs::read_to_string(home.join("started")).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();
    let mut other = Other::new(None);
    let (pane, _) = other.open(workspace("storefront"));
    // As the import makes one: its agent never ran on this core.
    let import = |conversation: &str, argv: &[&str]| {
        let argv: Vec<_> = argv.iter().map(|word| (*word).to_owned()).collect();
        let (label, why) = resume::resume_label(Agent::Claude, &Owner { pid: 0, started_ms: 0, group: None }, resume::start_again(Agent::Claude, Os::HERE, &argv, "").as_deref());
        assert_eq!(why, None);
        let labels = json!({ "tui.import": "work/w1", "tui.import.run": "x", (CONVERSATION_LABEL): format!("claude/{conversation}"), (PID_LABEL): "0", (RESUME_LABEL): label });
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let run = json!({ "argv": ["/bin/sh", "-c", "sleep 600"], "literal": true, "keep": true, "recovery": "manual", "cwd": home, "env": { "PATH": path }, "labels": labels });
        let terminal = core.call("terminal.run", run).unwrap()["address"].as_str().unwrap().to_owned();
        let method = "terminal.park";
        core.call(method, json!({ "terminals": [terminal] })).unwrap();
        terminal
    };
    const ONE: &str = "11111111-2222-3333-4444-555555555555";
    const TWO: &str = "22222222-3333-4444-5555-666666666666";
    let plan = import(ONE, &["claude", "--permission-mode", "plan", "the first message"]);
    let (older, newer) = (import(TWO, &["claude"]), import(TWO, &["claude", "--verbose"]));
    for terminal in [&plan, &older, &newer] { other.write(&Intent::Adopt { terminal: terminal.clone(), content: Box::new(Pane::new(terminal.clone())), to: beside(&pane, Split::Right, 0.5) }); }
    let get = |terminal: &str| core.call("terminal.get", json!({ "terminal": terminal })).unwrap();
    until(&mut look, "their programs", |_| [&plan, &older, &newer].iter().all(|t| get(t)["pid"].is_u64() && get(t)["labels"]["tui.import.run"].is_null()) && started().len() >= 2);
    for _ in 0..3 { look.wait(); }
    let mut agents = started();
    agents.sort();
    let mut wanted = [format!("{plan} --permission-mode plan --resume {ONE}"), format!("{newer} --verbose --resume {TWO}")];
    wanted.sort();
    assert_eq!(agents, wanted, "and a shell in the one whose conversation another has");
}

/// Core and its holder die while only this window is open: programs of the other client start again,
/// in their places.
#[::std::prelude::v1::test]
fn programs_of_the_other_client_start_again_from_here_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let mut other = Other::new(None);
    let (first, a) = other.open(workspace("storefront"));
    let (_, b) = other.open(beside(&first, Split::Right, 0.3));
    look.wait();
    let before = seen(&mut look);
    crate::resume::crash(&core);
    until(&mut look, "both run again", |look| {
        look.wait();
        Core::connect().is_ok_and(|core| [&a, &b].into_iter().all(|t| core.call("terminal.get", json!({ "terminal": t })).is_ok_and(|t| t["pid"].is_u64())))
    });
    look.wait();
    assert_eq!(seen(&mut look), before);
}

/// The same on another machine, whose layout is in its own core.
#[::std::prelude::v1::test]
fn another_machine_shares_its_layout_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = on_core::Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.0, "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let mut other = Other::new(Some("box"));
    let (pane, a) = other.open(workspace("there"));
    let (_, b) = other.open(beside(&pane, Split::Down, 0.5));
    look.wait();
    let at = |t: &str| format!("box/{t}");
    assert_eq!(seen(&mut look), json!([["there", [["", ["right", [["down", [at(&a), at(&b)]]]]]]]]));
    other.write(&Intent::Rename { what: What::Workspace("w1".into()), name: Some("infra".into()) });
    println!("a name from there, on another machine: {} ms", shown_after(&mut look, "the name", |this| this.model.spaces[0].name == "infra").as_millis());
    let closed = look.edit(|this, _, _| this.model.pane_of(&at(&a))).unwrap();
    look.run("pane.close", json!({ "pane": closed }));
    look.wait();
    let (layout, _) = other.layout();
    assert_eq!((layout.terminals(), other.runs(&a), layout.closing.len()), ([b.as_str()].into(), false, 0));
    // The windows of other computers find there what this one shows, as terminals of that machine.
    let line = Core::connect_on("box").unwrap();
    let windows = || {
        let list = line.call("doc.list", json!({ "prefix": "apollo.window." })).unwrap();
        list["docs"].as_array().unwrap().iter().map(|d| line.call("doc.get", json!({ "name": d["name"] })).unwrap()["value"]["shows"].clone()).collect::<Vec<_>>()
    };
    until(&mut look, "what this window shows is told there", |_| windows() == [json!([b])]);
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    assert!(windows().is_empty());
}

/// An agent on another machine calls the person once: those that are clients of the core there decide it,
/// also about a window that doesn't show it now.
#[::std::prelude::v1::test]
fn one_window_rings_for_an_agent_on_another_machine_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = on_core::Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.0, "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let mut here = Other::new(None);
    here.open(workspace("here"));
    let mut other = Other::new(Some("box"));
    let (_, agent) = other.open(workspace("there"));
    let address = other.at(&agent);
    // The app never asks this itself.
    let method = "terminal.report";
    core.call(method, json!({ "terminal": address, "app": "codex", "state": "working" })).unwrap();
    until(&mut look, "the agent there", |look| look.edit(|this, _, _| this.model.status(&address).is_some()));
    look.run("space.select", json!({ "id": "w1" }));
    let there = Core::connect_on("box").unwrap();
    let windows = |core: &Core| {
        let list = core.call("doc.list", json!({ "prefix": "apollo.window." })).unwrap();
        list["docs"].as_array().unwrap().iter().map(|d| core.call("doc.get", json!({ "name": d["name"] })).unwrap()["value"].clone()).filter(|w| w["rings"] == true).collect::<Vec<_>>()
    };
    until(&mut look, "this window there, too", |_| windows(&there).iter().map(|w| &w["shows"]).eq([&json!([])]));
    let rings = |look: &mut Look, address: &str| {
        let rang = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let heard = rang.clone();
        look.edit(|this, window, cx| this.if_it_rings(address, window, cx, move |_, _, _| heard.store(true, std::sync::atomic::Ordering::SeqCst)));
        look.wait();
        rang.load(std::sync::atomic::Ordering::SeqCst)
    };
    // The same for all, one after the other: a window of Apollo TUI in front, on a core.
    let front = |core: &Core, open: bool| {
        let (name, now) = ("apollo.window.tui-1", model::now_ms());
        let version = core.call("doc.get", json!({ "name": name })).unwrap()["version"].as_u64().unwrap_or_default();
        let value = if open { json!({ "process": "p", "shows": [], "focused": true, "rings": true, "used_ms": now + 60_000, "expires_ms": now + 60_000 }) } else { Value::Null };
        core.call("doc.set", json!({ "name": name, "ephemeral": true, "version": version, "value": value })).unwrap();
    };
    assert!(rings(&mut look, &address) && rings(&mut look, "t1"));
    front(&core, true);
    assert_eq!((rings(&mut look, &address), rings(&mut look, "t1")), (true, false), "that one hears nothing of the agent there");
    // The same for an agent that another one started: it calls once, and only one of us rings.
    let child = core.call("terminal.run", json!({ "argv": ["/bin/sh", "-c", "sleep 600"], "parent": "t1", "literal": true })).unwrap()["address"].as_str().unwrap().to_owned();
    let calls = |look: &mut Look| look.edit(|this, _, _| this.alerted.iter().filter(|a| **a == child).count());
    for state in ["working", "blocked"] {
        core.call(method, json!({ "terminal": child, "app": "codex", "state": state })).unwrap();
        until(&mut look, "what it does", |look| look.edit(|this, _, _| this.model.status(&child) == Some(state)));
    }
    until(&mut look, "it calls", |look| calls(look) == 1);
    assert!(!rings(&mut look, &child), "the other window does");
    front(&core, false);
    front(&there, true);
    assert_eq!((rings(&mut look, &address), rings(&mut look, "t1"), rings(&mut look, &child), calls(&mut look)), (false, true, true, 1));
}
