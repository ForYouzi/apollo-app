// Tabs with panes of several machines. Included in the tests of window.rs, as groups_tests.rs is.

/// Each tab that a person sees, with the programs in it.
fn tabs_seen(this: &super::AppWindow) -> Vec<String> { this.model.tabs().map(|t| format!("{}: {}", t.id, crate::model::addresses(&t.root).join(" "))).collect() }

/// The programs that core was told to end.
fn ended(requests: &std::sync::mpsc::Receiver<(String, serde_json::Value)>) -> Vec<String> {
    let mut all: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().replace("id-", "")).collect();
    all.sort();
    all
}

/// The panes in the layout of a machine: id, program, and whether that is seen elsewhere or it shows one of another machine.
fn panes_of(this: &super::AppWindow, machine: &str) -> Vec<String> {
    this.documents[machine].shared.layout().panes().map(|(_, tab, id, pane)| {
        let what = if pane.shown().is_some() { " shown" } else if pane.shows().is_some() { " shows" } else { "" };
        format!("{} {id} {}{what}", tab.id, pane.terminal.as_deref().unwrap_or("-"))
    }).collect()
}

fn set_line(this: &mut super::AppWindow, machine: &str, there: bool) { let slot = this.documents.get_mut(machine).unwrap(); (slot.available, slot.connected) = (there, there); }

#[test]
fn a_tab_shows_programs_of_other_machines_and_gives_them_back() {
    in_own_process("mixed_tabs");
}

#[gpui::test]
fn mixed_tabs(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("mixed_tabs") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| tabs_seen(this));
    let panes = |cx: &mut gpui::VisualTestContext, machine: &str| view.update_in(cx, |this, _, _| panes_of(this, machine));

    // One of box beside one of here. It runs on where it is, and its own pane stays there.
    let moved = run(cx, "pane.move", json!({"pane":"box/w1:p1","to":"w1:p3","place":"down"}));
    let pane = moved["pane"].as_str().unwrap_or_else(|| panic!("{moved}")).to_owned();
    assert_eq!(moved["tab"], "w1:t2");
    assert_eq!(seen(cx), ["w1:t1: t1 t2", "w1:t2: t3 box/t1", "w2:t1: t4", "zeta/w1:t1: zeta/t1"]);
    assert_eq!(panes(cx, "box"), ["w1:t1 w1:p1 t1 shown"]);
    view.update_in(cx, |this, _, cx| {
        assert_eq!((this.model.pane_of("box/t1"), this.model.focused_pane()), (Some(pane.clone()), Some(pane.clone())));
        this.publish(cx);
        let spaces: Vec<_> = crate::mods::published("spaces").as_array().unwrap().iter().map(|s| s["id"].clone()).collect();
        assert_eq!(spaces, [json!("w1"), json!("w2"), json!("zeta/w1")], "one with nothing to see is no entry");
    });
    // A name goes to the program, in the layout of its machine.
    run(cx, "pane.rename", json!({"pane":pane,"name":"Orders"}));
    view.update_in(cx, |this, _, _| {
        let layout = this.documents["box"].shared.layout();
        assert_eq!(layout.panes().next().unwrap().3.label.as_deref(), Some("Orders"));
        assert_eq!(this.model.tab_of(&pane).unwrap().root.find(&pane).unwrap().title.as_deref(), Some("Orders"));
    });
    // On to another tab here, and then to one of a third machine.
    run(cx, "pane.move", json!({"pane":pane,"to":"w2:t1"}));
    assert_eq!(seen(cx), ["w1:t1: t1 t2", "w1:t2: t3", "w2:t1: t4 box/t1", "zeta/w1:t1: zeta/t1"]);
    let pane = view.update_in(cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
    run(cx, "pane.move", json!({"pane":pane,"to":"zeta/w1:p1"}));
    assert_eq!(seen(cx), ["w1:t1: t1 t2", "w1:t2: t3", "w2:t1: t4", "zeta/w1:t1: zeta/t1 box/t1"]);
    assert_eq!(panes(cx, "").iter().filter(|pane| pane.ends_with("shows")).count(), 0, "where it was seen before is gone");

    // Home again, in a tab of its own.
    let pane = view.update_in(cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
    let back = run(cx, "pane.move", json!({"pane":pane,"to":"tab"}));
    assert_eq!((back["pane"].as_str(), seen(cx)), (Some("box/w1:p1"), ["w1:t1: t1 t2", "w1:t2: t3", "w2:t1: t4", "zeta/w1:t1: zeta/t1", "box/w1:t1: box/t1"].map(str::to_owned).to_vec()));
    assert_eq!((panes(cx, "box"), panes(cx, "zeta")), (vec!["w1:t1 w1:p1 t1".to_owned()], vec!["w1:t1 w1:p1 t1".to_owned()]));

    // A whole tab, with its splits, into a tab of another machine.
    run(cx, "tab.merge", json!({"id":"w1:t1","to":"box/w1:t1","place":"left"}));
    assert_eq!(seen(cx), ["w1:t2: t3", "w2:t1: t4", "zeta/w1:t1: zeta/t1", "box/w1:t1: t1 t2 box/t1"]);
    assert!(requests.try_iter().all(|(method, _)| !["terminal.kill", "terminal.run"].contains(&method.as_str())), "no program noticed any of it");

    // Closed here, it ends there.
    let pane = view.update_in(cx, |this, _, _| this.model.pane_of("t2").unwrap());
    run(cx, "pane.close", json!({"pane":pane}));
    assert_eq!((ended(&requests), seen(cx)), (vec!["t2".to_owned()], ["w1:t2: t3", "w2:t1: t4", "zeta/w1:t1: zeta/t1", "box/w1:t1: t1 box/t1"].map(str::to_owned).to_vec()));
    assert_eq!(panes(cx, "box").len(), 2);
    // The tab of box closes with all that is seen in it.
    run(cx, "tab.close", json!({"id":"box/w1:t1","confirmed":true}));
    assert_eq!((ended(&requests), seen(cx)), (vec!["box/t1".to_owned(), "t1".to_owned()], ["w1:t2: t3", "w2:t1: t4", "zeta/w1:t1: zeta/t1"].map(str::to_owned).to_vec()));
}

#[test]
fn a_program_starts_beside_one_of_another_machine_on_that_machine() {
    in_own_process("split_beside_shown");
}

#[gpui::test]
fn split_beside_shown(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("split_beside_shown") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    run(cx, "pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}));
    requests.try_iter().for_each(drop);
    run(cx, "pane.split", json!({"direction":"down"}));
    let params = requests.try_iter().find(|(method, _)| method == "terminal.run").unwrap().1;
    assert_eq!(params["on"], "id-box");
    view.update_in(cx, |this, _, _| {
        assert_eq!(tabs_seen(this), ["w1:t1: t1 t2", "w1:t2: t3 box/t1 box/t20", "w2:t1: t4", "zeta/w1:t1: zeta/t1"]);
        let pane = this.model.pane_of("box/t20").unwrap();
        assert_eq!(this.model.focused_pane(), Some(pane.clone()), "it is in front");
        let root = &this.model.tab("w1:t2").unwrap().root;
        assert_eq!(root.parent_of(&pane).unwrap().axis(), Some(crate::layout::Axis::Column));
        assert!(this.documents["box"].shared.layout().pending.is_empty());
        assert_eq!(panes_of(this, "box").iter().filter(|pane| pane.ends_with("shown")).count(), 2);
    });
    // One that does not start leaves no place behind.
    let core = crate::apc::with_test_rpc(|request| Some(if request["method"] == "terminal.run" { Err(json!({"message":"no such program","data":{"kind":"invalid_params"}})) } else { Ok(json!({})) }));
    view.update_in(cx, |this, _, _| this.core = core);
    run(cx, "pane.split", json!({"direction":"right"}));
    view.update_in(cx, |this, _, _| {
        assert_eq!(panes_of(this, "").iter().filter(|pane| pane.ends_with("shows")).count(), 2, "{:?}", panes_of(this, ""));
        assert!(this.documents["box"].shared.layout().pending.is_empty());
    });
}

#[test]
fn what_runs_on_a_machine_closes_with_its_part_wherever_it_is_seen() {
    in_own_process("close_mixed");
}

#[gpui::test]
fn close_mixed(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_mixed") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| tabs_seen(this));
    for with in ["box/w1", "zeta/w1"] { run(cx, "space.join", json!({"id":"w1","with":with})); }
    // t3 and box/t1 in one tab here, and t2 in the tab of zeta.
    run(cx, "pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}));
    run(cx, "pane.move", json!({"pane":"w1:p2","to":"zeta/w1:p1"}));
    assert_eq!(seen(cx), ["w1:t1: t1", "w1:t2: t3 box/t1", "w2:t1: t4", "zeta/w1:t1: zeta/t1 t2"]);
    requests.try_iter().for_each(drop);

    // A tab that closes ends what is seen in it, and not what only has its place there.
    view.update_in(cx, |this, window, cx| this.run_as("pane.move", json!({"pane":"w1:p1","to":"w1:p3"}), false, window, cx));
    cx.run_until_parked();
    assert_eq!(seen(cx), ["w1:t2: t3 t1 box/t1", "w2:t1: t4", "zeta/w1:t1: zeta/t1 t2"]);

    // What runs on this computer closes, also t2, which is seen in a tab of zeta. The tab here stays with what box runs.
    let ends = view.update_in(cx, |this, _, _| this.closing_of(&["w1".into()], false).stays.len());
    assert_eq!(ends, 0);
    run(cx, "space.close", json!({"id":"w1","confirmed":true}));
    assert_eq!(ended(&requests), ["t1", "t2", "t3"]);
    assert_eq!(seen(cx), ["w1:t2: box/t1", "w2:t1: t4", "zeta/w1:t1: zeta/t1"]);
    // Its place there goes with it, and not only when somebody tidies.
    let showing = |cx: &mut gpui::VisualTestContext, machine: &str| view.update_in(cx, |this, _, _| panes_of(this, machine)).iter().filter(|pane| pane.ends_with("shows")).count();
    assert_eq!((showing(cx, ""), showing(cx, "zeta")), (1, 0));
    // Then what runs on box: the tab that showed it goes, too.
    run(cx, "space.close", json!({"id":"box/w1","confirmed":true}));
    assert_eq!((ended(&requests), seen(cx)), (vec!["box/t1".to_owned()], vec!["w2:t1: t4".to_owned(), "zeta/w1:t1: zeta/t1".to_owned()]));
    assert_eq!(showing(cx, ""), 0);
}

#[test]
fn a_program_that_ends_or_whose_machine_is_away_leaves_the_others_in_the_tab() {
    in_own_process("mixed_ends");
}

#[gpui::test]
fn mixed_ends(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("mixed_ends") { return; }
    let (view, cx, requests) = with_machines(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    for pane in ["box/w1:p1", "zeta/w1:p1"] { run(cx, "pane.move", json!({"pane":pane,"to":"w1:p3"})); }
    requests.try_iter().for_each(drop);

    // The line to box is lost. Its pane stays where it was, and closing it takes only that place.
    view.update_in(cx, |this, _, _| set_line(this, "box", false));
    view.update_in(cx, |this, _, _| { this.show_layouts(Some("box")); assert_eq!(tabs_seen(this)[1], "w1:t2: t3 zeta/t1 box/t1"); });
    let pane = view.update_in(cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
    let why = run(cx, "pane.move", json!({"pane":pane,"to":"tab"}));
    assert!(why["error"].as_str().is_some_and(|why| why.contains("box is away")), "{why}");
    run(cx, "pane.close", json!({"pane":pane}));
    assert!(ended(&requests).is_empty());
    view.update_in(cx, |this, _, _| {
        assert_eq!(tabs_seen(this), ["w1:t1: t1 t2", "w1:t2: t3 zeta/t1", "w2:t1: t4", "box/w1:t1: box/t1"], "it has its own tab there");
        assert_eq!(panes_of(this, "box"), ["w1:t1 w1:p1 t1 shown"], "nothing could be written there");
    });

    // One that ends by itself goes here and there.
    view.update_in(cx, |this, window, cx| {
        let pane = this.model.pane_of("zeta/t1").unwrap();
        this.pane_closed(&pane, true, Some(0));
        this.flush_documents(false, window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| {
        assert_eq!(tabs_seen(this)[1], "w1:t2: t3");
        assert!(panes_of(this, "zeta").is_empty() && !panes_of(this, "").iter().any(|pane| pane.ends_with("shows")), "{:?}", panes_of(this, ""));
    });
}

#[test]
fn what_a_client_left_between_two_writes_is_tidied_after_two_looks() {
    in_own_process("tidy_mixed");
}

#[gpui::test]
fn tidy_mixed(cx: &mut gpui::TestAppContext) {
    if !running_alone("tidy_mixed") { return; }
    let (view, cx, _requests) = with_machines(cx);
    // A place that shows a program which never named it, older than a minute.
    view.update_in(cx, |this, _, _| {
        for slot in this.documents.values_mut() { slot.connected = true; }
        let showing = apollo_layout::Pane::showing("id-box", "0123456789abcdef", 1);
        this.share(None, apollo_layout::Intent::Show { content: Box::new(showing), to: super::AppWindow::beside("w1:p3", crate::layout::Axis::Row, 0.5) }).unwrap();
        assert_eq!(tabs_seen(this)[1], "w1:t2: t3", "nobody sees it");
        assert_eq!(panes_of(this, "").iter().filter(|pane| pane.ends_with("shows")).count(), 1);
    });
    let left = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| panes_of(this, "").iter().filter(|pane| pane.ends_with("shows")).count());
    for (minute, there) in [(0, 1), (1, 1), (2, 0)] {
        if minute > 0 { cx.executor().advance_clock(std::time::Duration::from_secs(61)); }
        else { view.update_in(cx, |this, window, cx| { this.flush_documents(false, window, cx); this.tend_mixed(window, cx); }); }
        cx.run_until_parked();
        assert_eq!(left(cx), there, "minute {minute}");
    }
}
