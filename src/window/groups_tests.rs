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

    view.update_in(cx, |this, _, _| this.documents.get_mut("box").unwrap().available = false);
    run(cx, "space.rename", json!({"id":"w1","name":"Store"}));
    assert_eq!(names(cx), ["Store", "Shop"]);
    view.update_in(cx, |this, _, _| assert!(this.model.spaces.iter().filter(|s| s.group.is_some()).all(|s| s.name == "Store"), "it shows the new one already"));
    view.update_in(cx, |this, _, _| { this.documents.get_mut("box").unwrap().available = true; this.agree_on_names(); });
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
