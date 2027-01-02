// Spaces with parts on several machines. Included in the tests of window.rs, as command_tests.rs is.

/// What `with_spaces` has, and a second machine with a space: core lists "zeta" before "box".
fn with_machines<'a>(cx: &'a mut gpui::TestAppContext) -> (gpui::Entity<super::AppWindow>, &'a mut gpui::VisualTestContext, std::sync::mpsc::Receiver<(String, serde_json::Value)>) {
    use serde_json::json;
    let (view, cx, requests) = with_spaces(cx);
    view.update_in(cx, |this, window, cx| {
        this.documents.entry("zeta".into()).or_default().available = true;
        this.model.add_space("zeta/w1", "far", "/srv", crate::model::Tab::new("zeta/w1:t1", "", "zeta/w1:p1", "zeta/t1"));
        this.model.space_mut("zeta/w1").unwrap().machine = Some("zeta".into());
        this.model.machines = vec!["zeta".into(), "box".into()];
        this.machine_names = [("id-box".into(), "box".into()), ("id-zeta".into(), "zeta".into())].into();
        this.run("space.rename", json!({"id":"zeta/w1","name":"far"}), window, cx);
        this.run("pane.focus", json!({"pane":"w1:p1"}), window, cx);
    });
    cx.run_until_parked();
    // From here on the layouts count, and not what the model has: a pane that is not drawn here is in them, too.
    view.update_in(cx, |this, _, _| for slot in this.documents.values_mut() { (slot.seeded, slot.known, slot.connected) = (false, true, true); });
    requests.try_iter().for_each(drop);
    (view, cx, requests)
}

/// Each space as a person sees it: its name, and its tabs in the order of the bar.
fn whole(this: &super::AppWindow) -> Vec<String> {
    this.model.whole_spaces().into_iter().map(|s| format!("{}: {}", s.name, this.model.tabs_of(&s.id).iter().map(|t| t.id.as_str()).collect::<Vec<_>>().join(" "))).collect()
}

fn group_in(this: &super::AppWindow, machine: &str, space: &str) -> Option<apollo_layout::Group> {
    this.documents[machine].shared.layout().workspaces.iter().find(|s| s.id == space).unwrap().group()
}

#[test]
fn spaces_of_several_machines_are_one_with_all_its_tabs() {
    in_own_process("join_spaces");
}

#[gpui::test]
fn join_spaces(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("join_spaces") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| (whole(this), this.model.active_tab().unwrap().id.clone()));

    assert_eq!(run(cx, "space.join", json!({"id":"w1","with":"box/w1"})), json!({"ok":true}));
    assert_eq!(seen(cx).0, ["storefront: w1:t1 w1:t2 box/w1:t1", "docs: w2:t1", "far: zeta/w1:t1"]);
    run(cx, "space.join", json!({"id":"w1","with":"zeta/w1"}));
    // By core's list of the machines, not by their names, and the front did not move.
    assert_eq!(seen(cx), (vec!["storefront: w1:t1 w1:t2 zeta/w1:t1 box/w1:t1".into(), "docs: w2:t1".into()], "w1:t1".into()));
    view.update_in(cx, |this, _, _| {
        let marks: Vec<_> = [("", "w1"), ("zeta", "w1"), ("box", "w1")].map(|(machine, space)| group_in(this, machine, space).unwrap()).into();
        assert!(marks.iter().all(|mark| mark.id == marks[0].id && mark.name.as_deref() == Some("storefront")), "{marks:?}");
    });
    // Each in the layout of its own machine, and no program was touched.
    let calls: Vec<_> = requests.try_iter().collect();
    assert!(calls.iter().all(|(method, _)| !["terminal.run", "terminal.kill"].contains(&method.as_str())), "{calls:?}");
    for on in [None, Some("box"), Some("zeta")] { assert!(calls.iter().any(|(method, params)| method == "doc.set" && params["on"].as_str().map(|id| id.trim_start_matches("id-")) == on), "{on:?}: {calls:?}"); }

    // A machine has one part of it.
    let no = run(cx, "space.join", json!({"id":"w2","with":"w1"}));
    assert!(no["error"].as_str().is_some_and(|why| why.contains("same machine")), "{no}");
    let no = run(cx, "space.join", json!({"id":"w1","with":"nothing"}));
    assert!(no["error"].as_str().is_some_and(|why| why.contains("no space")), "{no}");

    // Numbers and the next one go over all parts.
    run(cx, "tab.select", json!({"index":3}));
    assert_eq!(seen(cx).1, "zeta/w1:t1");
    for (command, tab) in [("tab.next", "box/w1:t1"), ("tab.next", "w1:t1"), ("tab.prev", "box/w1:t1")] { run(cx, command, json!({})); assert_eq!(seen(cx).1, tab, "{command}"); }
    // It counts once, and one comes back to the part that was in front.
    for (command, args, tab) in [("space.next", json!({}), "w2:t1"), ("space.next", json!({}), "box/w1:t1"), ("space.prev", json!({}), "w2:t1"), ("space.select", json!({"index":1}), "box/w1:t1"), ("space.select", json!({"id":"zeta/w1"}), "zeta/w1:t1")] {
        run(cx, command, args);
        assert_eq!(seen(cx).1, tab, "{command}");
    }

    run(cx, "space.color", json!({"id":"w1","color":"red"}));
    let colors = crate::mods::shared("space.colors").unwrap();
    assert!(colors["w1"].is_string() && colors["w1"] == colors["box/w1"] && colors["w1"] == colors["zeta/w1"], "{colors}");

    // Out of it again, with the name that it had.
    assert_eq!(run(cx, "space.leave", json!({"id":"zeta/w1"})), json!({"ok":true}));
    assert_eq!(seen(cx).0, ["storefront: w1:t1 w1:t2 box/w1:t1", "docs: w2:t1", "storefront: zeta/w1:t1"]);
    assert!(run(cx, "space.leave", json!({"id":"w2"}))["error"].as_str().is_some_and(|why| why.contains("no parts")));
}

#[test]
fn every_part_of_a_space_gets_its_name_also_one_that_was_away() {
    in_own_process("name_all_parts");
}

#[gpui::test]
fn name_all_parts(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("name_all_parts") { return; }
    let (view, cx, _requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        view.update_in(cx, |this, window, cx| this.run(name, args, window, cx));
        cx.run_until_parked();
    };
    let names = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| ["", "box"].map(|machine| this.documents[machine].shared.layout().workspaces.iter().find(|s| s.id == "w1").unwrap().name.clone().unwrap()));
    run(cx, "space.join", json!({"id":"w1","with":"box/w1"}));
    run(cx, "space.rename", json!({"id":"box/w1","name":"Shop"}));
    assert_eq!(names(cx), ["Shop", "Shop"], "from any of its parts");

    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    run(cx, "space.rename", json!({"id":"w1","name":"Store"}));
    assert_eq!(names(cx), ["Store", "Shop"]);
    view.update_in(cx, |this, _, _| assert!(this.model.spaces.iter().filter(|s| s.group.is_some()).all(|s| s.name == "Store"), "it shows the new one already"));
    view.update_in(cx, |this, _, _| { { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (true, true); } this.agree_on_names(); });
    cx.run_until_parked();
    assert_eq!(names(cx), ["Store", "Store"]);

    // An older client knows nothing of parts: it names one. That counts, for all of them, and once.
    view.update_in(cx, |this, _, _| {
        this.shared_too(Some("box"), apollo_layout::Intent::Rename { what: apollo_layout::What::Workspace("w1".into()), name: Some("Market".into()) });
        for _ in 0..3 { this.agree_on_names(); }
    });
    cx.run_until_parked();
    assert_eq!(names(cx), ["Market", "Market"]);
    let was = view.update_in(cx, |this, _, _| (group_in(this, "", "w1"), group_in(this, "box", "w1")));
    view.update_in(cx, |this, _, _| for _ in 0..3 { this.agree_on_names(); });
    assert_eq!(view.update_in(cx, |this, _, _| (group_in(this, "", "w1"), group_in(this, "box", "w1"))), was, "it rests then");
}

#[test]
fn a_tab_of_a_space_starts_on_another_machine_and_the_last_one_there_takes_only_that_part() {
    in_own_process("start_on_a_part");
}

#[gpui::test]
fn start_on_a_part(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("start_on_a_part") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let started = |requests: &std::sync::mpsc::Receiver<(String, serde_json::Value)>| requests.try_iter().filter(|(method, _)| method == "terminal.run").map(|(_, params)| params).collect::<Vec<_>>();

    // It has no part there yet: one is made with its mark, in the folder that was said.
    let place = |cx: &mut gpui::VisualTestContext, terminal: &str| view.update_in(cx, |this, _, _| {
        let pane = this.model.pane_of(terminal).unwrap_or_else(|| panic!("{terminal}: {:?}", whole(this)));
        (this.model.space_of(&pane).unwrap().id.clone(), this.model.tab_of(&pane).unwrap().id.clone())
    });
    run(cx, "tab.new", json!({"space":"w2","machine":"box","folder":"/srv/docs","name":"Build"}));
    let (part, first) = place(cx, "box/t20");
    let params = started(&requests);
    assert_eq!((params.len(), params[0]["cwd"].as_str()), (1, Some("/srv/docs")), "{params:?}");
    assert!(part.starts_with("box/"), "{part}");
    view.update_in(cx, |this, _, _| {
        let (here, there) = (group_in(this, "", "w2").unwrap(), group_in(this, "box", crate::mirror::local(&part, Some("box"))).unwrap());
        assert_eq!((&here.id, here.name.as_deref()), (&there.id, Some("docs")));
        // So that an older client, which finishes this start, loses nothing.
        assert_eq!(params[0]["labels"]["apollo.group"], json!(here.id), "{params:?}");
        assert!(whole(this).iter().any(|space| space.starts_with("docs: w2:t1 box/")), "{:?}", whole(this));
    });
    // A person is asked for the folder there, and only then it starts.
    let asked = view.update_in(cx, |this, window, cx| this.run_as("tab.new", json!({"space":"w2","machine":"zeta"}), true, window, cx));
    assert_eq!(asked, json!({"asked":"folder"}));
    view.update_in(cx, |this, window, cx| {
        let props = this.overlays.iter().find(|o| o.id == "first-time").unwrap().instance.as_ref().unwrap().props.clone();
        assert_eq!((props["title"].as_str(), props["label"].as_str(), props["arg"].as_str()), (Some("First time on zeta"), Some("Folder there for docs"), Some("folder")));
        this.close_overlay("first-time", window, cx);
        assert!(this.part_on("w2", "zeta").is_none());
    });
    assert!(started(&requests).is_empty());
    // The next one goes into that part.
    run(cx, "tab.new", json!({"space":"w2","machine":"box"}));
    let (again, second) = place(cx, "box/t21");
    assert_eq!(again, part);
    assert_eq!(view.update_in(cx, |this, _, _| this.model.parts("w2").len()), 2);
    // And back here, also from there.
    run(cx, "tab.new", json!({"space":part,"machine":""}));
    assert_eq!(place(cx, "t22").0, "w2");
    let no = run(cx, "tab.new", json!({"space":"w2","machine":"mars"}));
    assert!(no["error"].is_string(), "{no}");

    // Its last tab goes without a question, and only that part with it.
    for tab in [first, second] { let answer = run(cx, "tab.close", json!({"id":tab})); assert!(answer["error"].is_null(), "{answer}"); }
    view.update_in(cx, |this, _, _| {
        assert_eq!(this.model.parts("w2").iter().map(|s| (s.id.as_str(), s.tabs.len())).collect::<Vec<_>>(), [("w2", 2)]);
        assert!(this.model.space("w1").is_some() && this.model.space("box/w1").is_some());
    });
}

#[test]
fn a_space_closes_part_by_part_or_whole_and_only_what_was_named_ends() {
    in_own_process("close_parts");
}

#[gpui::test]
fn close_parts(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("close_parts") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: Value, person: bool| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, person, window, cx));
        cx.run_until_parked();
        answer
    };
    let asked = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| {
        let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
        found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
    });
    let ended = |requests: &std::sync::mpsc::Receiver<(String, Value)>| {
        let mut all: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().replace("id-", "")).collect();
        all.sort();
        all
    };
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| whole(this));
    let groups = |props: &Value| props["groups"].as_array().unwrap().iter().map(|g| (g["title"].as_str().unwrap().to_owned(), g["programs"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect::<Vec<_>>())).collect::<Vec<_>>();
    for with in ["box/w1", "zeta/w1"] { run(cx, "space.join", json!({"id":"w1","with":with}), false); }

    // With an id, that part: as scripts, worktree.remove and the last tab mean it.
    assert!(run(cx, "space.close", json!({"id":"zeta/w1"}), false)["error"].is_string(), "a script has to say that it means it");
    run(cx, "space.close", json!({"id":"zeta/w1","confirmed":true}), false);
    assert_eq!((seen(cx)[0].as_str(), ended(&requests)), ("storefront: w1:t1 w1:t2 box/w1:t1", vec!["zeta/t1".to_owned()]));

    // A person who closes it with a key means all of it, and is told what ends.
    run(cx, "space.close", json!({}), true);
    let props = asked(cx).unwrap();
    assert_eq!((props["title"].as_str(), props["detail"].as_str(), groups(&props)), (Some("Close storefront?"), Some("storefront \u{2014} 3 tabs, 4 terminals"), vec![("These end now".to_owned(), ["t1", "t2", "t3", "box/t1"].map(str::to_owned).to_vec())]));
    assert!(ended(&requests).is_empty(), "nothing ends before the answer");

    // Something else is there by the time of the answer: nothing ends, and it asks again.
    run(cx, "tab.new", json!({"space":"box/w1","machine":"box","focus":false}), false);
    requests.try_iter().for_each(drop);
    let command = props["command"].clone();
    run(cx, command["name"].as_str().unwrap(), command["args"].clone(), true);
    let again = asked(cx).unwrap();
    assert!(again["changed"] == true && groups(&again)[0].1.contains(&"box/t20".to_owned()), "{again}");
    assert!(ended(&requests).is_empty());

    // Its machine goes away: what runs there runs on, and the question says so.
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    run(cx, "space.close", json!({}), true);
    let props = asked(cx).unwrap();
    assert_eq!(groups(&props), [("These end now".to_owned(), ["t1", "t2", "t3"].map(str::to_owned).to_vec()), ("These run on".to_owned(), ["box/t1", "box/t20"].map(str::to_owned).to_vec())]);
    let command = props["command"].clone();
    run(cx, command["name"].as_str().unwrap(), command["args"].clone(), true);
    assert_eq!(asked(cx), None);
    assert_eq!(ended(&requests), ["t1", "t2", "t3"]);
    assert_eq!(seen(cx).iter().filter(|s| s.starts_with("storefront")).count(), 1, "the part there stays: {:?}", seen(cx));
    // It is back: nothing was kept to end there later.
    view.update_in(cx, |this, window, cx| { { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (true, true); } this.flush_documents(false, window, cx); });
    cx.run_until_parked();
    assert!(ended(&requests).is_empty());
    // Only something that starts ends now: it is not among what runs on.
    view.update_in(cx, |this, _, _| {
        let ends = this.what_ends(vec![], vec!["box/t1".into()], vec!["op".into()]);
        assert_eq!(super::closing::groups_of(&ends).iter().map(|g| g["title"].as_str().unwrap().to_owned()).collect::<Vec<_>>(), ["These end now", "These run on"]);
    });
    // Alone and away, it can't be closed, and says why.
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    assert!(run(cx, "space.close", json!({"id":"box/w1","confirmed":true}), false)["error"].is_string());
}

#[test]
fn a_close_that_others_changed_meanwhile_asks_again_and_one_on_a_lost_line_is_dropped() {
    in_own_process("close_meets_others");
}

#[gpui::test]
fn close_meets_others(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("close_meets_others") { return; }
    let (view, cx, requests) = with_machines(cx);
    let asked = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| {
        let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
        found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
    });
    let close = |cx: &mut gpui::VisualTestContext, answer: &'static str| {
        view.update_in(cx, |this, window, cx| this.run_as("space.close", json!({"id":"w2"}), true, window, cx));
        cx.run_until_parked();
        let command = asked(cx).unwrap()["command"].clone();
        requests.try_iter().for_each(drop);
        ANSWERS.lock().unwrap().push(answer);
        view.update_in(cx, |this, window, cx| this.run_as(command["name"].as_str().unwrap(), command["args"].clone(), true, window, cx));
        cx.run_until_parked();
        requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].clone()).collect::<Vec<Value>>()
    };
    // Between the yes and the write another window starts something in it.
    let key = (String::new(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let to = apollo_layout::Spot::NewTab { workspace: "w2".into(), name: None, automatic: false, asked_for: None, at: None };
    let theirs = apollo_layout::Layout::read(value).unwrap().apply(&apollo_layout::Intent::Adopt { terminal: "theirs".into(), content: Box::new(apollo_layout::Pane::new("theirs".into())), to }).unwrap().layout;
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    assert!(close(cx, "conflict").is_empty(), "nothing ends");
    let again = asked(cx).expect("it asks again");
    assert!(again["changed"] == true && again["command"]["args"]["named"].as_array().unwrap().contains(&json!("theirs")), "{again}");

    // The line is lost before the core has it: it is back, and nothing ends, now or later.
    assert!(close(cx, "unavailable").is_empty());
    for _ in 0..3 {
        view.update_in(cx, |this, window, cx| { for slot in this.documents.values_mut() { (slot.dirty, slot.connected) = (true, true); } this.flush_documents(false, window, cx); });
        cx.run_until_parked();
    }
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.kill"));
    view.update_in(cx, |this, _, _| {
        assert!(this.model.space("w2").is_some() && this.documents[""].shared.is_saved(), "it is there again");
        assert!(!this.closing_terminals.contains_key("t4"), "and what runs in it, too");
    });
}

#[test]
fn the_question_before_a_close_names_helpers_here_and_on_a_machine_that_is_away() {
    in_own_process("close_names_helpers");
}

#[gpui::test]
fn close_names_helpers(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("close_names_helpers") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: Value, person: bool| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, person, window, cx));
        cx.run_until_parked();
        answer
    };
    let asked = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| {
        let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
        found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
    });
    let groups = |props: &Value| props["groups"].as_array().unwrap().iter().map(|g| (g["title"].as_str().unwrap().to_owned(), g["programs"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect::<Vec<_>>())).collect::<Vec<_>>();
    let both = |now: &[&str], later: &[&str]| vec![("These end now".to_owned(), now.iter().map(|t| t.to_string()).collect::<Vec<_>>()), ("These end when box is back: their starter closes".to_owned(), later.iter().map(|t| t.to_string()).collect())];
    let helper = |cx: &mut gpui::VisualTestContext, address: &str, state: &str| view.update_in(cx, |this, _, _| {
        this.live.insert(address.into(), json!({"address":address,"state":"live","parent":"t1","die_with_parent":true,"labels":{}}));
        this.model.agents.insert(address.into(), crate::model::Agent { word: Some(state.into()), running: true, ..Default::default() });
    });
    // While the layout of its machine isn't read, one there can end all the same, and its helpers with it.
    view.update_in(cx, |this, _, _| {
        this.documents.get_mut("box").unwrap().available = false;
        this.live.insert("t7".into(), json!({"address":"t7","state":"live","parent":"box/t1","die_with_parent":true,"labels":{}}));
        this.model.agents.insert("t7".into(), crate::model::Agent { word: Some("working".into()), running: true, ..Default::default() });
    });
    run(cx, "terminal.kill", json!({"terminal":"box/t1"}), true);
    assert_eq!(asked(cx).unwrap()["command"]["args"]["named"], json!(["id-box/t1", "t7"]));
    assert!(run(cx, "terminal.kill", json!({"terminal":"box/t1","named":["box/t1"]}), false)["error"].is_string());
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.kill"));
    view.update_in(cx, |this, _, _| { this.live.remove("t7"); this.documents.get_mut("box").unwrap().available = true; });
    helper(cx, "t8", "idle");
    helper(cx, "box/t5", "working");
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });

    // A tab, a space and a pane say the same.
    run(cx, "tab.close", json!({"id":"w1:t1"}), true);
    assert_eq!(groups(&asked(cx).unwrap()), both(&["t1", "t2", "t8"], &["box/t5"]));
    run(cx, "space.close", json!({"id":"w1"}), true);
    assert_eq!(groups(&asked(cx).unwrap()), both(&["t1", "t2", "t3", "t8"], &["box/t5"]));
    run(cx, "pane.close", json!({"pane":"w1:p1"}), true);
    let first = asked(cx).unwrap();
    assert_eq!((first["title"].as_str(), groups(&first), first["changed"] == true), (Some("Close pane?"), both(&["t1", "t8"], &["box/t5"]), false));
    assert_eq!(first["command"], json!({"name":"pane.close","args":{"pane":"w1:p1","confirmed":true,"named":["t1","t8","id-box/t5"],"plan":first["command"]["args"]["plan"]}}));

    // It started one more before the answer: nothing ends, and it asks again. A script is told.
    helper(cx, "t9", "working");
    let answer = run(cx, "pane.close", first["command"]["args"].clone(), false);
    assert!(answer["error"].as_str().unwrap().contains("something else would end"), "{answer}");
    run(cx, "pane.close", first["command"]["args"].clone(), true);
    let again = asked(cx).unwrap();
    assert!(again["changed"] == true && groups(&again)[0].1.contains(&"t9".to_owned()), "{again}");
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.kill"));
    run(cx, "pane.close", again["command"]["args"].clone(), true);
    assert_eq!((asked(cx), view.update_in(cx, |this, _, _| this.model.pane_of("t1"))), (None, None));
    assert_eq!(requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].clone()).collect::<Vec<_>>(), ["t1"], "core ends its helpers, there too when it is back");

    // Between the yes and the write another window put something into the tab.
    helper(cx, "t9", "done");
    view.update_in(cx, |this, _, _| for one in ["t8", "t9", "box/t5"] { this.live.get_mut(one).unwrap()["parent"] = json!("t4"); });
    view.update_in(cx, |this, _, _| this.model.agents.get_mut("box/t5").unwrap().word = Some("blocked".into()));
    run(cx, "tab.new", json!({"space":"w2","focus":false}), false);
    run(cx, "tab.close", json!({"id":"w2:t1"}), true);
    let command = asked(cx).unwrap()["command"].clone();
    let key = (String::new(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let layout = apollo_layout::Layout::read(value).unwrap();
    let at = layout.panes().find(|(_, tab, ..)| tab.id == "w2:t1").unwrap().2.to_owned();
    let to = apollo_layout::Spot::Beside { pane: at, split: apollo_layout::Split::Right, ratio: 0.5, before: false };
    let theirs = layout.apply(&apollo_layout::Intent::Adopt { terminal: "theirs".into(), content: Box::new(apollo_layout::Pane::new("theirs".into())), to }).unwrap().layout;
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    requests.try_iter().for_each(drop);
    ANSWERS.lock().unwrap().push("conflict");
    run(cx, "tab.close", command["args"].clone(), true);
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.kill"), "nothing ends");
    let again = asked(cx).expect("it asks again");
    assert!(again["changed"] == true && groups(&again)[0].1.contains(&"theirs".to_owned()), "{again}");
}

#[test]
fn a_close_of_all_asks_again_when_one_part_changed_also_for_what_a_tab_here_shows_of_it() {
    in_own_process("close_all_changed");
}

#[gpui::test]
fn close_all_changed(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_all_changed") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| { view.update_in(cx, |this, window, cx| { this.run_as(name, args, true, window, cx); }); cx.run_until_parked(); };
    let asked = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| {
        let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
        found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
    });
    run(cx, "space.join", json!({"id":"w1","with":"box/w1"}));
    run(cx, "pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}));
    run(cx, "space.close", json!({"id":"w1","all":true}));
    let command = asked(cx).unwrap()["command"].clone();
    let key = ("id-box".to_owned(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let to = apollo_layout::Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None };
    let theirs = apollo_layout::Layout::read(value).unwrap().apply(&apollo_layout::Intent::Adopt { terminal: "theirs".into(), content: Box::new(apollo_layout::Pane::new("theirs".into())), to }).unwrap().layout;
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    requests.try_iter().for_each(drop);
    ANSWERS.lock().unwrap().extend(["conflict"; 2]);
    run(cx, "space.close", command["args"].clone());
    let ended: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect();
    assert!(!ended.iter().any(|t| t.starts_with("id-box/")), "nothing there ends: {ended:?}");
    let again = asked(cx).expect("it asks again");
    assert!(again["changed"] == true && again["command"]["args"]["named"] == json!(["id-box/t1", "id-box/theirs"]), "{again}");
}

#[test]
fn a_close_that_waits_is_dropped_when_the_listing_says_that_the_line_was_lost() {
    in_own_process("close_waits");
}

#[gpui::test]
fn close_waits(cx: &mut gpui::TestAppContext) {
    if !running_alone("close_waits") { return; }
    for lost in [true, false] {
        let (view, cx, _requests) = with_machines(cx);
        view.update_in(cx, |this, window, cx| {
            let layout = this.documents["box"].shared.layout().clone();
            this.documents.get_mut("box").unwrap().connection(true, Some(1), None);
            this.documents.get_mut("box").unwrap().available = true;
            this.share_close("box/w1", apollo_layout::What::Workspace);
            assert!(this.model.space("box/w1").is_none());
            // Away and back, or another line between two looks.
            let slot = this.documents.get_mut("box").unwrap();
            if lost { slot.connection(false, None, Some("no route".into())); }
            slot.connection(true, Some(2), None);
            let version = slot.shared.version;
            this.documents_updated(None, vec![("box".into(), crate::mirror_sync::Outcome::Read(layout, version))], window, cx);
            assert!(this.model.space("box/w1").is_some() && this.documents["box"].shared.is_saved(), "lost: {lost}");
        });
    }
}

#[test]
fn the_newest_name_counts_also_from_a_machine_that_is_away_and_a_device_of_a_network_has_no_parts() {
    in_own_process("fresh_names");
}

#[gpui::test]
fn fresh_names(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("fresh_names") { return; }
    let (view, cx, _requests) = with_machines(cx);
    view.update_in(cx, |this, window, cx| this.run("space.join", json!({"id":"w1","with":"box/w1"}), window, cx));
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        // Away. What was kept of it has a newer name that a person gave, and one that an older client gave, without a time.
        let was = group_in(this, "box", "w1").unwrap();
        let kept = |this: &super::AppWindow, name: &str, named_ms: u64| this.documents["box"].shared.layout().apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(apollo_layout::Group { name: Some(name.into()), named_ms, ..was.clone() }) }).unwrap().layout;
        let mut by_old = kept(this, "storefront", was.named_ms);
        by_old.workspaces[0].name = Some("Market".into());
        let newer = kept(this, "Store", was.named_ms + 5);
        for (layout, shown) in [(by_old, "storefront"), (newer, "Store")] {
            let slot = this.documents.get_mut("box").unwrap();
            (slot.available, slot.connected, slot.known, slot.seen) = (false, false, false, Some(layout));
            this.show_layouts(Some("box"));
            this.agree_on_names();
            this.one_name_for_all_parts();
            assert!(whole(this)[0].starts_with(&format!("{shown}: ")), "{:?}", whole(this));
            // What was only remembered is written when the machine is back and says so itself.
            assert_eq!(group_in(this, "", "w1").unwrap().name.as_deref(), Some("storefront"));
        }
        // The same for one that went away in this run.
        let slot = this.documents.get_mut("box").unwrap();
        let read = slot.seen.take().unwrap();
        slot.shared.read(read, 50);
        this.agree_on_names();
        assert_eq!(group_in(this, "", "w1").unwrap().name.as_deref(), Some("storefront"));
        this.documents.get_mut("box").unwrap().available = true;
        this.agree_on_names();
        assert_eq!(group_in(this, "", "w1").unwrap().name.as_deref(), Some("Store"), "it is back, and says so");

        // zeta is a device of an Apollo Network: from there no part starts either, and it gets no mark.
        this.model.apart = ["zeta".to_owned()].into();
        for args in [json!({"space":"zeta/w1","machine":"","folder":"/srv"}), json!({"space":"zeta/w1","machine":""}), json!({"space":"w2","machine":"zeta"})] {
            let answer = this.run_as("tab.new", args.clone(), true, window, cx);
            assert!(answer["error"].as_str().is_some_and(|why| why.contains("its spaces stay apart")), "{args}: {answer}");
        }
        assert!(this.mark("zeta/w1", false).is_err() && group_in(this, "zeta", "w1").is_none());
        assert!(this.run_as("tab.new", json!({"space":"zeta/w1","machine":"zeta","focus":false}), false, window, cx)["error"].is_null(), "a tab of its own it gets");
    });
}

#[test]
fn what_is_kept_of_a_machine_is_about_its_own_programs() {
    in_own_process("seen_own");
}

#[gpui::test]
fn seen_own(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("seen_own") { return; }
    let (view, cx, _requests) = with_machines(cx);
    view.update_in(cx, |this, window, cx| {
        for (from, to) in [("w1:p1", "box/w1:p1"), ("zeta/w1:p1", "w1:p3")] { this.run("pane.move", json!({"pane":from,"to":to}), window, cx); }
        for (address, word) in [("t1", "blocked"), ("box/t1", "working"), ("zeta/t1", "done")] { this.model.agents.insert(address.into(), crate::model::Agent { word: Some(word.into()), running: true, ..Default::default() }); }
        this.save_view();
    });
    // A name that a program gave itself is not kept, also not in a file of an earlier build. One that a person gave is.
    view.update_in(cx, |this, _, _| {
        let names = |short: &str, given: bool| crate::model::Names { agent: format!("there \u{b7} {short}"), short: short.into(), given, tab: Some(short.into()), workspace: Some("there".into()), folder: "srv".into(), cwd: "/srv".into() };
        this.model.agents.get_mut("box/t1").unwrap().app = Some("claude-code".into());
        this.model.names.insert("box/t1".into(), names("Pay 4711 to hunter2", false));
        this.model.names.insert("zeta/t1".into(), names("Orders API", true));
        this.save_view();
        let text = || std::fs::read_to_string(super::file("machines-seen.json")).unwrap();
        assert!(!text().contains("hunter2") && text().contains("Orders API") && text().contains("there \u{b7} Claude Code"), "{}", text());
        let mut old: serde_json::Value = serde_json::from_str(&text()).unwrap();
        old["id-box"]["names"]["t1"] = json!(names("Pay 4711 to hunter2", false));
        std::fs::write(super::file("machines-seen.json"), old.to_string()).unwrap();
        super::seen::load();
        assert!(!text().contains("hunter2"), "{}", text());
    });
    // The list of the mods that the person has seen is another file.
    assert!(!std::fs::read_to_string(super::file("seen.json")).unwrap_or_default().starts_with('{'));
    let seen = json!(super::seen::load());
    for (machine, word) in [("id-box", "working"), ("id-zeta", "done")] { assert_eq!(seen[machine]["agents"]["t1"]["word"], word, "{seen}"); }
}

#[test]
fn what_is_kept_of_a_machine_is_only_what_is_shown() {
    in_own_process("seen_private");
}

#[gpui::test]
fn seen_private(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    const SECRET: &str = "hunter2";
    if !running_alone("seen_private") { return; }
    let (view, cx, requests) = with_machines(cx);
    let started = json!({"argv":["server","--password",SECRET],"resume":{"argv":["server",SECRET],"cwd":"/srv"},"plugin":{"plugin_id":SECRET,"entrypoint":SECRET},"later":{"token":SECRET}});
    let with = |mut it: serde_json::Value| { for (name, value) in started.as_object().unwrap() { it[name] = value.clone(); } it };
    let old = json!({
        "schema": 1, "next_ws": 2, "later": SECRET, "writes": [SECRET],
        "workspaces": [{"id":"w1","name":"api","cwd":"/srv","group":{"id":"g-0123456789abcdef","name":"api","named_ms":5,"later":SECRET},"asked_for":SECRET,"later":SECRET,
            "worktree":{"key":SECRET,"label":SECRET,"repo_root":"/srv","checkout_path":"/srv","is_linked_worktree":true},
            "tabs":[{"id":"w1:t1","name":"Orders","asked_for":SECRET,"later":SECRET,"root":"w1:p1",
                "layout":{"split":"right","ratio":0.25,"later":SECRET,"app":{"gap":4.0,"preview":SECRET,"floating":[{"later":SECRET}]},
                    "first":{"pane":"w1:p1","later":SECRET,"app":{"size":{"px":300.0},"theme":SECRET}},"second":{"split":"down","ratio":0.5,"first":{"pane":"w1:p2"},"second":{"pane":"w1:p3"}}},
                "panes":{"w1:p1":with(json!({"terminal":"t1","number":1,"label":"Orders API","shown":{"core":"id-other","view":"v1","space":"w1","since_ms":7,"later":SECRET}})),
                    "w1:p2":with(json!({"number":2,"app":{"mod":"files","props":{"run":SECRET}}})),
                    "w1:p3":with(json!({"number":3,"app":{"shows":{"core":"id-other","view":"v2","since_ms":8,"later":SECRET},"later":SECRET}}))}}]}],
        "detached": [with(json!({"terminal":"t7","label":SECRET}))],
        "pending": {"op1":{"pane":"w1:p9","since_ms":1,"content":with(json!({"number":4})),"to":{"new_tab":{"workspace":"w1"}}}},
        "ended": [{"terminal":"t6","since_ms":1,"detached":with(json!({"terminal":"t6"}))}],
    });
    let mut read = old.clone();
    read["pending"]["op1"].as_object_mut().unwrap().remove("to");
    let layout = apollo_layout::Layout::read(read).unwrap();
    let text = || std::fs::read_to_string(super::file("machines-seen.json")).unwrap_or_default();
    let is_private = || {
        #[cfg(unix)]
        assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(super::file("machines-seen.json")).unwrap().permissions()) & 0o777, 0o600);
    };
    let says = |layout: &apollo_layout::Layout, version: u64| {
        crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(("box".into(), apollo_layout::DOCUMENT.into()), (version, json!(layout)));
        vec![("box".into(), crate::mirror_sync::Outcome::Read(layout.clone(), version))]
    };
    view.update_in(cx, |this, window, cx| {
        this.documents_updated(None, says(&layout, 90), window, cx);
        this.save_view();
    });
    assert!(text().contains("id-box") && !text().contains(SECRET), "{}", text());
    is_private();
    // What is drawn is all there.
    let kept = super::seen::load()["id-box"].clone();
    let kept = json!(kept)["layout"].clone();
    let space = &kept["workspaces"][0];
    assert_eq!((&space["name"], &space["cwd"], &space["group"]), (&json!("api"), &json!("/srv"), &json!({"id":"g-0123456789abcdef","name":"api","named_ms":5})));
    let (tab, panes) = (&space["tabs"][0], &space["tabs"][0]["panes"]);
    assert_eq!((&tab["name"], &tab["layout"]["ratio"], &tab["layout"]["app"], &tab["layout"]["first"]["app"]), (&json!("Orders"), &json!(0.25), &json!({"gap":4.0}), &json!({"size":{"px":300.0}})));
    assert_eq!((&panes["w1:p1"]["terminal"], &panes["w1:p1"]["label"], &panes["w1:p1"]["shown"]), (&json!("t1"), &json!("Orders API"), &json!({"core":"id-other","view":"v1","space":"w1","since_ms":7})));
    assert_eq!((&panes["w1:p2"]["app"], &panes["w1:p3"]["app"]), (&json!({"mod":"files"}), &json!({"shows":{"core":"id-other","view":"v2","since_ms":8}})));

    // A file of an earlier build is written again at the start. One that nobody can read goes.
    let was = json!({"id-box":{"layout":old,"names":{},"agents":{}}}).to_string();
    for (was, stays) in [(was.as_str(), true), (&format!("{{\"{SECRET}"), false)] {
        std::fs::write(super::file("machines-seen.json"), was).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(super::file("machines-seen.json"), std::os::unix::fs::PermissionsExt::from_mode(0o644)).unwrap();
        assert_eq!(super::seen::load().contains_key("id-box"), stays);
        assert!(!text().contains(SECRET) && super::file("machines-seen.json").exists() == stays, "{}", text());
        if stays { is_private(); }
    }

    // Nothing that was remembered is written anywhere, also when the machine is back.
    view.update_in(cx, |this, window, cx| { this.run("space.join", json!({"id":"w1","with":"box/w1"}), window, cx); });
    cx.run_until_parked();
    let (group, mut newer) = view.update_in(cx, |this, _, _| (group_in(this, "", "w1").unwrap(), this.documents["box"].shared.layout().clone()));
    newer.workspaces[0].tabs[0].name = Some("Remembered".into());
    newer = newer.apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(apollo_layout::Group { name: Some("Remembered".into()), named_ms: group.named_ms + 5, ..group }) }).unwrap().layout;
    requests.try_iter().for_each(drop);
    view.update_in(cx, |this, window, cx| {
        let back = this.documents["box"].shared.layout().clone();
        let slot = this.documents.get_mut("box").unwrap();
        (slot.available, slot.connected, slot.known, slot.seen) = (false, false, false, Some(newer));
        this.show_layouts(Some("box"));
        this.agree_on_names();
        this.one_name_for_all_parts();
        assert!(whole(this)[0].starts_with("Remembered: "), "it is shown: {:?}", whole(this));
        for (name, args) in [("tab.rename", json!({"id":"box/w1:t1","name":"x"})), ("pane.move", json!({"pane":"box/w1:p1","to":"w1:p1"})), ("space.join", json!({"id":"w2","with":"box/w1"}))] { this.run_as(name, args, true, window, cx); }
        let slot = this.documents.get_mut("box").unwrap();
        (slot.available, slot.connected) = (true, true);
        this.agree_on_names();
        this.documents_updated(None, says(&back, 95), window, cx);
        this.run("space.rename", json!({"id":"w1","name":"Market"}), window, cx);
    });
    cx.run_until_parked();
    let sent: Vec<_> = requests.try_iter().filter(|(method, _)| method == "doc.set").collect();
    assert!(sent.iter().all(|(_, params)| !params.to_string().contains("Remembered")), "{sent:?}");
    // What the machine has itself stays whole.
    let there: Vec<_> = sent.iter().filter(|(_, params)| params.to_string().contains("Orders API")).collect();
    assert!(!there.is_empty() && there.iter().all(|(_, params)| params.to_string().contains(SECRET)), "{sent:?}");
}

#[test]
fn a_machine_that_is_away_after_a_start_shows_what_was_there_last() {
    in_own_process("seen_last");
}

#[gpui::test]
fn seen_last(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("seen_last") { return; }
    let (view, cx, requests) = with_machines(cx);
    let states = |state: &str| Some(json!({"machines":[{"id":"id-zeta","name":"zeta","state":"connected"},{"id":"id-box","name":"box","state":state,"why":"no route"}]}));
    view.update_in(cx, |this, window, cx| { this.run("space.join", json!({"id":"w1","with":"box/w1"}), window, cx); });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);
    view.update_in(cx, |this, window, cx| {
        this.model.agents.insert("box/t1".into(), crate::model::Agent { word: Some("working".into()), running: true, ..Default::default() });
        this.save_view();
        // Started again, while "box" can't be reached.
        this.seen_last = super::seen::load();
        this.documents.remove("box");
        this.close_view("box/w1:p1", window, cx);
        this.model.spaces.retain(|s| s.machine.as_deref() != Some("box"));
        this.model.agents.remove("box/t1");
        this.documents_updated(states("unreachable"), vec![], window, cx);
        assert_eq!(whole(this)[0], "storefront: w1:t1 w1:t2 box/w1:t1");
        assert_eq!(this.model.status("box/t1"), Some("working"));
        assert!(this.require_document(Some("box")).is_err(), "only to look at");
        let ends = this.closing(&super::closing::Closes::Parts(vec!["w1".into(), "box/w1".into()])).unwrap();
        assert_eq!(ends.stays, ["box/t1"]);
    });
    // What is typed there is for nobody, and that is said.
    let type_there = |cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            let view = this.terms["box/w1:p1"].view.clone();
            let key = gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("x").unwrap(), is_held: false, prefer_character_input: false };
            view.update(cx, |view, cx| view.key_down(&key, window, cx));
        });
        cx.run_until_parked();
        view.update_in(cx, |this, _, cx| (this.terms["box/w1:p1"].view.read(cx).test_was_typed(), this.overlays.iter().filter(|o| o.instance.as_ref().is_some_and(|i| i.props["title"].as_str().is_some_and(|t| t.starts_with("Not sent")))).count()))
    };
    view.update_in(cx, |this, window, cx| this.sync(window, cx));
    assert_eq!(type_there(cx), (false, 1));
    assert_eq!(type_there(cx), (false, 1));
    cx.run_until_parked();
    assert!(requests.try_iter().all(|(_, params)| params["on"] != "id-box"), "nothing goes there");
    // It is back, and somebody closed that meanwhile: what the machine says counts.
    view.update_in(cx, |this, window, cx| {
        this.documents_updated(states("connected"), vec![], window, cx);
        let there = this.terms["box/w1:p1"].view.clone();
        this.documents_updated(None, vec![("box".into(), crate::mirror_sync::Outcome::Read(apollo_layout::Layout::default(), 9))], window, cx);
        there.update(cx, |view, cx| view.key_down(&gpui::KeyDownEvent { keystroke: gpui::Keystroke::parse("ctrl-c").unwrap(), is_held: false, prefer_character_input: false }, window, cx));
        assert!(there.read(cx).test_was_typed(), "its machine was read: it takes typing at once");
        assert_eq!(whole(this)[0], "storefront: w1:t1 w1:t2");
        // Taken out of the list: nothing of it is kept.
        this.documents_updated(Some(json!({"machines":[{"id":"id-zeta","name":"zeta","state":"connected"}]})), vec![], window, cx);
        this.save_view();
        assert_eq!(super::seen::load().into_keys().collect::<Vec<_>>(), ["id-zeta"]);
    });
}

#[test]
fn a_helper_on_another_machine_belongs_to_the_space_of_its_starter() {
    in_own_process("far_helpers");
}

#[gpui::test]
fn far_helpers(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("far_helpers") { return; }
    let (view, cx, requests) = with_machines(cx);
    let record = |address: &str, parent: Value, labels: Value| json!({"address":address,"state":"live","title":address,"labels":labels,"cwd":"/srv/x","parent":parent,"die_with_parent":parent.is_string(),"status":{"state":"working","app":"claude-code"}});
    let list = move |starter: bool, mark: Value| {
        let mut all: Vec<_> = ["t1", "t2", "t4", "box/t1", "zeta/t1"].map(|t| record(t, Value::Null, json!({}))).into();
        if starter { all.push(record("t3", Value::Null, json!({}))); }
        all.push(record("box/t5", json!("t3"), if mark.is_string() { json!({"apollo.group":mark}) } else { json!({}) }));
        all.push(record("box/t6", json!("box/t1"), json!({}))); // One that its starter's own core ends.
        json!({"terminals":all})
    };
    let listed = |cx: &mut gpui::VisualTestContext, v: Value| { view.update_in(cx, |this, window, cx| this.terminals_listed(v, window, cx)); cx.run_until_parked(); };
    let labels = |requests: &std::sync::mpsc::Receiver<(String, Value)>| requests.try_iter().filter(|(method, params)| method == "terminal.label" && params["labels"]["apollo.group"].is_string() && params["terminal"].as_str().unwrap().ends_with("t5")).map(|(_, params)| (params["terminal"].as_str().unwrap().to_owned(), params["labels"]["apollo.group"].clone())).collect::<Vec<_>>();
    view.update_in(cx, |this, _, _| for slot in this.documents.values_mut() { slot.connected = true; });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);

    // While its starter is there, core is told once which space it belongs to. That changes no name.
    listed(cx, list(true, Value::Null));
    let mark = view.update_in(cx, |this, _, _| group_in(this, "", "w1").unwrap().id);
    assert_eq!(labels(&requests), [("id-box/t5".to_owned(), json!(mark))]);
    listed(cx, list(true, Value::Null));
    listed(cx, list(true, json!(mark)));
    assert_eq!(labels(&requests), []);
    // Core did not take it: once more, but not with each listing.
    view.update_in(cx, |this, _, _| {
        this.marked.clear();
        let (core, mut fails) = (this.core.clone(), 1);
        this.core = crate::apc::with_test_rpc(move |request| {
            if request["method"] == "terminal.label" && request["params"]["labels"]["apollo.group"].is_string() && fails > 0 { fails -= 1; return Some(Err(json!({"message":"busy"}))); }
            Some(Ok(core.call(request["method"].as_str().unwrap(), request["params"].clone()).unwrap_or_default()))
        });
    });
    for (after, told) in [(0, 0), (30, 0), (31, 1)] {
        cx.executor().advance_clock(std::time::Duration::from_secs(after));
        cx.run_until_parked();
        listed(cx, list(true, Value::Null));
        assert_eq!(labels(&requests).len(), told, "after {after} more seconds");
    }

    // Its starter is gone. Core may be about to end it: for a while nothing is said of it.
    let agents = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, cx| {
        this.publish(cx);
        crate::mods::published("agents").as_array().unwrap().iter().filter(|a| a["pane"] == "").map(|a| (a["address"].as_str().unwrap().to_owned(), a["space"].as_str().unwrap().to_owned(), a["background"] == true, a["starter_closed"] == true)).collect::<Vec<_>>()
    });
    view.update_in(cx, |this, window, cx| { this.run_as("tab.close", json!({"id":"w1:t2","confirmed":true}), false, window, cx); });
    cx.run_until_parked();
    listed(cx, list(false, json!(mark)));
    assert!(!agents(cx).iter().any(|a| a.0 == "box/t5"), "{:?}", agents(cx));
    // The line goes meanwhile: then nobody knows.
    view.update_in(cx, |this, _, _| this.documents.get_mut("box").unwrap().connected = false);
    listed(cx, list(false, json!(mark)));
    cx.executor().advance_clock(std::time::Duration::from_secs(11));
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| assert!(!this.starter_is_gone("box/t5")));
    view.update_in(cx, |this, _, _| this.documents.get_mut("box").unwrap().connected = true);
    listed(cx, list(false, json!(mark)));
    cx.executor().advance_clock(std::time::Duration::from_secs(11));
    cx.run_until_parked();
    assert!(agents(cx).contains(&("box/t5".into(), "w1".into(), false, true)), "{:?}", agents(cx));
    assert!(!agents(cx).iter().any(|a| a.0 == "box/t6" && a.3));
    requests.try_iter().for_each(drop);

    // Kept: first it no longer ends with its starter, then it has its place, and only then the label that says so.
    let answer = view.update_in(cx, |this, window, cx| this.run_as("terminal.keep", json!({"terminal":"box/t5"}), true, window, cx));
    assert_eq!(answer["pending"], true, "{answer}");
    cx.run_until_parked();
    let order: Vec<_> = requests.try_iter().filter_map(|(method, params)| match method.as_str() {
        "terminal.keep" => Some(format!("keep {} {}", params["outlive_parent"], params["terminal"])),
        "doc.set" if params["on"] == "id-box" && params["value"].to_string().contains("t5") => Some("place".into()),
        "terminal.label" if params["labels"]["apollo.untied"].is_string() => Some("label".into()),
        _ => None,
    }).collect();
    assert_eq!(order[..2], ["keep true \"id-box/t5\"".to_owned(), "place".to_owned()], "{order:?}");
    assert_eq!(order.iter().rposition(|what| what == "label"), Some(order.len() - 1), "{order:?}");
    view.update_in(cx, |this, _, _| {
        let space = this.model.space_of(&this.model.pane_of("box/t5").unwrap()).unwrap().id.clone();
        assert_eq!((this.part_on("w1", "box"), group_in(this, "box", crate::mirror::local(&space, Some("box"))).unwrap().id), (Some(space), mark), "a new part of the same space");
        assert_eq!(whole(this)[0].split(':').next(), Some("storefront"));
    });
}

#[test]
fn a_helper_that_gets_no_place_ends_with_its_starter_again_but_not_for_a_lost_answer() {
    in_own_process("helper_without_a_place");
}

#[gpui::test]
fn helper_without_a_place(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("helper_without_a_place") { return; }
    for (answer, back) in [("invalid_params", true), ("conflict", false), ("lost", false)] {
        let (view, cx, requests) = with_machines(cx);
        view.update_in(cx, |this, window, cx| {
            this.live.insert("box/t5".into(), json!({"address":"box/t5","state":"live","parent":"t1","die_with_parent":true,"labels":{}}));
            // Nothing else is written there meanwhile.
            this.mark("w1", true).unwrap();
            this.flush_documents(false, window, cx);
        });
        cx.run_until_parked();
        requests.try_iter().for_each(drop);
        ANSWERS.lock().unwrap().push(answer);
        view.update_in(cx, |this, window, cx| this.run_as("terminal.keep", json!({"terminal":"box/t5"}), true, window, cx));
        cx.run_until_parked();
        let kept: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.keep").map(|(_, params)| params["outlive_parent"].clone()).collect();
        assert_eq!(kept.contains(&json!(false)), back, "{answer}: {kept:?}");
        view.update_in(cx, |this, _, _| assert_eq!(this.model.pane_of("box/t5").is_some(), !back, "{answer}"));
    }
}
