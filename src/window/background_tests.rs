/// The agents as mods see them: each with its pane, whether it is in the background, and its space.
fn listed(cx: &mut gpui::VisualTestContext, view: &gpui::Entity<super::AppWindow>) -> Vec<(String, bool, String)> {
    cx.run_until_parked();
    view.update_in(cx, |this, _, cx| this.publish(cx));
    let text = |v: &serde_json::Value| v.as_str().unwrap().to_owned();
    crate::mods::published("agents").as_array().unwrap().iter().map(|a| (text(&a["address"]), a["background"] == true, text(&a["space_name"]))).collect()
}

fn agent(address: &str, more: serde_json::Value) -> serde_json::Value {
    let mut record = serde_json::json!({"address":address,"parent":null,"state":"live","title":address,"labels":{},"created_ms":1,"status":{"state":"working","app":"claude-code"},"foreground":{"argv":["claude"]}});
    record.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
    record
}

/// What the layout keeps without a pane, with the space it came from.
fn detached(this: &super::AppWindow) -> Vec<(&str, &str)> {
    this.documents[""].shared.layout().detached.iter().map(|d| (d.terminal.as_str(), d.workspace.as_deref().unwrap_or_default())).collect()
}

const TAB_ONLY: &str = r#"{"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}"#;

#[test]
fn a_tab_closes_and_its_agents_run_on() {
    in_own_process("close_and_keep");
}

#[gpui::test]
fn close_and_keep(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_and_keep") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let ended = |told: &[(String, serde_json::Value)]| told.iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert!(run(cx, "tab.close", json!({"id":"t","keep_agents":"yes"}))["error"].as_str().unwrap().contains("true or false"));
    requests.try_iter().count();
    // t1 has an agent of its own (t3), and a shell beside it (t2).
    assert_eq!(run(cx, "tab.close", json!({"id":"t","keep_agents":true})), json!({"ok":true,"runs_on":["t1","t3"]}));
    let told: Vec<_> = requests.try_iter().collect();
    assert_eq!(ended(&told), ["t2"], "the shell ends, and no agent");
    // One write has all of it: nothing that dies in between ends an agent, or leaves the shell.
    let first = &told.iter().find(|(method, _)| method == "doc.set").unwrap().1["value"];
    assert_eq!((&first["detached"][0]["terminal"], first["closing"].as_object().unwrap().keys().map(String::as_str).collect::<Vec<_>>()), (&json!("t1"), vec!["t2"]), "{first}");
    assert!(told.iter().any(|(method, p)| method == "terminal.label" && p["terminal"] == "t1" && p["labels"]["apollo.detached"] == "1"));
    view.update_in(cx, |this, _, _| {
        assert_eq!((detached(this), this.model.active_tab().unwrap().id.as_str()), (vec![("t1", "s")], "u"));
        assert!(this.model.tab("t").is_none());
    });
    let back = |a: &str| (a.to_owned(), true, "local".to_owned());
    assert_eq!(listed(cx, &view), [("t9".into(), false, "local".into()), back("t1"), back("t3")], "with the one that it started");
    // The last tab takes its space along. Only agents were in it: nothing ends, so nobody is asked.
    // It was written behind what the window still had to write, and a script hears then what runs on.
    let (told, hears) = std::sync::mpsc::channel();
    let said = view.update_in(cx, |this, window, cx| this.run_command("tab.close", json!({"keep_agents":true}), false, &mut Some(told), window, cx));
    cx.run_until_parked();
    assert_eq!((said, hears.try_recv().unwrap()), (json!({"ok":true}), json!({"ok":true,"runs_on":["t9"]})));
    assert_eq!(ended(&requests.try_iter().collect::<Vec<_>>()), [""; 0]);
    view.update_in(cx, |this, _, _| assert!(this.model.spaces.is_empty() && detached(this) == [("t1", "s"), ("t9", "s")]));
    // Its space is gone. No other one is there: it gets a new one.
    let shown = run(cx, "terminal.keep", json!({"terminal":"t9"}));
    assert!(shown["pane"].is_string(), "{shown}");
    view.update_in(cx, |this, window, cx| {
        assert_eq!((this.model.spaces.len(), this.model.address_of(&this.model.focused_pane().unwrap()).as_deref(), detached(this)), (1, Some("t9"), vec![("t1", "s")]));
        // With a shell in the last tab, that ends: a script says so, a person is asked.
        let pane = this.model.focused_pane().unwrap();
        this.share(None, apollo_layout::Intent::Adopt { terminal: "t2".into(), content: Box::new(apollo_layout::Pane::new("t2".into())), to: super::AppWindow::beside(&pane, crate::layout::Axis::Row, 0.5) }).unwrap();
        this.live.insert("t2".into(), agent("t2", json!({"status":null,"foreground":{"argv":["zsh"]}})));
        let args = json!({"keep_agents":true});
        assert!(this.run_as("tab.close", args.clone(), false, window, cx)["error"].as_str().unwrap().contains("confirmed"));
        this.run("tab.close", args, window, cx);
        let asked = this.overlays.iter().find_map(|o| o.instance.as_ref().filter(|i| i.name == "confirm")).unwrap().props.clone();
        assert!(asked["detail"].as_str().unwrap().ends_with("1 pane ends, its agents keep running"), "{asked}");
        assert_eq!(asked["command"]["name"], "tab.close");
        this.run("tab.close", asked["command"]["args"].clone(), window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| assert!(this.model.spaces.is_empty() && detached(this).len() == 2));
}

#[test]
fn one_agent_goes_to_the_background_comes_back_and_ends() {
    in_own_process("one_in_the_background");
}

#[gpui::test]
fn one_in_the_background(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("one_in_the_background") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, true, window, cx));
        cx.run_until_parked();
        answer
    };
    let over = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.shown_child());
    run(cx, "tab.rename", json!({"id":"t","name":"release"}));
    assert!(run(cx, "agent.background", json!({"terminal":"t2"}))["error"].as_str().unwrap().contains("no agent"), "a shell has no card there");
    assert!(run(cx, "agent.background", json!({"terminal":"t3"}))["error"].as_str().unwrap().contains("no pane"));
    // The one that is shown. What is beside it gets its place.
    assert_eq!(run(cx, "agent.background", json!({})), json!({"ok":true}));
    view.update_in(cx, |this, _, _| {
        assert_eq!((detached(this), this.model.focused_pane().as_deref()), (vec![("t1", "s")], Some("p2")));
        assert_eq!(this.documents[""].shared.layout().detached[0].tab_name.as_deref(), Some("release"));
    });
    assert_eq!(run(cx, "agent.background", json!({"terminal":"t1"})), json!({"ok":true}), "it is there already");
    assert!(!requests.try_iter().any(|(method, _)| method == "terminal.kill"));
    // It is an agent like the others: the keys go to it, and it opens over the tab.
    for at in [Some("t1"), Some("t3"), None, Some("t1")] {
        run(cx, "agent.next", json!({}));
        assert_eq!(over(cx).as_deref(), at);
    }
    // A click on its card, and closing that view leaves it running.
    run(cx, "terminal.peek", json!({"terminal":"t1"}));
    assert_eq!(over(cx).as_deref(), Some("t1"));
    run(cx, "pane.close", json!({}));
    assert_eq!((over(cx), view.update_in(cx, |this, _, _| detached(this).len())), (None, 1));

    // Back where it was, also when another space is shown. Its old tab is still there with that name.
    view.update_in(cx, |this, _, _| {
        let to = apollo_layout::Spot::NewWorkspace { cwd: "/src/api".into(), name: Some("api".into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None };
        let made = this.share(None, apollo_layout::Intent::Adopt { terminal: "t5".into(), content: Box::new(apollo_layout::Pane::new("t5".into())), to }).unwrap();
        this.go_to_made(&made, None, true);
        assert_eq!(this.model.active_space().unwrap().name, "api");
    });
    run(cx, "terminal.keep", json!({"terminal":"t1"}));
    let name = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| {
        let tab = this.model.tab_of(&this.model.pane_of("t1").unwrap()).unwrap();
        assert_eq!((this.model.active.as_deref(), this.model.active_tab().unwrap().id.as_str(), detached(this).len()), (Some("s"), tab.id.as_str(), 0));
        tab.name.clone()
    });
    assert_eq!(name(cx), "");
    assert!(listed(cx, &view).iter().all(|(_, background, _)| !background));
    // A tab of its own comes back with its name.
    view.update_in(cx, |this, window, cx| { this.run("tab.rename", json!({"name":"Fix the cart"}), window, cx); this.run("agent.background", json!({}), window, cx); });
    run(cx, "terminal.keep", json!({"terminal":"t1"}));
    assert_eq!(name(cx), "Fix the cart");

    // Ended: as a pane that is closed, so that whoever comes next finishes that.
    run(cx, "agent.background", json!({}));
    requests.try_iter().count();
    run(cx, "terminal.kill", json!({"terminal":"t1"}));
    let told: Vec<_> = requests.try_iter().collect();
    let written = told.iter().position(|(method, p)| method == "doc.set" && p["value"]["closing"]["t1"].is_object()).expect("written first");
    let killed = told.iter().position(|(method, p)| method == "terminal.kill" && p["terminal"] == "t1").unwrap();
    assert!(written < killed);
    assert_eq!(listed(cx, &view).iter().filter(|(a, ..)| a == "t1").count(), 0);
    view.update_in(cx, |this, _, _| assert!(detached(this).is_empty()));
}

#[test]
fn an_agent_nobody_started_here_is_in_the_background_whoever_put_it_there() {
    in_own_process("whose_background");
}

#[gpui::test]
fn whose_background(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("whose_background") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    view.update_in(cx, |this, window, cx| {
        this.documents.entry("devbox".into()).or_default().available = true;
        this.seed_layouts();
        // Apollo TUI took the pane of t9 away, and named it before.
        let slot = this.documents.get_mut("").unwrap();
        let layout = slot.shared.layout().clone();
        let named = layout.apply(&apollo_layout::Intent::Rename { what: apollo_layout::What::Pane("p9".into()), name: Some("server".into()) }).unwrap().layout;
        let version = slot.shared.version;
        slot.shared.read(named.apply(&apollo_layout::Intent::Detach { pane: "p9".into(), now_ms: 1 }).unwrap().layout, version + 1);
        slot.shared.show(&mut this.model, None, &Default::default());
        let mut live: Vec<_> = this.live.values().map(|r| { let mut r = r.clone(); r["status"] = r["report"].clone(); r }).collect();
        live.extend([
            agent("t10", json!({"cwd":"/src/docs"})), // A script started it.
            agent("devbox/t2", json!({"cwd":"/src/infra"})),
            agent("t11", json!({"parent":"t10"})),
            // Not there: one that a person's shell started, one whose pane is coming, one of a window of
            // Apollo TUI, one that ends with its starter, and what is no agent.
            agent("t20", json!({"parent":"t2"})), agent("t21", json!({"labels":{"apollo.pane":"w1:p9","apollo.op":"x"}})), agent("t22", json!({"labels":{"tui.popup":"1"}})),
            agent("t23", json!({"parent":"t99","die_with_parent":true})), agent("t24", json!({"status":null,"foreground":{"argv":["zsh"]}})),
            // Over the tabs of another window.
            agent("t25", json!({"labels":{"apollo.popup":"1"}})),
        ]);
        this.terminals_listed(json!({"terminals":live}), window, cx);
    });
    let background: Vec<_> = listed(cx, &view).into_iter().filter(|(_, background, _)| *background).map(|(a, _, space)| (a, space)).collect();
    let row = |a: &str, space: &str| (a.to_owned(), space.to_owned());
    assert_eq!(background, [row("devbox/t2", "infra"), row("t10", "docs"), row("t11", "docs"), row("t9", "local")], "without a space, by the folder");
    view.update_in(cx, |this, window, cx| {
        let agents = crate::mods::published("agents");
        let of = |a: &str| agents.as_array().unwrap().iter().find(|r| r["address"] == a).unwrap().clone();
        assert_eq!((&of("t9")["pane_name"], &of("t9")["space"], &of("t10")["space"], &of("t9")["pane"]), (&json!("server"), &json!("s"), &json!(""), &json!("")));
        assert_eq!((&of("t10")["starter"], &of("t11")["starter"], &of("t11")["depth"]), (&json!(null), &json!("t10"), &json!(1)));
        assert_eq!(this.world()["background"].as_array().unwrap().iter().map(|t| t["terminal"].as_str().unwrap()).collect::<Vec<_>>(), ["devbox/t2", "t10", "t9"]);
        crate::commands::schema::hold("ls", &this.world());
        assert_eq!(this.world()["background"][1]["started"][0]["terminal"], "t11");
        // Its agent ended, and left a shell there: that is still in its place, or nobody would find it.
        let shell = this.live.get_mut("t9").unwrap();
        (shell["status"], shell["report"], shell["foreground"]) = (json!(null), json!(null), json!({"argv":["zsh"]}));
        this.tend_terminals(true, window, cx);
        assert_eq!(crate::mods::published("agents").as_array().unwrap().iter().find(|r| r["address"] == "t9").unwrap()["status"], "idle");
        // A command of the person's own over the tab ends with that view.
        this.popup = super::shell_run::Popup::Shows("t10".into());
        assert!(!this.is_unplaced("t10"));
        this.popup = Default::default();
        // A block of the layout that shows one is its place.
        let chrome = std::mem::replace(&mut this.chrome, serde_json::from_value(json!({"id":"test","type":"row","children":[{"id":"one","type":"block","content":{"terminal":"t10"}}]})).unwrap());
        assert!(!this.is_unplaced("t10") && this.is_unplaced("t9"));
        this.chrome = chrome;
        // One of another machine stays there.
        let got = this.run_as("terminal.keep", json!({"terminal":"devbox/t2"}), true, window, cx);
        assert!(got.get("error").is_none(), "{got}");
        assert_eq!(this.model.active_space().unwrap().machine.as_deref(), Some("devbox"));
        // It has no space of its own: into the one that is shown.
        this.model.select_tab("t");
        this.run("terminal.keep", json!({"terminal":"t10"}), window, cx);
        assert_eq!(this.model.active_space().unwrap().id, "s");
        assert!(this.model.pane_of("t10").is_some());
    });
}

#[test]
fn one_in_the_background_that_needs_the_person_rings() {
    in_own_process("background_rings");
}

#[gpui::test]
fn background_rings(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("background_rings") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    view.update_in(cx, |this, window, cx| { this.run("agent.background", json!({"terminal":"t1"}), window, cx); });
    cx.run_until_parked();
    let told = |cx: &mut gpui::VisualTestContext, address: &str, state: &str| {
        view.update_in(cx, |this, window, cx| {
            let mut live: Vec<_> = this.live.values().map(|r| { let mut r = r.clone(); r["status"] = r["report"].clone(); r }).collect();
            live.iter_mut().find(|r| r["address"] == address).unwrap()["status"]["state"] = state.into();
            this.terminals_listed(json!({"terminals":live}), window, cx);
        });
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_secs(1)); // An alert waits that long.
        cx.run_until_parked();
        view.update_in(cx, |this, window, cx| {
            let notes: Vec<_> = this.overlays.iter().filter_map(|o| o.instance.as_ref()).filter(|i| i.name == "toast").map(|i| i.props.clone()).collect();
            for id in this.overlays.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { this.close_overlay(&id, window, cx); }
            notes.into_iter().map(|n| (n["title"].as_str().unwrap().to_owned(), n["body"].clone(), n["action"]["args"]["terminal"].clone())).collect::<Vec<_>>()
        })
    };
    assert_eq!(told(cx, "t1", "blocked"), [("Claude Code needs you".into(), json!("local"), json!("t1"))]);
    assert_eq!(told(cx, "t3", "blocked"), [("Claude Code needs you".into(), json!("local"), json!("t3"))]);
    assert_eq!(told(cx, "t3", "idle"), [], "that one tells the agent that started it");
    assert_eq!(told(cx, "t1", "working"), []);
    assert_eq!(told(cx, "t1", "idle"), [("Claude Code finished".into(), json!("local"), json!("t1"))]);
    let status = |cx: &mut gpui::VisualTestContext| { listed(cx, &view); crate::mods::published("agents").as_array().unwrap().iter().find(|a| a["address"] == "t1").unwrap()["status"].clone() };
    assert_eq!(status(cx), "done", "until the person looks");
}

/// The windows decide over the line to a machine who rings for an agent there: without it nobody does.
#[test]
fn an_alert_waits_for_the_line_to_its_machine() {
    in_own_process("alert_without_a_line");
}

#[gpui::test]
fn alert_without_a_line(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::{cell::Cell, rc::Rc, time::Duration};
    if !running_alone("alert_without_a_line") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    let there = |others: serde_json::Value| crate::apc::stand_in(json!({}), move |method, _, _| Ok(match method {
        "doc.list" => json!({ "docs": others.as_object().unwrap().keys().map(|name| json!({ "name": name })).collect::<Vec<_>>() }),
        _ => json!({ "value": others["apollo.window.b"] }),
    }));
    let focused = json!({ "apollo.window.b": { "focused": true, "used_ms": 9, "expires_ms": u64::MAX } });
    for (what, others, comes, state, rang) in [
        ("nobody else is there", json!({}), true, "blocked", 1), ("another one is in use", focused, true, "blocked", 0),
        ("it was answered meanwhile", json!({}), true, "working", 0), ("it never comes", json!({}), false, "blocked", 1),
    ] {
        let rings = Rc::new(Cell::new(0));
        view.update_in(cx, |this, window, cx| {
            this.core = crate::apc::stand_in(json!({ "core": { "id": "c" } }), |_, _, _| Ok(json!({})));
            this.presence = Default::default();
            this.presence.set_up("a", "box", None, cx.background_executor().now());
            this.model.agents.insert("box/t1".into(), crate::model::Agent { word: Some("blocked".into()), running: true, ..Default::default() });
            let heard = rings.clone();
            this.if_it_rings("box/t1", window, cx, move |_, _, _| heard.set(heard.get() + 1));
        });
        let wait = |cx: &mut gpui::VisualTestContext, secs: u64| for _ in 0..secs * 4 { cx.run_until_parked(); cx.executor().advance_clock(Duration::from_millis(250)); cx.run_until_parked(); };
        wait(cx, 5);
        assert_eq!(rings.get(), 0, "{what}: not without a line");
        view.update_in(cx, |this, _, cx| {
            if comes { this.presence.set_up("a", "box", Some(there(others)), cx.background_executor().now()); }
            this.model.agents.get_mut("box/t1").unwrap().word = Some(state.into());
        });
        wait(cx, 1);
        assert_eq!(rings.get(), 0, "{what}: another one may still come back");
        wait(cx, 26);
        assert_eq!(rings.get(), rang, "{what}");
    }
}

#[test]
fn a_helper_with_a_place_does_not_end_with_its_starter() {
    in_own_process("helpers_with_a_place");
}

/// Its labels don't say so yet: core answers late, or this window hears late of it.
#[gpui::test]
fn helpers_with_a_place(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("helpers_with_a_place") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    // t3 gets a tab, and goes to the background from there.
    for name in ["terminal.keep", "agent.background"] {
        view.update_in(cx, |this, window, cx| { this.run(name, json!({"terminal":"t3"}), window, cx); });
        cx.run_until_parked();
    }
    view.update_in(cx, |this, window, cx| {
        assert_eq!((detached(this)[0].0, &this.live["t3"]["labels"]), ("t3", &json!({})));
        // t4 is about to get a pane, and t5 has none.
        let begin = apollo_layout::Intent::Begin { op: "o".into(), content: Box::default(), to: this.new_tab_spot("s", "", false, false), by: this.writer(), now_ms: 1 };
        this.share(None, begin).unwrap();
        this.live.insert("t4".into(), agent("t4", json!({"parent":"t1","labels":{"apollo.op":"o"}})));
        this.live.insert("t5".into(), agent("t5", json!({"parent":"t1"})));
        this.run("terminal.kill", json!({"terminal":"t1"}), window, cx);
    });
    cx.run_until_parked();
    let mut ended: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect();
    ended.sort();
    assert_eq!(ended, ["t1", "t5"]);
}

#[test]
fn a_tab_closes_without_an_agent_or_with_a_stopped_one() {
    in_own_process("close_and_keep_more");
}

#[gpui::test]
fn close_and_keep_more(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_and_keep_more") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", serde_json::from_str(TAB_ONLY).unwrap());
    let shell = json!({"status":null,"foreground":{"argv":["zsh"]}});
    // Ctrl+Z: the shell is in front, and the agent is still there.
    for (stopped, ends, kept) in [(true, vec!["t2"], vec![("t1", "s")]), (false, vec!["t9"], vec![("t1", "s")])] {
        view.update_in(cx, |this, window, cx| {
            let mut live = vec![agent("t1", shell.clone()), agent("t2", shell.clone()), agent("t9", shell.clone())];
            live[0]["suspended"] = true.into();
            this.terminals_listed(json!({"terminals":live}), window, cx);
            // The second one has only a shell.
            let args = json!({"id": if stopped { "t" } else { "u" }, "keep_agents": true, "confirmed": true});
            let answer = this.run_as("tab.close", args, false, window, cx);
            assert_eq!((&answer["ok"], answer["runs_on"].is_array()), (&json!(true), stopped), "{answer}");
        });
        cx.run_until_parked();
        let ended: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect();
        assert_eq!(ended, ends);
        view.update_in(cx, |this, _, _| assert_eq!((detached(this), this.model.tabs().count()), (kept, usize::from(stopped))));
    }
    view.update_in(cx, |this, _, _| assert!(this.documents[""].shared.layout().workspaces.is_empty(), "the tab is gone for everybody"));
}
