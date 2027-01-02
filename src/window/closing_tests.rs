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
            this.live.insert(address.into(), serde_json::json!({"address":address,"state":"live","labels":{},"foreground":{"pid":1,"argv":["zsh"]}}));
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
    let (agent, record) = it.look(|this| (this.model.agents["box/t1"].clone(), this.live["box/t1"].clone()));
    // Both have a space w1 with a program t1. They swap their names before the answer.
    it.listed(json!([{"id":"id-zeta","name":"box","state":"connected"},{"id":"id-box","name":"zeta","state":"connected"}]));
    // Its core says the same of it as before.
    it.look(|this| { this.model.agents.insert("zeta/t1".into(), agent); this.live.insert("zeta/t1".into(), record); });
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
    let told = it.look(|this| this.closing_told(&["w2".into()], "/w2").unwrap());
    assert_eq!(told["named"], json!(["t4"]));
    assert!(told["says"][1].as_str().unwrap().starts_with("These run on: "), "{told}");
    // Another window put one more in: nothing ends, and it says so.
    it.run("tab.new", json!({"space":"w2","focus":false}), false);
    let refused = it.look(|this| this.close_for_worktree(&["w2".into()], "/w2", &told, true));
    assert!(refused.err().unwrap().starts_with("Nothing was removed") && it.ended().is_empty());
    let told = it.look(|this| this.closing_told(&["w2".into()], "/w2").unwrap());
    let waits = it.view.update_in(it.cx, |this, window, cx| { let ends = this.close_for_worktree(&["w2".into()], "/w2", &told, true).unwrap().unwrap().ending; this.sync(window, cx); this.flush_documents(false, window, cx); ends });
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
        for (key, wrong) in [("named", json!("t1")), ("named", json!({"t1":true})), ("named", json!(["t1", 2])), ("plan", json!(7)), ("plan", json!(["1"]))] {
            let mut args = target.clone();
            (args["confirmed"], args[key]) = (true.into(), wrong);
            let answer = it.run(name, args.clone(), false);
            assert!(answer["error"].as_str().is_some_and(|why| why.contains(key)), "{name} {args}: {answer}");
        }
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
    // The command says the same as the drag.
    let answer = it.run("pane.move", json!({"pane":pane,"to":"zeta/w1:p1"}), false);
    assert!(answer["error"].as_str().is_some_and(|why| why.contains("box is away")), "{answer}");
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

/// Another window writes this into the layout of a machine.
fn theirs(machine: &str, intent: apollo_layout::Intent) {
    let mut documents = crate::apc::TEST_DOCUMENTS.lock().unwrap();
    let (version, value) = documents.get_mut(&(machine.to_owned(), apollo_layout::DOCUMENT.to_owned())).unwrap();
    (*version, *value) = (*version + 1, serde_json::json!(apollo_layout::Layout::read(value.clone()).unwrap().apply(&intent).unwrap().layout));
}

impl Closer<'_> {
    /// As a script hears it, when it is written.
    fn script(&mut self, name: &str, args: serde_json::Value) -> serde_json::Value {
        let (reply, hears) = std::sync::mpsc::channel();
        let mut reply = Some(reply);
        let said = self.view.update_in(self.cx, |this, window, cx| this.run_command(name, args, false, &mut reply, window, cx));
        let waits = reply.is_none();
        self.cx.run_until_parked();
        if waits { hears.try_recv().unwrap() } else { said }
    }

    /// An agent works in it from now on.
    fn agent(&mut self, address: &str) {
        self.look(|this| {
            this.live.insert(address.into(), serde_json::json!({"address":address,"state":"live","labels":{},"pid":77,"foreground":{"pid":77,"argv":["claude"]}}));
            this.model.agents.insert(address.into(), crate::model::Agent { app: Some("claude-code".into()), word: Some("working".into()), running: true, ..Default::default() });
        });
    }

    /// All is written that the windows had to write.
    fn settle(&mut self) {
        for _ in 0..3 { self.view.update_in(self.cx, |this, window, cx| this.flush_documents(false, window, cx)); self.cx.run_until_parked(); }
        self.look(|this| assert!(this.documents.values().all(|slot| slot.shared.is_saved())));
    }

    /// The titles of all that is open, and the texts of the notices.
    fn told(&mut self) -> String { self.look(|this| this.overlays.iter().filter_map(|o| Some(o.instance.as_ref()?.props.to_string())).collect::<Vec<_>>().join("\n")) }
}

#[test]
fn a_yes_is_for_what_the_question_showed_and_not_for_an_address() {
    in_own_process("close_by_plan");
}

#[gpui::test]
fn close_by_plan(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_by_plan") { return; }
    let mut it = Closer::new(cx);
    it.shell("t1");
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    it.run("space.close", json!({"id":"w1","all":true}), true);
    let question = it.asked().unwrap();
    it.ended();
    // An agent starts in the shell that it listed. Nobody was told of that one.
    it.agent("t1");
    it.yes(&question);
    let again = it.asked().expect("it asks again");
    assert!(again["changed"] == true && again["command"]["args"]["all"] == true && it.ended().is_empty(), "{again}");
    // Its name, when somebody gives it one, and where it is seen.
    it.run("terminal.rename", json!({"terminal":"t1","name":"Orders API"}), false);
    it.look(|this| { let names = this.model.names.entry("t1".into()).or_default(); (names.short, names.given) = ("Orders API".into(), true); });
    it.yes(&again);
    let again = it.asked().expect("it has another name");
    assert_eq!(again["about"]["t1"]["name"], "Orders API");
    it.run("pane.move", json!({"pane":"w1:p2","to":"zeta/w1:p1"}), false);
    it.ended();
    it.yes(&again);
    let again = it.asked().expect("one of them is seen elsewhere");
    assert_eq!(again["about"]["t2"]["place"].as_str().map(|place| place.contains("far")), Some(true), "{again}");
    // An answer that came before, or twice, is for nothing any more.
    it.yes(&question);
    assert!(it.asked().is_some_and(|last| last["changed"] == true) && it.ended().is_empty());
    it.yes(&again);
    assert_eq!((it.ended(), it.asked()), (vec!["id-box/t1".to_owned(), "t1".into(), "t2".into(), "t3".into()], None));
}

#[test]
fn agents_that_are_kept_are_found_when_the_close_is_written() {
    in_own_process("keep_at_the_write");
}

#[gpui::test]
fn keep_at_the_write(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("keep_at_the_write") { return; }
    let mut it = Closer::new(cx);
    it.shell("t2");
    let keep = json!({"id":"w1:t1","keep_agents":true});
    // Something else is still to be written. Before that is done an agent starts in the shell.
    it.view.update_in(it.cx, |this, window, cx| {
        this.shared_too(None, apollo_layout::Intent::Rename { what: apollo_layout::What::Tab("w1:t2".into()), name: Some("other".into()) });
        this.run_as("tab.close", keep.clone(), true, window, cx);
        assert!(this.model.tab("w1:t1").is_some(), "it waits");
    });
    it.agent("t2");
    it.cx.run_until_parked();
    let again = it.asked();
    assert!(it.ended().is_empty(), "no agent ends: {again:?}");
    if let Some(again) = again { assert_eq!(again["command"]["args"]["keep_agents"], true); it.yes(&again); }
    assert!(it.look(|this| this.model.tab("w1:t1").is_none() && this.detached("t1").is_some() && this.detached("t2").is_some()));
    assert!(it.ended().is_empty());
}

#[test]
fn a_close_that_keeps_agents_asks_again_as_such_when_another_window_was_faster() {
    in_own_process("keep_overtaken");
}

#[gpui::test]
fn keep_overtaken(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("keep_overtaken") { return; }
    let mut it = Closer::new(cx);
    it.shell("t2");
    let adopt = |terminal: &str| apollo_layout::Intent::Adopt { terminal: terminal.into(), content: Box::new(apollo_layout::Pane::new(terminal.into())), to: apollo_layout::Spot::Beside { pane: "w1:p2".into(), split: apollo_layout::Split::Right, ratio: 0.5, before: false } };
    it.agent("t30");
    it.settle();
    theirs("", adopt("t30"));
    ANSWERS.lock().unwrap().push("conflict");
    it.run("tab.close", json!({"id":"w1:t1","keep_agents":true}), true);
    // A new agent came into it. It is kept, as the others are.
    if let Some(again) = it.asked() {
        assert!(again["command"]["args"]["keep_agents"] == true && !groups_in(&again).iter().any(|(title, all)| title.starts_with("These end") && all.contains(&"t30".to_owned())), "{again}");
        it.yes(&again);
    }
    assert!(!it.ended().contains(&"t30".to_owned()));
    // A script gets an error, and no dialog opens.
    it.shell("t31");
    it.settle();
    theirs("", apollo_layout::Intent::Adopt { terminal: "t31".into(), content: Box::new(apollo_layout::Pane::new("t31".into())), to: apollo_layout::Spot::NewTab { workspace: "w2".into(), name: None, automatic: false, asked_for: None, at: None } });
    ANSWERS.lock().unwrap().push("conflict");
    let answer = it.script("space.close", json!({"id":"w2","confirmed":true,"named":["t4"]}));
    assert!(answer["error"].as_str().is_some_and(|why| why.contains("another window")), "{answer}");
    assert!(it.asked().is_none() && it.ended().is_empty());
    it.settle();
    // The same as before, in a newer layout: it closes, and it hears that only then.
    theirs("", apollo_layout::Intent::Rename { what: apollo_layout::What::Tab("w1:t2".into()), name: Some("other".into()) });
    ANSWERS.lock().unwrap().push("conflict");
    assert_eq!(it.script("space.close", json!({"id":"w2","confirmed":true})), json!({"ok":true}));
    assert_eq!(it.ended(), ["t31", "t4"]);
}

#[test]
fn a_tab_keeps_its_agents_only_when_nothing_in_it_is_just_starting() {
    in_own_process("keep_while_starting");
}

#[gpui::test]
fn keep_while_starting(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("keep_while_starting") { return; }
    let mut it = Closer::new(cx);
    it.shell("t2");
    it.view.update_in(it.cx, |this, window, cx| {
        this.run_as("pane.split", json!({"pane":"w1:p2","direction":"right","argv":["claude"]}), false, window, cx);
        let answer = this.run_as("tab.close", json!({"id":"w1:t1","keep_agents":true}), false, window, cx);
        assert!(answer["error"].as_str().is_some_and(|why| why.contains("just starting")), "{answer}");
    });
    it.cx.run_until_parked();
    assert!(it.ended().is_empty() && it.look(|this| this.model.tab("w1:t1").is_some()));
}

#[test]
fn the_last_tab_names_the_program_of_another_machine_that_is_all_it_shows() {
    in_own_process("close_last_foreign");
}

#[gpui::test]
fn close_last_foreign(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_last_foreign") { return; }
    let mut it = Closer::new(cx);
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.run("pane.close", json!({"pane":"w2:p1"}), false);
    it.ended();
    it.run("tab.close", json!({"id":"w2:t1"}), true);
    let question = it.asked().unwrap();
    assert_eq!(groups_in(&question), lists(&["box/t1"], &[]), "{question}");
    let answer = it.yes(&question);
    assert_eq!((answer, it.ended()), (json!({"ok":true}), vec!["id-box/t1".to_owned()]));
    assert!(!it.told().contains("did not close"), "{}", it.told());
    // The card of one machine of a joined space says each by its name, too.
    it.run("space.join", json!({"id":"w1","with":"zeta/w1"}), false);
    it.run("space.close", json!({"id":"zeta/w1"}), true);
    assert_eq!(groups_in(&it.asked().unwrap()), lists(&["zeta/t1"], &[]));
}

#[test]
fn a_program_of_a_machine_that_nobody_here_knows_is_said_to_run_on() {
    in_own_process("close_nameless");
}

#[gpui::test]
fn close_nameless(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_nameless") { return; }
    let mut it = Closer::new(cx);
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    // With a second tab, the first one closes as a tab and not as its space.
    it.run("tab.new", json!({"space":"w2","focus":false}), false);
    let pane = it.look(|this| { let pane = this.model.pane_of("box/t1").unwrap(); this.documents.remove("box"); this.machine_names.remove("id-box"); this.model.machines.retain(|name| name != "box"); this.show_layouts(None); pane });
    it.ended();
    for (command, args) in [("pane.close", json!({"pane":pane})), ("tab.close", json!({"id":"w2:t1"})), ("space.close", json!({"id":"w2"}))] {
        it.run(command, args, true);
        let question = it.asked().unwrap_or_else(|| panic!("{command} asks"));
        let on = groups_in(&question).into_iter().find(|(title, _)| title == "These run on").unwrap_or_else(|| panic!("{command}: {question}")).1;
        assert_eq!((on.len(), question["about"][&on[0]]["name"].as_str()), (1, Some("A program of a machine that is not in your list")), "{command}: {question}");
    }
    assert!(it.ended().is_empty());
}

#[test]
fn a_join_whose_answer_was_lost_goes_on_only_when_it_still_holds() {
    in_own_process("join_lost_then_left");
}

#[gpui::test]
fn join_lost_then_left(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("join_lost_then_left") { return; }
    let mut it = Closer::new(cx);
    // Its write got there, the answer did not, and then somebody took w1 out.
    ANSWERS.lock().unwrap().push("left");
    let (reply, hears) = std::sync::mpsc::channel();
    it.view.update_in(it.cx, |this, window, cx| this.run_command("space.join", json!({"id":"w1","with":"zeta/w1"}), false, &mut Some(reply), window, cx));
    it.cx.run_until_parked();
    for _ in 0..3 {
        it.view.update_in(it.cx, |this, window, cx| { for slot in this.documents.values_mut() { (slot.dirty, slot.connected) = (true, true); } this.flush_documents(false, window, cx); });
        it.cx.run_until_parked();
    }
    let answer = hears.try_recv().unwrap();
    assert!(answer["error"].as_str().is_some_and(|why| why.starts_with("They are not joined")), "{answer}");
    assert_eq!(it.look(|this| (group_in(this, "", "w1"), group_in(this, "zeta", "w1"))), (None, None));
}

#[test]
fn a_join_that_failed_is_not_done_later() {
    in_own_process("join_given_up");
}

#[gpui::test]
fn join_given_up(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("join_given_up") { return; }
    let mut it = Closer::new(cx);
    it.run("space.rename", json!({"id":"box/w1","name":"over there"}), false);
    let (reply, hears) = std::sync::mpsc::channel();
    it.view.update_in(it.cx, |this, window, cx| {
        this.run_command("space.join", json!({"id":"w1","with":"box/w1"}), false, &mut Some(reply), window, cx);
        // The line to box goes before its turn comes, as it does when a write on it finds nobody.
        this.documents.get_mut("box").unwrap().connected = false;
    });
    it.cx.run_until_parked();
    it.look(|this| this.documents.get_mut("box").unwrap().shared.give_up("box is away"));
    it.cx.run_until_parked();
    let answer = hears.try_recv().unwrap();
    assert!(answer["error"].as_str().is_some_and(|why| why.contains("box is away")), "{answer}");
    it.view.update_in(it.cx, |this, window, cx| { set_line(this, "box", true); this.flush_documents(true, window, cx); });
    it.cx.run_until_parked();
    assert_eq!(it.look(|this| group_in(this, "box", "w1")), None);
}

#[test]
fn a_join_says_which_part_did_not_come_along() {
    in_own_process("join_in_part");
    in_own_process("join_without_one_that_left");
}

#[gpui::test]
fn join_in_part(cx: &mut gpui::TestAppContext) {
    if !running_alone("join_in_part") { return; }
    let answer = join_with_a_third(cx, "invalid_params");
    assert!(answer["ok"] == true && answer["not_joined"][0]["space"] == "far/w1" && answer["not_joined"][0]["why"].is_string(), "{answer}");
}

#[gpui::test]
fn join_without_one_that_left(cx: &mut gpui::TestAppContext) {
    if !running_alone("join_without_one_that_left") { return; }
    assert_eq!(join_with_a_third(cx, "conflict"), serde_json::json!({"ok":true}));
}

/// box and far are one. box is joined with this computer, and far, which comes along, gets this answer. With "conflict" it was taken out.
fn join_with_a_third(cx: &mut gpui::TestAppContext, why: &'static str) -> serde_json::Value {
    use serde_json::json;
    let mut it = Closer::new(cx);
    it.look(|this| {
        this.documents.entry("far".into()).or_default().available = true;
        this.model.add_space("far/w1", "far", "/srv", crate::model::Tab::new("far/w1:t1", "", "far/w1:p1", "far/t1"));
        this.model.space_mut("far/w1").unwrap().machine = Some("far".into());
        this.model.machines.push("far".into());
        this.machine_names.insert("id-far".into(), "far".into());
    });
    it.run("space.rename", json!({"id":"far/w1","name":"far"}), false);
    it.look(|this| { let slot = this.documents.get_mut("far").unwrap(); (slot.seeded, slot.known, slot.connected) = (false, true, true); });
    assert_eq!(it.script("space.join", json!({"id":"box/w1","with":"far/w1"})), json!({"ok":true}));
    if why == "conflict" { theirs("id-far", apollo_layout::Intent::Group { workspace: "w1".into(), group: None }); }
    // Both that were named get there.
    ANSWERS.lock().unwrap().extend([why, "yes", "yes"]);
    let (reply, hears) = std::sync::mpsc::channel();
    it.view.update_in(it.cx, |this, window, cx| this.run_command("space.join", json!({"id":"w1","with":"box/w1"}), false, &mut Some(reply), window, cx));
    it.cx.run_until_parked();
    hears.try_recv().unwrap()
}

#[test]
fn a_name_for_one_space_is_not_given_to_those_that_it_was_joined_with_meanwhile() {
    in_own_process("rename_overtaken");
}

#[gpui::test]
fn rename_overtaken(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("rename_overtaken") { return; }
    let mut it = Closer::new(cx);
    let group = apollo_layout::Group { id: "g-00000000000000aa".into(), name: Some("Market".into()), named_ms: 5, extra: Default::default() };
    it.run("space.rename", json!({"id":"zeta/w1","name":"far away"}), false);
    it.settle();
    for machine in ["", "id-zeta"] { theirs(machine, apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(group.clone()) }); }
    ANSWERS.lock().unwrap().push("conflict");
    it.run("space.rename", json!({"id":"w1","name":"Mine"}), true);
    it.view.update_in(it.cx, |this, window, cx| this.flush_documents(true, window, cx));
    it.cx.run_until_parked();
    let names = it.look(|this| ["", "zeta"].map(|machine| this.documents[machine].shared.layout().workspaces.iter().find(|space| space.id == "w1").unwrap().name.clone().unwrap_or_default()));
    assert_eq!(names, ["Market", "Market"]);
    assert!(it.told().contains("Not renamed"), "{}", it.told());
}

#[test]
fn a_new_part_needs_a_space_that_was_just_read() {
    in_own_process("new_part_is_fresh");
}

#[gpui::test]
fn new_part_is_fresh(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("new_part_is_fresh") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    // box is away: nobody knows whether its part is still in there.
    it.look(|this| set_line(this, "box", false));
    let answer = it.run("tab.new", json!({"space":"box/w1","machine":"zeta","focus":false}), false);
    assert!(answer["error"].is_string() && it.look(|this| this.documents["zeta"].shared.layout().workspaces.len()) == 1, "{answer}");
    // A name that only it has, and that is newer, is shown, and is not written.
    it.look(|this| {
        let slot = this.documents.get_mut("box").unwrap();
        let mut group = slot.shared.layout().workspaces[0].group().unwrap();
        (group.name, group.named_ms) = (Some("Remembered".into()), group.named_ms + 1000);
        let seen = slot.shared.layout().apply(&apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(group) }).unwrap().layout;
        slot.seen = Some(seen);
        this.show_layouts(None);
        this.show_layouts(Some("box"));
        this.one_name_for_all_parts();
        assert_eq!(this.model.space("w1").unwrap().name, "Remembered");
        assert_eq!(this.fresh_name("w1").as_deref(), Some("storefront"));
    });
}

#[test]
fn a_new_part_waits_for_the_mark_of_its_space_and_stops_when_that_became_another() {
    in_own_process("new_part_overtaken");
}

#[gpui::test]
fn new_part_overtaken(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("new_part_overtaken") { return; }
    let mut it = Closer::new(cx);
    let group = apollo_layout::Group { id: "g-00000000000000aa".into(), name: Some("Market".into()), named_ms: 5, extra: Default::default() };
    theirs("", apollo_layout::Intent::Group { workspace: "w1".into(), group: Some(group) });
    ANSWERS.lock().unwrap().push("conflict");
    let answer = it.script("tab.new", json!({"space":"w1","machine":"zeta","focus":false}));
    assert_eq!(it.look(|this| this.documents["zeta"].shared.layout().workspaces.len()), 1);
    assert!(it.requests.try_iter().all(|(method, _)| method != "terminal.run"));
    assert!(answer["error"].as_str().is_some_and(|why| why.starts_with("cannot start")), "{answer}");
    // And without that it starts there, once the mark is written.
    it.run("tab.new", json!({"space":"w2","machine":"zeta","focus":false}), false);
    let marks = it.look(|this| (group_in(this, "", "w2").map(|g| g.id), this.documents["zeta"].shared.layout().workspaces[1].group().map(|g| g.id)));
    assert!(marks.0.is_some() && marks.0 == marks.1, "{marks:?}");
}

#[test]
fn a_question_that_only_has_the_word_stays_open_when_a_machine_gets_another_name() {
    in_own_process("other_dialogs_stay");
}

#[gpui::test]
fn other_dialogs_stay(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("other_dialogs_stay") { return; }
    let mut it = Closer::new(cx);
    it.view.update_in(it.cx, |this, window, cx| {
        for (id, props) in [("a", json!({"title":"Rename space","label":"box","value":"box/of things","command":{"name":"space.rename","args":{"id":"w1","name":"box"}}})), ("b", json!({"title":"Close?","command":{"name":"space.close","args":{"id":"box/w1"}}}))] {
            this.open_overlay(id.into(), json!({"mod":"confirm","kind":"dialog","props":props}), window, cx);
        }
        this.close_about(&["box".into(), "name".into(), "args".into()], window, cx);
        let open: Vec<_> = this.overlays.iter().filter(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| o.id.clone()).collect();
        assert_eq!(open, ["a"]);
    });
}

#[test]
fn a_worktree_closes_only_on_the_machine_that_was_checked() {
    in_own_process("worktree_bound");
}

#[gpui::test]
fn worktree_bound(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("worktree_bound") { return; }
    let mut it = Closer::new(cx);
    let told = it.look(|this| this.closing_told(&["box/w1".into()], "id-box//srv").unwrap());
    // No space there any more, or another worktree: the plan is not for that.
    for (parts, at) in [(vec![], "id-box//srv"), (vec!["box/w1".to_owned()], "//srv"), (vec!["zeta/w1".to_owned()], "id-box//srv")] {
        assert!(it.look(|this| this.close_for_worktree(&parts, at, &told, true)).is_err(), "{parts:?} {at}");
    }
    // Its machine is gone from the list: a folder of that name here is another one.
    it.listed(json!([{"id":"id-zeta","name":"zeta","state":"connected"}]));
    let answer = it.run("worktree.remove", json!({"space":"id-box/w1","folder":"/srv","path":"/srv","confirmed":true,"named":told["named"],"plan":told["plan"]}), true);
    assert!(answer["error"].is_string(), "{answer}");
    let answer = it.run("worktree.remove", json!({"space":"box/w1","folder":"/srv","path":"/srv","confirmed":true}), false);
    assert!(answer["error"].as_str().is_some_and(|why| why.contains("box")), "{answer}");
    assert!(it.ended().is_empty());
}

#[test]
fn a_worktree_that_goes_says_what_runs_on() {
    in_own_process("worktree_says_what_stays");
}

#[gpui::test]
fn worktree_says_what_stays(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("worktree_says_what_stays") { return; }
    let root = crate::test_tmp().join(format!("apollo-worktree-says-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("shop")).unwrap();
    #[cfg(not(windows))]
    let root = root.canonicalize().unwrap();
    let tree = root.join("one").to_str().unwrap().replace('\\', "/");
    for args in [&["init", "-q", "--initial-branch=main"][..], &["commit", "-q", "--allow-empty", "-m", "first"], &["worktree", "add", "-q", "-b", "one", &tree]] {
        let done = std::process::Command::new("git").current_dir(root.join("shop")).args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    }
    let mut it = Closer::new(cx);
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.settle();
    it.ended();
    it.look(|this| { this.cwds.insert("t4".into(), tree.clone()); this.live.remove("t4"); });
    let (reply, hears) = async_channel::bounded(1);
    let args = json!({"space":"w2","folder":tree,"path":tree,"confirmed":true});
    it.view.update_in(it.cx, |this, window, cx| this.handle(super::Request::Ask { name: "worktree.remove".into(), args, reply }, window, cx));
    for _ in 0..8 { it.cx.run_until_parked(); it.cx.executor().advance_clock(std::time::Duration::from_millis(50)); }
    let answer = hears.try_recv().unwrap();
    assert!(answer["error"].is_null() && answer["runs_on"] == json!(["box/t1"]), "{answer}");
    assert!(!root.join("one").exists() && it.ended() == ["t4"]);
    std::fs::remove_dir_all(&root).unwrap();
}

#[test]
fn a_question_compares_the_name_that_it_shows_and_the_kind_of_agent() {
    in_own_process("close_same_identity");
}

#[gpui::test]
fn close_same_identity(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_same_identity") { return; }
    let mut it = Closer::new(cx);
    it.agent("t4");
    for (what, other) in [("its name", json!({"agent_name":"Orders API"})), ("its kind", json!({"report":{"app":"mine"},"status":"working"})), ("another kind", json!({"report":{"app":"yours"},"status":"working"}))] {
        it.run("space.close", json!({"id":"w2"}), true);
        let question = it.asked().unwrap();
        it.look(|this| for (key, value) in other.as_object().unwrap() { this.live.get_mut("t4").unwrap()[key] = value.clone(); });
        it.yes(&question);
        assert!(it.asked().is_some_and(|again| again["changed"] == true) && it.ended().is_empty(), "{what}");
    }
    // Another command in a shell is no other program.
    it.shell("t4");
    it.run("space.close", json!({"id":"w2"}), true);
    let question = it.asked().unwrap();
    it.look(|this| this.live.get_mut("t4").unwrap()["foreground"]["argv"] = json!(["vim"]));
    it.yes(&question);
    assert_eq!((it.asked(), it.ended()), (None, vec!["t4".to_owned()]));
}

#[test]
fn a_shell_on_another_machine_is_asked_for_agents_when_the_close_is_written() {
    in_own_process("keep_asks_the_owner");
}

#[gpui::test]
fn keep_asks_the_owner(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("keep_asks_the_owner") { return; }
    let mut it = Closer::new(cx);
    it.shell("box/t1");
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w1:p1"}), false);
    it.settle();
    it.ended();
    // This window still has it as a shell. Its machine knows better.
    RECORDS.lock().unwrap().push(("id-box/t1", "claude"));
    let answer = it.script("tab.close", json!({"id":"w1:t1","keep_agents":true}));
    it.settle();
    assert!(it.ended().is_empty());
    assert!(answer["runs_on"].as_array().is_some_and(|all| all.contains(&json!("box/t1"))), "{answer}");
    assert!(it.seen().contains(&"box/w1:t1: box/t1".to_owned()), "{:?}", it.seen());
    RECORDS.lock().unwrap().clear();
    // Another window gives it a name meanwhile. It is not asked about by itself, where no agent would be kept.
    it.run("tab.new", json!({"space":"w2","focus":false}), false);
    it.shell("box/t1");
    it.run("pane.move", json!({"pane":"box/w1:p1","to":"w2:p1"}), false);
    it.settle();
    ANSWERS.lock().unwrap().extend(["conflict", "conflict"]);
    it.view.update_in(it.cx, |this, window, cx| {
        this.run_as("tab.close", json!({"id":"w2:t1","keep_agents":true}), true, window, cx);
        this.live.get_mut("box/t1").unwrap()["agent_name"] = json!("Build");
    });
    it.cx.run_until_parked();
    it.settle();
    assert!(it.ended().is_empty() && it.asked().is_none(), "{:?}", it.seen());
    assert!(it.told().contains("Build runs on"), "{}", it.told());
    // The same for one of this computer, in a tab of its own layout.
    it.shell("t3");
    it.run("pane.split", json!({"pane":"w1:p3","direction":"right"}), false);
    it.settle();
    RECORDS.lock().unwrap().push(("t3", "claude"));
    it.agent("t20");
    it.run("tab.close", json!({"id":"w1:t2","keep_agents":true,"confirmed":true}), true);
    if let Some(again) = it.asked() { it.yes(&again); }
    it.settle();
    assert!(it.ended().is_empty() && it.look(|this| this.detached("t3").is_some()));
}

#[test]
fn a_close_of_a_whole_space_leaves_a_part_that_was_taken_out_meanwhile() {
    in_own_process("close_all_but_left");
}

#[gpui::test]
fn close_all_but_left(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_all_but_left") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    it.run("space.close", json!({"id":"w1","all":true}), true);
    let question = it.asked().unwrap();
    it.settle();
    it.ended();
    theirs("id-box", apollo_layout::Intent::Group { workspace: "w1".into(), group: None });
    // Both are overtaken. That of this computer is as it was, and closes.
    ANSWERS.lock().unwrap().extend(["conflict", "conflict"]);
    it.yes(&question);
    it.settle();
    assert_eq!(it.ended(), ["t1", "t2", "t3"]);
    assert!(it.look(|this| this.model.space("box/w1").is_some()) && it.asked().is_none() && it.told().contains("Not closed"));
}

#[test]
fn a_plan_never_ends_more_than_the_list_beside_it() {
    in_own_process("plan_and_list");
}

#[gpui::test]
fn plan_and_list(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("plan_and_list") { return; }
    let mut it = Closer::new(cx);
    let told = it.look(|this| this.closing_told(&["w2".into()], "//docs").unwrap());
    let none = json!({"plan":told["plan"],"named":[]});
    assert!(it.look(|this| this.close_for_worktree(&["w2".into()], "//docs", &none, false)).is_err());
    it.run("space.close", json!({"id":"w2"}), true);
    let mut args = it.asked().unwrap()["command"]["args"].clone();
    args["named"] = json!([]);
    assert!(it.run("space.close", args, false)["error"].is_string() && it.ended().is_empty());
}

#[test]
fn a_space_that_was_taken_out_gets_its_mark_back_from_no_start() {
    in_own_process("new_part_after_leaving");
}

#[gpui::test]
fn new_part_after_leaving(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("new_part_after_leaving") { return; }
    let mut it = Closer::new(cx);
    it.run("space.join", json!({"id":"w1","with":"box/w1"}), false);
    it.settle();
    theirs("", apollo_layout::Intent::Group { workspace: "w1".into(), group: None });
    ANSWERS.lock().unwrap().push("conflict");
    let (reply, hears) = std::sync::mpsc::channel();
    it.view.update_in(it.cx, |this, window, cx| {
        // Something else is still to be written here.
        this.shared_too(None, apollo_layout::Intent::Rename { what: apollo_layout::What::Tab("w1:t2".into()), name: Some("other".into()) });
        this.run_command("tab.new", json!({"space":"w1","machine":"zeta","focus":false}), false, &mut Some(reply), window, cx);
    });
    it.cx.run_until_parked();
    let answer = hears.try_recv().unwrap();
    assert!(answer["error"].is_string(), "{answer}");
    assert_eq!(it.look(|this| (group_in(this, "", "w1"), this.documents["zeta"].shared.layout().workspaces.len())), (None, 1));
}

#[test]
fn the_dialog_of_a_worktree_knows_the_machine_of_a_space_that_is_gone() {
    in_own_process("worktree_dialog_place");
}

#[gpui::test]
fn worktree_dialog_place(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("worktree_dialog_place") { return; }
    let mut it = Closer::new(cx);
    let args = json!({"space":"box/gone","folder":"/srv"});
    it.run("worktree.remove", args.clone(), true);
    let machine = it.look(|this| this.overlays.iter().find_map(|o| o.instance.as_ref().filter(|i| i.name == "worktree")).unwrap().props["machine"].clone());
    assert_eq!(machine, "box");
    it.run("overlay.close", json!({}), true);
    it.listed(json!([{"id":"id-zeta","name":"zeta","state":"connected"}]));
    assert!(it.run("worktree.remove", args, true)["error"].as_str().is_some_and(|why| why.contains("box")));
    // An id is looked up as one, also when a machine is called like that.
    let gone = "0123456789abcdef0123456789abcdef";
    it.look(|this| { this.machine_names.insert("id-new".into(), gone.into()); this.live.insert(format!("{gone}/t1"), json!({"state":"live"})); });
    assert!(it.run("agent.focus", json!({"terminal":format!("{gone}/t1")}), true)["error"].as_str().is_some_and(|why| why.contains("gone")));
}

#[test]
fn a_helper_of_apollo_tui_loses_only_its_place_and_that_is_no_failure() {
    in_own_process("close_private");
}

#[gpui::test]
fn close_private(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_private") { return; }
    let mut it = Closer::new(cx);
    it.look(|this| for t in ["t2", "t3"] { this.live.get_mut(t).unwrap()["labels"] = json!({"tui.popup":"1"}); });
    for (name, args) in [("pane.close", json!({"pane":"w1:p2"})), ("tab.close", json!({"id":"w1:t2"}))] {
        let answer = it.script(name, args);
        assert!(answer["error"].is_null(), "{name}: {answer}");
    }
    assert_eq!((it.ended(), it.seen()[0].as_str()), (vec![], "w1:t1: t1"));
}
