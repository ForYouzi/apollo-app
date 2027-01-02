// What closing ends. Included in the tests of window.rs, as groups_tests.rs is.

/// Two machines beside this one, as `with_machines` has them, and what a person does there.
struct Closer<'a> { view: gpui::Entity<super::AppWindow>, cx: &'a mut gpui::VisualTestContext, requests: std::sync::mpsc::Receiver<(String, serde_json::Value)> }

impl<'a> Closer<'a> {
    fn new(cx: &'a mut gpui::TestAppContext) -> Self {
        let (view, cx, requests) = with_machines(cx);
        Self { view, cx, requests }
    }

    fn look<T>(&mut self, then: impl FnOnce(&mut super::AppWindow) -> T) -> T { self.view.update_in(self.cx, |this, _, _| then(this)) }

    fn run(&mut self, name: &str, args: serde_json::Value, person: bool) -> serde_json::Value {
        let answer = self.view.update_in(self.cx, |this, window, cx| this.run_as(name, args, person, window, cx));
        self.cx.run_until_parked();
        answer
    }

    /// The question that is open, which closes with this.
    fn asked(&mut self) -> Option<serde_json::Value> {
        self.view.update_in(self.cx, |this, window, cx| {
            let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
            found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
        })
    }

    fn yes(&mut self, question: &serde_json::Value) -> serde_json::Value {
        let command = question["command"].clone();
        self.run(command["name"].as_str().unwrap(), command["args"].clone(), true)
    }

    /// What core was told to end since the last time, by the ids of the machines.
    fn ended(&mut self) -> Vec<String> {
        let mut all: Vec<_> = self.requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect();
        all.sort();
        all
    }

    fn seen(&mut self) -> Vec<String> { self.look(|this| tabs_seen(this)) }

    fn listed(&mut self, machines: serde_json::Value) {
        self.view.update_in(self.cx, |this, window, cx| this.documents_updated(Some(serde_json::json!({"machines":machines})), vec![], window, cx));
        self.cx.run_until_parked();
    }

    /// No agent, as its machine says.
    fn shell(&mut self, address: &str) {
        self.look(|this| {
            this.model.agents.remove(address);
            this.live.insert(address.into(), serde_json::json!({"address":address,"state":"live","labels":{}}));
        });
    }
}

/// Each list of a question: its title, and the programs by address.
fn groups_in(question: &serde_json::Value) -> Vec<(String, Vec<String>)> {
    question["groups"].as_array().into_iter().flatten().map(|g| (g["title"].as_str().unwrap().to_owned(), g["programs"].as_array().unwrap().iter().map(|t| t.as_str().unwrap().to_owned()).collect())).collect()
}

fn lists(now: &[&str], stays: &[&str]) -> Vec<(String, Vec<String>)> {
    [("These end now", now), ("These run on", stays)].into_iter().filter(|(_, all)| !all.is_empty()).map(|(title, all)| (title.to_owned(), all.iter().map(|t| (*t).to_owned()).collect())).collect()
}

#[test]
fn an_answer_is_for_the_machine_that_the_question_was_about() {
    in_own_process("close_after_names_moved");
}

#[gpui::test]
fn close_after_names_moved(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_after_names_moved") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    it.run("space.close", json!({"id":"box/w1"}), true);
    let question = it.asked().unwrap();
    it.ended();
    // Both have a space w1 with a program t1. They swap their names before the answer.
    it.listed(json!([{"id":"id-zeta","name":"box","state":"connected"},{"id":"id-box","name":"zeta","state":"connected"}]));
    it.yes(&question);
    assert_eq!(it.ended(), ["id-box/t1"]);
    // What is open and only has the name closes, and it says so.
    it.view.update_in(it.cx, |this, window, cx| this.open_overlay("open".into(), json!({"mod":"confirm","kind":"dialog","props":{"title":"Remove box?","command":{"name":"machine.remove","args":{"machine":"box"}}}}), window, cx));
    it.listed(json!([{"id":"id-zeta","name":"zeta","state":"connected"},{"id":"id-box","name":"box","state":"connected"}]));
    assert_eq!(it.asked(), None);
    let titles = it.look(|this| this.overlays.iter().filter_map(|o| o.instance.as_ref()?.props["title"].as_str().map(str::to_owned)).collect::<Vec<_>>());
    assert!(titles.iter().any(|title| title == "box has another name now"), "{titles:?}");
    // One that is gone by then, and another one has its name.
    it.run("space.close", json!({"id":"zeta/w1"}), true);
    let question = it.asked().unwrap();
    it.listed(json!([{"id":"id-new","name":"zeta","state":"connected"}]));
    let answer = it.yes(&question);
    assert!(answer["error"].as_str().is_some_and(|why| why.contains("nothing was closed")), "{answer}");
    assert!(it.ended().is_empty() && it.asked().is_none());
}

#[test]
fn a_worktree_that_goes_ends_only_what_belongs_to_its_space() {
    in_own_process("close_worktree");
}

#[gpui::test]
fn close_worktree(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_worktree") { return; }
    let mut it = Closer::new(cx);
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.run("pane.move", json!({"pane":"w1:p3","to":"box/w1"}), false);
    it.ended();
    let told = it.look(|this| this.closing_told(&["w2".into()]).unwrap());
    assert_eq!((&told["named"], &told["stays"]), (&json!(["t4"]), &json!(["id-box/t1"])));
    assert!(told["says"][1].as_str().unwrap().starts_with("These run on: "), "{told}");
    // Another window put one more in: nothing ends, and it says so.
    it.run("tab.new", json!({"space":"w2","focus":false}), false);
    let refused = it.look(|this| this.close_for_worktree(&["w2".into()], &told, true));
    assert!(refused.unwrap_err().starts_with("Nothing was removed") && it.ended().is_empty());
    let told = it.look(|this| this.closing_told(&["w2".into()]).unwrap());
    let waits = it.view.update_in(it.cx, |this, window, cx| { let ends = this.close_for_worktree(&["w2".into()], &told, true).unwrap(); this.sync(window, cx); this.flush_documents(false, window, cx); ends });
    it.cx.run_until_parked();
    assert_eq!((waits, it.ended()), (vec!["t4".to_owned(), "t20".into()], vec!["t20".to_owned(), "t4".into()]));
    assert!(it.seen().contains(&"box/w1:t1: box/t1".to_owned()), "it is in its own tab again: {:?}", it.seen());
}

#[test]
fn a_space_that_closes_sends_what_it_only_shows_back_and_names_what_is_seen_elsewhere() {
    in_own_process("close_hosts");
}

#[gpui::test]
fn close_hosts(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_hosts") { return; }
    let mut it = Closer::new(cx);
    // Alone on this computer, with a program of box in it, and one of its own in a tab of box.
    it.run("pane.move", json!({"pane":"w1:p3","to":"box/w1:p1"}), false);
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w1:p1"}), false);
    it.ended();
    it.run("space.close", json!({"id":"w1"}), true);
    let question = it.asked().unwrap();
    assert_eq!(groups_in(&question), lists(&["t1", "t2", "t3"], &["zeta/t1"]));
    assert_eq!((&question["about"]["t3"]["place"], &question["about"]["t1"]["place"], &question["about"]["zeta/t1"]["machine"]), (&json!("there"), &json!(null), &json!("zeta")), "{question}");
    it.yes(&question);
    assert_eq!((it.ended(), it.asked()), (["t1", "t2", "t3"].map(str::to_owned).to_vec(), None));
    assert_eq!(it.seen(), ["w2:t1: t4", "zeta/w1:t1: zeta/t1", "box/w1:t1: box/t1"]);

    // A script hears what it could not see.
    it.run("pane.move", json!({"pane":"w2:p1","to":"box/w1:p1"}), false);
    let answer = it.run("space.close", json!({"id":"w2","confirmed":true}), false);
    assert_eq!(answer, json!({"ok":true,"ended_elsewhere":["t4"]}));
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"box/w1:p1"}), false);
    assert_eq!(it.run("space.close", json!({"id":"box/w1","confirmed":true}), false), json!({"ok":true,"runs_on":["zeta/t1"]}));
    assert_eq!(it.ended(), ["id-box/t1", "t4"]);
}

#[test]
fn a_tab_that_keeps_its_agents_asks_again_when_something_else_would_end() {
    in_own_process("close_keep_named");
}

#[gpui::test]
fn close_keep_named(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_keep_named") { return; }
    let mut it = Closer::new(cx);
    it.shell("box/t1");
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.ended();
    it.run("tab.close", json!({"id":"w2:t1","keep_agents":true}), true);
    let question = it.asked().unwrap();
    assert_eq!((groups_in(&question), question["detail"].as_str()), (lists(&["box/t1"], &["t4"]), Some("docs \u{2014} 1 pane ends, its agents keep running")));
    // Another shell of a machine comes into the tab before the answer.
    it.shell("zeta/t1");
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w2:p1"}), false);
    it.ended();
    it.yes(&question);
    let again = it.asked().expect("it asks again");
    assert!(again["changed"] == true && groups_in(&again)[0].1.contains(&"zeta/t1".to_owned()), "{again}");
    assert!(it.ended().is_empty());
    // An empty list lets nothing end, for a script too.
    assert!(it.run("tab.close", json!({"id":"w2:t1","keep_agents":true,"confirmed":true,"named":[]}), false)["error"].is_string());
    // One whose record is not known can be an agent: it is kept.
    it.look(|this| { this.live.remove("zeta/t1"); });
    it.yes(&again);
    let last = it.asked().expect("it ends less than it said");
    assert_eq!(groups_in(&last)[0].1, ["box/t1"]);
    it.yes(&last);
    assert_eq!((it.ended(), it.asked()), (vec!["id-box/t1".to_owned()], None));
}

#[test]
fn a_list_that_is_none_is_an_error_and_no_way_to_end_all() {
    in_own_process("close_named_wrong");
}

#[gpui::test]
fn close_named_wrong(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_named_wrong") { return; }
    let mut it = Closer::new(cx);
    for (name, target) in [("space.close", json!({"id":"w1"})), ("tab.close", json!({"id":"w1:t1"})), ("pane.close", json!({"pane":"w1:p1"})), ("terminal.kill", json!({"terminal":"t1"})), ("worktree.remove", json!({"space":"w1"}))] {
        for key in ["named", "stays"] { for wrong in [json!("t1"), json!({"t1":true}), json!(["t1", 2])] {
            let mut args = target.clone();
            (args["confirmed"], args[key]) = (true.into(), wrong);
            let answer = it.run(name, args.clone(), false);
            assert!(answer["error"].as_str().is_some_and(|why| why.contains(key)), "{name} {args}: {answer}");
        } }
    }
    assert!(it.ended().is_empty());
}

#[test]
fn the_last_tab_that_is_seen_of_a_joined_space_asks_first() {
    in_own_process("close_last_seen");
}

#[gpui::test]
fn close_last_seen(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_last_seen") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w2","with":"box/w1"}), false);
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.ended();
    it.run("tab.close", json!({"id":"w2:t1"}), true);
    let question = it.asked().expect("nothing of the space is left then");
    assert_eq!(groups_in(&question), lists(&["t4", "box/t1"], &[]));
    assert!(it.ended().is_empty());
    it.yes(&question);
    assert_eq!((it.ended(), it.asked()), (vec!["id-box/t1".to_owned(), "t4".into()], None));
}

#[test]
fn a_question_is_asked_again_when_a_machine_went_or_came_back() {
    in_own_process("close_line_changes");
}

#[gpui::test]
fn close_line_changes(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_line_changes") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w2","with":"box/w1"}), false);
    it.run("space.close", json!({"id":"w2","all":true}), true);
    let question = it.asked().unwrap();
    it.ended();
    it.look(|this| set_line(this, "box", false));
    it.yes(&question);
    let again = it.asked().expect("it asks again");
    assert_eq!((again["changed"].as_bool(), groups_in(&again)), (Some(true), lists(&["t4"], &["box/t1"])));
    // Back before the answer: it would end what the question said runs on.
    it.look(|this| set_line(this, "box", true));
    it.yes(&again);
    let last = it.asked().expect("it asks again");
    assert_eq!(groups_in(&last), lists(&["t4", "box/t1"], &[]));
    assert!(it.ended().is_empty());

    // A tab with a program of a machine that is away: it says that this one runs on, and only its place goes.
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w1:p3"}), false);
    it.ended();
    it.look(|this| set_line(this, "zeta", false));
    it.run("tab.close", json!({"id":"w1:t2"}), true);
    let question = it.asked().unwrap();
    assert_eq!(groups_in(&question), lists(&["t3"], &["zeta/t1"]));
    it.yes(&question);
    assert_eq!((it.ended(), it.asked()), (vec!["t3".to_owned()], None));
    // And what was not read since the start, with nothing remembered of it, nobody can name: nothing closes.
    it.look(|this| set_line(this, "zeta", true));
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w1:p1"}), false);
    it.ended();
    it.look(|this| {
        use super::closing::Closes;
        set_line(this, "zeta", false);
        this.documents.get_mut("zeta").unwrap().known = false;
        for what in [Closes::Tab { id: "w1:t1".into(), keep: false }, Closes::Parts(vec!["w1".into()])] {
            assert!(this.closing(&what).err().is_some_and(|why| why.contains("Nothing was closed") && why.contains("zeta")));
        }
        assert!(this.closing(&Closes::Tab { id: "w2:t1".into(), keep: false }).is_ok());
    });
}

#[test]
fn a_person_who_was_not_asked_hears_what_runs_on_by_machine() {
    in_own_process("close_runs_on");
}

#[gpui::test]
fn close_runs_on(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_runs_on") { return; }
    let mut it = Closer::new(cx);
    for pane in ["box/w1:p1", "zeta/w1:p1"] { it.run("pane.move", json!({"pane":pane,"to":"w1:p3"}), false); }
    it.look(|this| for machine in ["box", "zeta"] { set_line(this, machine, false); });
    it.run("tab.close", json!({"id":"w1:t2","confirmed":true}), true);
    let notices = it.look(|this| this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).map(|o| o.instance.as_ref().unwrap().props["body"].as_str().unwrap().to_owned()).collect::<Vec<_>>());
    assert_eq!(notices.iter().map(|body| body.split(' ').next().unwrap()).collect::<Vec<_>>(), ["box", "zeta"], "{notices:?}");
}

#[test]
fn a_start_in_a_pane_that_moved_is_counted_where_it_is_now() {
    in_own_process("close_moved_start");
}

#[gpui::test]
fn close_moved_start(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_moved_start") { return; }
    let mut it = Closer::new(cx);
    it.look(|this| {
        let begin = apollo_layout::Intent::Begin { op: "slow".into(), content: Box::new(apollo_layout::Pane::default()), to: super::AppWindow::beside("w1:p3", crate::layout::Axis::Row, 0.5), by: this.writer(), now_ms: this.time(None) };
        this.share(None, begin).unwrap();
    });
    it.run("pane.move", json!({"pane":"w1:p3","to":"w2"}), false);
    it.ended();
    it.run("space.close", json!({"id":"w2"}), true);
    let question = it.asked().unwrap();
    assert_eq!((&question["starts"], &question["command"]["args"]["named"]), (&json!(1), &json!(["t4", "t3", "slow"])));
    let answer = it.yes(&question);
    assert!(answer["error"].is_null(), "{answer}");
    assert_eq!((it.ended(), it.asked()), (vec!["t3".to_owned(), "t4".into()], None));
}

#[test]
fn two_closes_that_others_changed_are_both_asked_again() {
    in_own_process("close_two_changed");
}

#[gpui::test]
fn close_two_changed(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_two_changed") { return; }
    let mut it = Closer::new(cx);
    let questions: Vec<_> = ["w1", "w2"].map(|id| { it.run("space.close", json!({"id":id}), true); it.asked().unwrap() }).into();
    let key = (String::new(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let theirs = ["w1", "w2"].into_iter().fold(apollo_layout::Layout::read(value).unwrap(), |layout, space| {
        let to = apollo_layout::Spot::NewTab { workspace: space.into(), name: None, automatic: false, asked_for: None, at: None };
        layout.apply(&apollo_layout::Intent::Adopt { terminal: format!("theirs-{space}"), content: Box::new(apollo_layout::Pane::new(format!("theirs-{space}"))), to }).unwrap().layout
    });
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    it.ended();
    ANSWERS.lock().unwrap().push("conflict");
    it.view.update_in(it.cx, |this, window, cx| for question in &questions {
        let command = &question["command"];
        this.run_as(command["name"].as_str().unwrap(), command["args"].clone(), true, window, cx);
    });
    it.cx.run_until_parked();
    assert!(it.ended().is_empty());
    let mut again: Vec<_> = std::iter::from_fn(|| it.asked()).map(|question| question["command"]["args"]["id"].as_str().unwrap().to_owned()).collect();
    again.sort();
    assert_eq!(again, ["w1", "w2"]);
}

#[test]
fn what_is_only_remembered_or_away_gives_no_name_no_time_and_no_join() {
    in_own_process("join_fresh");
}

#[gpui::test]
fn join_fresh(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("join_fresh") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    let was = it.look(|this| group_in(this, "", "w1").unwrap());
    // The file from before the start has the same name, given much later.
    it.look(|this| {
        let newer = apollo_layout::Group { named_ms: was.named_ms + 500_000, ..was.clone() };
        let layout = this.documents["box"].shared.layout().apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(newer) }).unwrap().layout;
        let slot = this.documents.get_mut("box").unwrap();
        (slot.available, slot.connected, slot.known, slot.seen) = (false, false, false, Some(layout));
        this.agree_on_names();
        assert_eq!(group_in(this, "", "w1").unwrap(), was);
    });
    let answer = it.run("space.join", json!({"id":"w1","with":"zeta/w1"}), false);
    assert!(answer["error"].is_string(), "a part of it is away: {answer}");
    assert_eq!(it.look(|this| group_in(this, "zeta", "w1")), None);

    // An older client renames the part here: that counts for all parts that are there, whatever time was saved.
    it.look(|this| set_line(this, "box", true));
    it.look(|this| this.documents.get_mut("box").unwrap().seen = None);
    it.run("space.join", json!({"id":"w1","with":"zeta/w1"}), false);
    it.look(|this| {
        let was = group_in(this, "", "w1").unwrap();
        let newer = apollo_layout::Group { name: Some("Market".into()), named_ms: was.named_ms + 500_000, ..was };
        let layout = this.documents["box"].shared.layout().apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(newer) }).unwrap().layout;
        let slot = this.documents.get_mut("box").unwrap();
        (slot.available, slot.connected, slot.known, slot.seen) = (false, false, false, Some(layout));
        this.share(None, apollo_layout::Intent::Rename { what: apollo_layout::What::Workspace("w1".into()), name: Some("Store".into()) }).unwrap();
        this.agree_on_names();
        for machine in ["", "zeta"] { assert_eq!(group_in(this, machine, "w1").unwrap().name.as_deref(), Some("Store"), "{machine}"); }
    });
}

#[test]
fn a_join_that_another_window_overtook_goes_no_further() {
    in_own_process("join_overtaken");
}

#[gpui::test]
fn join_overtaken(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("join_overtaken") { return; }
    let mut it = Closer::new(cx);
    // w1 and the part on box are one. Another window takes w1 out while it is joined with zeta.
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    let key = (String::new(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let theirs = apollo_layout::Layout::read(value).unwrap().apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: None }).unwrap().layout;
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    ANSWERS.lock().unwrap().push("conflict");
    let (reply, hears) = std::sync::mpsc::channel();
    it.view.update_in(it.cx, |this, window, cx| this.run_command("space.join", json!({"id":"w1","with":"zeta/w1"}), false, &mut Some(reply), window, cx));
    it.cx.run_until_parked();
    let answer = hears.try_recv().unwrap();
    assert!(answer["error"].as_str().is_some_and(|why| why.starts_with("They are not joined")), "{answer}");
    assert_eq!(it.look(|this| (group_in(this, "", "w1"), group_in(this, "zeta", "w1"))), (None, None));
}

#[test]
fn a_pane_of_a_machine_that_is_away_says_so_when_it_is_moved_or_renamed() {
    in_own_process("away_pane");
}

#[gpui::test]
fn away_pane(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("away_pane") { return; }
    let mut it = Closer::new(cx);
    let pane = it.run("pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}), false)["pane"].as_str().unwrap().to_owned();
    it.look(|this| {
        // After a start: its layout is only remembered.
        let slot = this.documents.get_mut("box").unwrap();
        let seen = slot.shared.layout().clone();
        (slot.available, slot.connected, slot.known, slot.seen, slot.shared) = (false, false, false, Some(seen), Default::default());
        this.show_layouts(Some("box"));
        let why = this.why_not_move(&pane, Some("zeta")).unwrap();
        assert!(why.contains("box is away"), "{why}");
    });
    let answer = it.run("pane.rename", json!({"pane":pane,"name":"Orders API"}), false);
    assert!(answer["error"].is_string(), "{answer}");
    assert_eq!(it.look(|this| this.model.tab_of(&pane).unwrap().root.find(&pane).unwrap().title.clone()), None);
}

#[test]
fn a_command_over_a_program_of_another_machine_gets_the_ids_of_its_own_place() {
    in_own_process("told_at_home");
}

#[gpui::test]
fn told_at_home(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("told_at_home") { return; }
    let mut it = Closer::new(cx);
    let pane = it.run("pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}), false)["pane"].clone();
    it.run("pane.focus", json!({"pane":pane}), true);
    let env = it.look(|this| this.told("/srv", Some("box")));
    assert_eq!(env, json!({"APOLLO_ACTIVE_WORKSPACE_ID":"w1","APOLLO_ACTIVE_TAB_ID":"w1:t1","APOLLO_ACTIVE_TERMINAL_ID":"t1","APOLLO_ACTIVE_PANE_ID":"w1:p1","APOLLO_ACTIVE_PANE_CWD":"/srv"}));
}

#[test]
fn a_space_by_its_number_is_the_whole_one_and_a_kept_helper_goes_to_the_part_of_its_starter() {
    in_own_process("whole_by_number");
}

#[gpui::test]
fn whole_by_number(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("whole_by_number") { return; }
    let mut it = Closer::new(cx);
    // Another space of box stands before the one that is joined.
    it.run("space.new", json!({"machine":"box","name":"first","focus":false}), false);
    it.run("space.move", json!({"id":"box/w1","index":9}), false);
    it.run("space.join", json!({"id":"w2","with":"box/w1"}), false);
    // All that w2 has here is seen in a tab of w1; its part on box still has one.
    it.run("pane.move", json!({"pane":"w2:p1","to":"zeta/w1:p1"}), false);
    let at = it.look(|this| this.model.whole_spaces().iter().position(|space| this.model.parts(&space.id).iter().any(|part| part.id == "box/w1")).unwrap() + 1);
    it.run("space.select", json!({"index":at}), true);
    assert_eq!(it.look(|this| this.model.active.clone()).as_deref(), Some("box/w1"));

    // The agent of box is seen in a tab here, and its helper there gets a tab.
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w1:p3"}), false);
    it.look(|this| { this.live.insert("box/t9".into(), json!({"address":"box/t9","state":"live","parent":"box/t1","die_with_parent":true,"labels":{}})); });
    let kept = it.run("terminal.keep", json!({"terminal":"box/t9"}), false);
    it.cx.run_until_parked();
    let space = it.look(|this| this.model.pane_of("box/t9").and_then(|pane| this.model.space_of(&pane)).map(|space| space.id.clone()));
    assert_eq!(space.as_deref(), Some("box/w1"), "{kept}");
}
