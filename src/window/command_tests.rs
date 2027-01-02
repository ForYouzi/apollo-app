/// What runs in front of these terminals, as their machine says it when it is asked.
/// What `with_spaces` answers to the next layouts, instead of a yes. "lost": they are written all the same.
/// "left": so too, and then another window takes w1 out of its space.
static RECORDS: std::sync::Mutex<Vec<(&str, &str)>> = std::sync::Mutex::new(Vec::new());
static ANSWERS: std::sync::Mutex<Vec<&str>> = std::sync::Mutex::new(Vec::new());

/// Two spaces here and one on `box`: `w1` has a tab with two panes and a tab with one. What core is
/// asked goes to the receiver.
fn with_spaces<'a>(cx: &'a mut gpui::TestAppContext) -> (gpui::Entity<super::AppWindow>, &'a mut gpui::VisualTestContext, std::sync::mpsc::Receiver<(String, serde_json::Value)>) {
    use crate::model::Tab;
    use serde_json::json;
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let (send, requests) = std::sync::mpsc::channel();
    let mut started = 19;
    let core = crate::apc::with_test_rpc(move |request| {
        let (method, params) = (request["method"].as_str().unwrap().to_owned(), request["params"].clone());
        let _ = send.send((method.clone(), params.clone()));
        if method == "doc.set" && params["name"] == apollo_layout::DOCUMENT && let Some(answer) = ANSWERS.lock().unwrap().pop() && answer != "yes" {
            if ["lost", "left"].contains(&answer) {
                let mut documents = crate::apc::TEST_DOCUMENTS.lock().unwrap();
                let (version, value) = documents.get_mut(&(String::new(), apollo_layout::DOCUMENT.to_owned())).unwrap();
                (*version, *value) = (*version + 1, params["value"].clone());
                if answer == "left" {
                    let out = apollo_layout::Intent::Group { workspace: "w1".into(), group: None };
                    (*version, *value) = (*version + 1, json!(apollo_layout::Layout::read(value.clone()).unwrap().apply(&out).unwrap().layout));
                }
            }
            return Some(Err(json!({"message":answer,"data":{"kind": if ["lost", "left"].contains(&answer) { "unavailable" } else { answer }}})));
        }
        Some(Ok(match method.as_str() {
            "terminal.run" => { started += 1; json!({"address":crate::mirror::qualify(&format!("t{started}"), params["on"].as_str())}) }
            "terminal.get" => {
                let front = RECORDS.lock().unwrap().iter().find(|(terminal, _)| params["terminal"] == *terminal).map(|(_, front)| *front);
                front.map_or_else(|| json!({}), |front| json!({"state":"live","foreground":{"pid":5,"argv":[front]}}))
            }
            "terminal.clear" => json!({"cleared": params["terminal"] != "t2"}),
            _ => json!({}),
        }))
    });
    view.update_in(cx, |this, window, cx| {
        this.core = core;
        for machine in ["", "box"] { this.documents.entry(machine.into()).or_default().available = true; }
        this.model.add_space("w1", "storefront", "/code/storefront", Tab::new("w1:t1", "", "w1:p1", "t1"));
        this.model.split("w1:p1", crate::layout::Axis::Row, "w1:p2", "t2");
        this.model.add_tab_unselected("w1", Tab::new("w1:t2", "", "w1:p3", "t3"));
        this.model.add_space("w2", "docs", "/code/docs", Tab::new("w2:t1", "", "w2:p1", "t4"));
        this.model.add_space("box/w1", "there", "/srv", Tab::new("box/w1:t1", "", "box/w1:p1", "box/t1"));
        this.model.space_mut("box/w1").unwrap().machine = Some("box".into());
        let list: Vec<_> = ["t1", "t2", "t3", "t4", "box/t1"].map(|t| json!({"address":t,"state":"live","title":t,"labels":{},"cwd":"/code/storefront","status":{"state":"working","app":"claude-code"},"foreground":{"argv":["claude"],"cwd":"/code/storefront"}})).into();
        this.terminals_listed(json!({"terminals":list}), window, cx);
        // The first change makes the layout count from the ids above.
        for (id, name) in [("w1", "storefront"), ("box/w1", "there")] { this.run("space.rename", json!({"id":id,"name":name}), window, cx); }
        this.run("pane.focus", json!({"pane":"w1:p1"}), window, cx);
    });
    cx.run_until_parked();
    requests.try_iter().for_each(drop);
    (view, cx, requests)
}

#[test]
fn a_pane_moves_to_another_tab_or_space_and_its_program_runs_on() {
    in_own_process("move_a_pane");
}

#[gpui::test]
fn move_a_pane(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("move_a_pane") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let move_ = |cx: &mut gpui::VisualTestContext, args: serde_json::Value| view.update_in(cx, |this, window, cx| this.run_as("pane.move", args, false, window, cx));
    // Each tab with its terminals, and the pane in front.
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| {
        let tabs: Vec<_> = this.model.tabs().map(|t| format!("{} {}", t.id, crate::model::addresses(&t.root).join(" "))).collect();
        (tabs, this.model.focused_pane().unwrap())
    });
    let is = |tabs: &[&str], front: &str| (tabs.iter().map(|t| (*t).to_owned()).collect::<Vec<_>>(), front.to_owned());

    assert_eq!(move_(cx, json!({"pane":"w1:p2","to":"tab"})), json!({"space":"w1","tab":"w1:t3","pane":"w1:p2"}));
    assert_eq!(seen(cx), is(&["w1:t1 t1", "w1:t3 t2", "w1:t2 t3", "w2:t1 t4", "box/w1:t1 box/t1"], "w1:p2"));
    // It is alone in its tab: nothing to do.
    assert_eq!(move_(cx, json!({"to":"tab"})), json!({"space":"w1","tab":"w1:t3","pane":"w1:p2"}));
    // Beside the focused pane of a tab, and its own tab is gone with it.
    assert_eq!(move_(cx, json!({"to":"w1:t1","place":"down"})), json!({"space":"w1","tab":"w1:t1","pane":"w1:p2"}));
    assert_eq!(seen(cx), is(&["w1:t1 t1 t2", "w1:t2 t3", "w2:t1 t4", "box/w1:t1 box/t1"], "w1:p2"));
    view.update_in(cx, |this, _, _| assert_eq!(this.model.tab("w1:t1").unwrap().root.parent_of("w1:p2").unwrap().axis(), Some(crate::layout::Axis::Column)));
    // Another space gives it an id of its own. What is in front stays.
    assert_eq!(move_(cx, json!({"to":"w2","focus":false})), json!({"space":"w2","tab":"w2:t2","pane":"w2:p2"}));
    assert_eq!(seen(cx), is(&["w1:t1 t1", "w1:t2 t3", "w2:t1 t4", "w2:t2 t2", "box/w1:t1 box/t1"], "w1:p1"));
    // Beside a pane it names, and into a space of its own.
    assert_eq!(move_(cx, json!({"pane":"w2:p2","to":"w1:p3"}))["tab"], "w1:t2");
    let made = move_(cx, json!({"to":"space"}));
    assert_eq!((&made["space"], &made["pane"]), (&json!("w3"), &json!("w3:p1")));
    view.update_in(cx, |this, _, _| assert_eq!((this.model.pane_of("t2").as_deref(), this.model.space("w3").unwrap().folder.as_str()), (Some("w3:p1"), "/code/storefront")));
    cx.run_until_parked();
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "its program runs on");

    let before = seen(cx);
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    for (args, why) in [
        (json!({"to":"box/w1"}), "box is away"),
        (json!({"pane":"box/w1:p1","to":"w1:t1"}), "layout is unavailable"),
        (json!({"pane":"w9:p1","to":"tab"}), "no pane"),
        (json!({"to":"w9:t1"}), "no tab, space or pane"),
        (json!({"to":7}), "pane.move to"),
        (json!({"to":"w1:t1","place":"middle"}), "place"),
        (json!({"to":"tab","focus":"no"}), "true or false"),
        // Nobody is there to ask.
        (json!({}), "pane.move needs to"),
    ] {
        let answer = move_(cx, args.clone());
        assert!(answer["error"].as_str().is_some_and(|e| e.contains(why)), "{args}: {answer}");
        assert_eq!(seen(cx), before, "{args}");
    }
    // A person is asked, in the picker.
    view.update_in(cx, |this, window, cx| {
        this.folders.insert("picker".into(), this.folders["unused"].clone());
        assert_eq!(this.run_as("pane.move", json!({}), true, window, cx), json!({"asked":"to"}));
        let asked = this.overlays.last().unwrap().instance.as_ref().unwrap();
        assert_eq!((asked.name.as_str(), &asked.props["move"]), ("picker", &json!("w3:p1")));
    });
}

/// A tab as `right(t1, down(t2, t3))`.
#[cfg(test)]
fn drawn(node: &crate::layout::Node) -> String {
    if let Some(terminal) = node.terminal() { return terminal.to_owned(); }
    let children: Vec<_> = node.children().iter().map(drawn).collect();
    match (children.as_slice(), node.axis()) {
        ([one], _) => one.clone(),
        ([], _) => "mod".into(),
        (_, axis) => format!("{}({})", if axis == Some(crate::layout::Axis::Column) { "down" } else { "right" }, children.join(", ")),
    }
}

/// A pane is dragged by its header, as a person does it. `over` is what a tab bar says.
struct PaneDragger<'a, 'b> { view: &'a gpui::Entity<super::AppWindow>, cx: &'a mut gpui::VisualTestContext, _of: std::marker::PhantomData<&'b ()> }

impl PaneDragger<'_, '_> {
    fn paint(&mut self) { self.cx.run_until_parked(); self.cx.update(|window, cx| window.draw(cx).clear(cx)); }
    fn bounds(&mut self, id: &str) -> gpui::Bounds<gpui::Pixels> { self.view.update_in(self.cx, |this, _, _| this.bounds.borrow()[id]) }
    /// Where in a pane or tab: parts of its width and height.
    fn at(&mut self, id: &str, x: f32, y: f32) -> gpui::Point<gpui::Pixels> { let b = self.bounds(id); gpui::point(b.origin.x + b.size.width * x, b.origin.y + b.size.height * y) }
    fn to(&mut self, at: gpui::Point<gpui::Pixels>) { self.cx.simulate_mouse_move(at, Some(gpui::MouseButton::Left), Default::default()); self.paint(); }
    fn up(&mut self, at: gpui::Point<gpui::Pixels>) { self.cx.simulate_mouse_up(at, gpui::MouseButton::Left, Default::default()); self.paint(); }
    /// Takes a pane of the shown tab, and is over the bar with it.
    fn take(&mut self, pane: &str) {
        self.paint();
        let b = self.bounds(pane);
        self.cx.simulate_mouse_down(gpui::point(b.origin.x + gpui::px(20.), b.origin.y + gpui::px(12.)), gpui::MouseButton::Left, Default::default());
        self.to(BAR);
    }
    fn over(&mut self, what: &str, leave: bool) { self.view.update_in(self.cx, |this, window, cx| this.run("pane.drag", serde_json::json!({"over":what,"leave":leave}), window, cx)); self.paint(); }
    fn wait(&mut self, ms: u64) { self.cx.executor().advance_clock(std::time::Duration::from_millis(ms)); self.paint(); }
    /// Rests on a tab until that is in front.
    fn rest(&mut self, tab: &str) { self.over(tab, false); self.wait(301); }
    fn front(&mut self) -> String { self.view.update_in(self.cx, |this, _, _| this.model.active_tab().unwrap().id.clone()) }
    fn label(&mut self) -> Option<String> { self.view.update_in(self.cx, |this, _, _| this.drag_label().and_then(|(_, more)| more)) }
    fn has_place(&mut self) -> bool { self.view.update_in(self.cx, |this, _, _| this.pane_drag.as_ref().unwrap().has_place()) }
    fn tabs(&mut self) -> Vec<String> { self.view.update_in(self.cx, |this, _, _| this.model.tabs().map(|t| format!("{}: {}", t.id, drawn(&t.root))).collect()) }
    fn run(&mut self, name: &str, args: serde_json::Value) { self.view.update_in(self.cx, |this, window, cx| { this.run_as(name, args, false, window, cx); }); self.paint(); }
}

/// Above the panes, where a tab bar is.
const BAR: gpui::Point<gpui::Pixels> = gpui::Point { x: gpui::px(300.), y: gpui::px(6.) };

/// The window of `with_machines` with a bar above the tab, and panes with a header.
fn with_bar(view: &gpui::Entity<super::AppWindow>, cx: &mut gpui::VisualTestContext) {
    view.update_in(cx, |this, window, cx| {
        // Core's names, as it gives them.
        for address in ["t1", "t2", "t3", "t4", "box/t1", "zeta/t1"] { this.model.names.insert(address.into(), crate::model::Names { short: address.into(), agent: address.into(), ..Default::default() }); }
        *this.chrome_mut() = serde_json::from_value(serde_json::json!({"id":"test","type":"column","children":[
            {"id":"bar","type":"block","size":{"px":30},"content":{"mod":"unused"}},
            {"id":"main","type":"block","content":{"tab":"active","pane":{"lone":true,"header":{"content":{"mod":"unused"},"height":30}}}}]})).unwrap();
        this.sync(window, cx);
    });
}

#[test]
fn a_pane_is_dragged_to_a_place_in_another_tab() {
    in_own_process("drag_to_tab");
}

#[gpui::test]
fn drag_to_tab(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_to_tab") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    let pane = |it: &mut PaneDragger, terminal: &str| view.update_in(it.cx, |this, _, _| this.model.pane_of(terminal).unwrap());
    for (x, y, label, drawn_there) in [
        (0.5, 0.5, "right of t4", "right(t4, t2)"), (0.8, 0.5, "right of t4", "right(t4, t2)"), (0.2, 0.5, "left of t4", "right(t2, t4)"),
        (0.5, 0.2, "above t4", "down(t2, t4)"), (0.5, 0.8, "below t4", "down(t4, t2)"),
    ] {
        let t2 = pane(&mut it, "t2");
        it.take(&t2);
        it.rest("w2:t1");
        assert_eq!(it.front(), "w2:t1");
        let at = it.at("w2:p1", x, y);
        it.to(at);
        assert_eq!((it.label().as_deref(), it.has_place()), (Some(label), true));
        it.up(at);
        assert_eq!((it.front().as_str(), it.tabs()[0].as_str(), it.tabs()[2].clone()), ("w2:t1", "w1:t1: t1", format!("w2:t1: {drawn_there}")), "{label}");
        view.update_in(it.cx, |this, _, _| assert_eq!(this.model.address_of(&this.model.focused_pane().unwrap()).as_deref(), Some("t2")));
        let t2 = pane(&mut it, "t2");
        it.run("pane.move", json!({"pane":t2,"to":"w1:p1"}));
    }
    // The outer edge: beside all of that tab, in one write.
    it.run("pane.focus", json!({"pane":"w1:p3"}));
    it.take("w1:p3");
    it.rest("w1:t1");
    let bottom = { let b = it.bounds("w1:t1"); gpui::point(b.center().x, b.bottom() - gpui::px(8.)) };
    it.to(bottom);
    assert_eq!(it.label().as_deref(), Some("below all of this tab"));
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "its program runs on");
    it.up(bottom);
    assert_eq!(it.tabs()[..2], ["w1:t1: down(right(t1, t2), t3)", "w2:t1: t4"], "alone in its tab, that goes");
    let asked: Vec<_> = requests.try_iter().map(|(method, _)| method).collect();
    assert_eq!(asked.iter().filter(|method| *method == "doc.set").count(), 1, "{asked:?}");
}

#[test]
fn looking_at_other_tabs_with_a_pane_in_the_hand_leaves_no_trace() {
    in_own_process("drag_looks");
}

#[gpui::test]
fn drag_looks(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_looks") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    // Somebody is at the window: what shows is seen.
    it.cx.update(|window, _| window.activate_window());
    it.paint();
    // w1:t2 has two panes and is zoomed, and an agent in it is done since.
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w1:p3","focus":false}));
    view.update_in(it.cx, |this, window, cx| {
        let list: Vec<_> = ["t1", "t2", "t3", "t4", "box/t1", "zeta/t1"].map(|t| json!({"address":t,"state":"live","title":t,"labels":{},"turn":if t == "t3" { 7 } else { 1 },"cwd":"/x","status":{"state":if t == "t3" { "done" } else { "working" },"app":"claude-code"},"foreground":{"argv":["claude"],"cwd":"/x"}})).into();
        this.terminals_listed(json!({"terminals":list}), window, cx);
    });
    let zoomed = view.update_in(it.cx, |this, _, _| {
        this.model.tab_mut("w1:t2").unwrap().zoomed = Some("w1:p3".into());
        assert!(!this.model.agents["t3"].seen);
        (this.model.active_tab().unwrap().id.clone(), this.model.focused_pane(), this.pane_history.clone())
    });
    it.paint();
    requests.try_iter().for_each(drop);
    let same = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, _| {
        assert_eq!((this.model.active_tab().unwrap().id.clone(), this.model.focused_pane(), this.pane_history.clone()), zoomed);
        assert_eq!(this.model.tab("w1:t2").unwrap().zoomed.as_deref(), Some("w1:p3"));
        assert_eq!((this.focused_pane.clone(), this.model.agents["t3"].seen), (zoomed.1.clone(), false), "nobody looked at it");
    });
    it.take("w1:p2");
    // Passing over a tab is no wish to see it.
    it.over("w1:t2", false);
    it.wait(200);
    it.over("w2:t1", false);
    it.over("w1:t2", true);
    it.wait(200);
    assert_eq!(it.front(), "w1:t1");
    it.wait(101);
    assert_eq!(it.front(), "w2:t1");
    // On to a third one, with all its panes, and back.
    it.rest("w1:t2");
    assert_eq!(it.front(), "w1:t2");
    view.update_in(it.cx, |this, _, _| assert_eq!(this.model.active_tab().unwrap().zoomed, None));
    it.rest("w2:t1");
    view.update_in(it.cx, |this, _, _| assert_eq!(this.model.tab("w1:t2").unwrap().zoomed.as_deref(), Some("w1:p3")));
    it.rest("w1:t1");
    same(&mut it);
    // Escape, a drop on nothing, and a button that went up where nobody heard it.
    for end in ["escape", "nothing", "outside"] {
        it.rest("w1:t2");
        assert_eq!(it.front(), "w1:t2", "{end}");
        it.over("w1:t2", true);
        match end {
            "escape" => { it.cx.simulate_keystrokes("escape"); it.paint(); same(&mut it); it.up(BAR); }
            "nothing" => it.up(BAR),
            _ => { it.cx.simulate_mouse_move(BAR, None, Default::default()); it.paint(); }
        }
        same(&mut it);
        assert!(view.update_in(it.cx, |this, _, _| this.pane_drag.is_none()), "{end}");
        it.take("w1:p2");
    }
    // Only the two that were in front all the time are seen.
    let told: Vec<_> = requests.try_iter().filter(|(method, params)| method == "doc.set" || params["labels"]["apollo.seen"].is_string()).map(|(method, params)| (method, params["terminal"].clone())).collect();
    assert!(told.iter().all(|(method, terminal)| method == "terminal.label" && (terminal == "t1" || terminal == "t2")), "{told:?}");
    // One that is put away stays so, and an agent that needs the person meanwhile brings it back for good.
    let settled = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, _| this.model.tab("w2:t1").unwrap().settled.is_some());
    view.update_in(it.cx, |this, _, _| { this.model.settle("w2:t1", 5); });
    it.rest("w2:t1");
    let saved = std::fs::read_to_string(super::file("view.json")).unwrap();
    assert!(saved.contains(r#""active": "w1""#), "no next start shows it: {saved}");
    it.rest("w1:t1");
    assert!(settled(&mut it));
    it.rest("w2:t1");
    view.update_in(it.cx, |this, window, cx| { this.alert("t4", crate::model::Alert::Blocked, false, window, cx); this.alerted.clear(); });
    // One that gets done meanwhile is still news afterwards.
    view.update_in(it.cx, |this, window, cx| {
        assert!(this.window_active && this.visible_addresses().contains(&"t4".to_owned()));
        let list: Vec<_> = ["t1", "t2", "t3", "t4", "box/t1", "zeta/t1"].map(|t| json!({"address":t,"state":"live","title":t,"labels":{},"turn":if t == "t3" { 7 } else { 1 },"cwd":"/x","status":{"state":if matches!(t, "t3" | "t4") { "done" } else { "working" },"app":"claude-code"},"foreground":{"argv":["claude"],"cwd":"/x"}})).into();
        this.terminals_listed(json!({"terminals":list}), window, cx);
        assert!(this.alerts_soon.contains_key("t4"));
    });
    it.wait(1100);
    it.rest("w1:t1");
    assert!(!settled(&mut it));
    view.update_in(it.cx, |this, _, _| assert!(!this.model.agents["t4"].seen && this.alerted.iter().any(|a| a == "t4"), "{:?}", this.alerted));
    // Dropped there, its zoom is over.
    it.rest("w1:t2");
    let at = it.at("w1:p3", 0.5, 0.9);
    it.to(at);
    it.up(at);
    view.update_in(it.cx, |this, _, _| { let tab = this.model.active_tab().unwrap(); assert_eq!((tab.id.as_str(), tab.zoomed.clone(), tab.root.panes().len()), ("w1:t2", None, 3)); });
}

#[test]
fn a_pane_is_dropped_on_a_tab_or_beside_the_tabs() {
    in_own_process("drop_on_bar");
}

#[gpui::test]
fn drop_on_bar(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drop_on_bar") { return; }
    let (view, cx, _requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    // On a tab, before it came up: right of its active pane.
    it.run("tab.new", json!({"space":"w1","focus":false}));
    it.take("w1:p2");
    it.over("w1:t2", false);
    assert_eq!((it.label().as_deref(), it.front().as_str()), (Some("right of t3"), "w1:t1"));
    it.up(BAR);
    assert_eq!((it.front().as_str(), it.tabs()[1].as_str()), ("w1:t2", "w1:t2: right(t3, t2)"));
    // Its own tab is no place for it, and the panes that stay have all of theirs.
    let pane = view.update_in(it.cx, |this, _, _| this.model.pane_of("t2").unwrap());
    it.take(&pane);
    it.over("w1:t2", false);
    assert_eq!((it.label(), it.has_place()), (None, false));
    it.over("w1:t2", true);
    // Beside the tabs: one of its own.
    it.over("new", false);
    assert_eq!(it.label().as_deref(), Some("a tab of its own"));
    it.up(BAR);
    assert!(it.tabs().iter().any(|t| t.ends_with(": t2")) && it.tabs()[1] == "w1:t2: t3", "{:?}", it.tabs());
    let own = it.front();
    // Alone in its tab it has that already, and nothing in its tab is marked.
    let pane = view.update_in(it.cx, |this, _, _| this.model.focused_pane().unwrap());
    it.take(&pane);
    it.over("new", false);
    assert!(!it.has_place());
    it.over("new", true);
    for (x, y) in [(0.5, 0.5), (0.01, 0.5), (0.5, 0.99)] { let at = it.at(&own, x, y); it.to(at); assert_eq!((it.label(), it.has_place()), (None, false), "{x} {y}"); }
    // After it came up, a drop on it says the same. The emptied tab goes.
    it.to(BAR);
    it.rest("w2:t1");
    assert_eq!(it.label().as_deref(), Some("right of t4"));
    it.up(BAR);
    assert!(it.tabs().contains(&"w2:t1: right(t4, t2)".to_owned()) && !it.tabs().iter().any(|t| t.starts_with(&own)), "{:?}", it.tabs());
}

#[test]
fn a_pane_of_another_machine_is_dragged_as_any_other() {
    in_own_process("drag_far");
}

#[gpui::test]
fn drag_far(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_far") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    it.run("pane.focus", json!({"pane":"box/w1:p1"}));
    it.take("box/w1:p1");
    it.rest("w1:t1");
    let b = it.bounds("w1:t1");
    let right = gpui::point(b.right() - gpui::px(6.), b.center().y);
    it.to(right);
    it.up(right);
    assert_eq!((it.front().as_str(), it.tabs()[0].as_str()), ("w1:t1", "w1:t1: right(t1, t2, box/t1)"));
    // Its line is lost: it can't go on, nor home, and the label says why. In its tab here it still moves.
    view.update_in(it.cx, |this, _, _| set_line(this, "box", false));
    let pane = view.update_in(it.cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
    it.take(&pane);
    for what in ["zeta/w1:t1", "new"] {
        it.over(what, false);
        assert!(it.label().is_some_and(|why| why.contains("box is away")) && !it.has_place(), "{what}: {:?}", it.label());
        it.over(what, true);
    }
    it.over("w2:t1", false);
    assert!(it.has_place(), "another tab here needs only this layout");
    it.over("w2:t1", true);
    let left = gpui::point(b.left() + gpui::px(6.), b.center().y);
    it.to(left);
    it.up(left);
    assert_eq!(it.tabs()[0], "w1:t1: right(box/t1, t1, t2)");
    // Back, and home.
    view.update_in(it.cx, |this, _, _| set_line(this, "box", true));
    let pane = view.update_in(it.cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
    it.take(&pane);
    it.over("new", false);
    it.up(BAR);
    assert!(it.tabs().contains(&"box/w1:t1: box/t1".to_owned()), "{:?}", it.tabs());
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "its program runs on");
}

#[test]
fn a_drag_survives_what_others_do_meanwhile() {
    in_own_process("drag_meets_others");
}

#[gpui::test]
fn drag_meets_others(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_meets_others") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    // The tab where it would go closes: the one where the drag began is in front, and nothing is marked.
    it.run("pane.move", json!({"pane":"w1:p3","to":"w2","focus":false}));
    let other = view.update_in(it.cx, |this, _, _| { let pane = this.model.pane_of("t3").unwrap(); this.model.tab_of(&pane).unwrap().id.clone() });
    it.take("w1:p2");
    it.rest(&other);
    let at = it.at(&other, 0.5, 0.5);
    it.to(at);
    assert!(it.has_place());
    it.run("tab.close", json!({"id":other,"confirmed":true}));
    it.up(at);
    assert_eq!((it.front().as_str(), it.tabs()[0].as_str()), ("w1:t1", "w1:t1: right(t1, t2)"));
    // Another pane came into it meanwhile: the place is beside the one that is under the pointer now.
    requests.try_iter().for_each(drop);
    it.take("w1:p2");
    it.rest("w2:t1");
    it.run("pane.move", json!({"pane":"zeta/w1:p1","to":"w2:p1","place":"down","focus":false}));
    let at = it.at("w2:p1", 0.5, 0.5);
    it.to(at);
    it.up(at);
    assert!(it.tabs().contains(&"w2:t1: down(right(t4, t2), zeta/t1)".to_owned()), "{:?}", it.tabs());
    // Its program ends while it is in the hand: letting it go does nothing.
    let pane = view.update_in(it.cx, |this, _, _| this.model.pane_of("t2").unwrap());
    it.take(&pane);
    it.over("w1:t1", false);
    view.update_in(it.cx, |this, window, cx| { this.pane_closed(&pane, true, Some(0)); this.sync(window, cx); });
    it.paint();
    assert!(!it.has_place() && it.label().is_none());
    it.up(BAR);
    assert!(!it.tabs().iter().any(|t| t.contains("t2)") || t.ends_with(": t2")), "{:?}", it.tabs());
    view.update_in(it.cx, |this, _, _| assert!(this.pane_drag.is_none()));
}

#[test]
fn a_drag_ends_when_a_machine_of_it_gets_another_name_or_goes() {
    in_own_process("drag_meets_names");
}

#[gpui::test]
fn drag_meets_names(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_meets_names") { return; }
    let (up, same) = ("connected", [("id-zeta", "zeta", "connected"), ("id-box", "box", "connected")]);
    // What is in the hand, where it is, and what the machines are then. The tab on box that is looked at, the
    // program of box that is seen here, a pane that only is over a tab of box, and a tab of box.
    for (what, then) in [
        ("looks at", vec![("id-zeta", "box", up), ("id-box", "zeta", up)]), ("looks at", vec![("id-zeta", "zeta", up), ("id-box", "den", up)]), ("looks at", vec![("id-zeta", "zeta", up)]),
        ("seen here", vec![("id-zeta", "box", up), ("id-box", "zeta", up)]), ("seen here", vec![("id-zeta", "zeta", up), ("id-box", "box", "disconnected")]),
        ("onto", vec![("id-zeta", "zeta", up)]), ("over", vec![("id-zeta", "box", up), ("id-box", "zeta", up)]), ("tab", vec![("id-zeta", "box", up), ("id-box", "zeta", up)]),
    ] {
        let (view, cx, requests) = with_machines(cx);
        with_bar(&view, cx);
        let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
        let list = |it: &mut PaneDragger, all: &[(&str, &str, &str)]| {
            view.update_in(it.cx, |this, window, cx| {
                let all: Vec<_> = all.iter().map(|(id, name, state)| json!({"id":id,"name":name,"state":state})).collect();
                if this.documents_updated(Some(json!({"machines":all})), vec![], window, cx) { this.sync(window, cx); }
                for slot in this.documents.values_mut() { slot.available = true; }
            });
            it.paint();
        };
        list(&mut it, &same);
        if matches!(what, "seen here" | "onto") { it.run("pane.move", json!({"pane":"box/w1:p1","to":"w1:p3","focus":false})); }
        let seen = view.update_in(it.cx, |this, _, _| this.model.pane_of("box/t1").unwrap());
        it.run("pane.focus", json!({"pane": if what == "seen here" { seen.as_str() } else { "w1:p1" }}));
        let (front, box_tab) = (it.front(), "box/w1:t1");
        match what {
            "looks at" => { it.take("w1:p2"); it.rest(box_tab); let at = it.at(box_tab, 0.5, 0.5); it.to(at); }
            "seen here" => { it.take(&seen); it.over("w2:t1", false); }
            "over" => { it.take("w1:p2"); it.over(box_tab, false); }
            "onto" => { it.take("w1:p2"); it.rest("w1:t2"); let at = it.at(&seen, 0.5, 0.2); it.to(at); }
            _ => { view.update_in(it.cx, |this, _, cx| this.tab_press(box_tab, cx).unwrap()); let at = it.at("w1:t1", 0.5, 0.5); it.to(at); }
        }
        assert!(it.has_place(), "{what}");
        // Nothing of that changes yet.
        list(&mut it, &same);
        assert!(it.has_place() && view.update_in(it.cx, |this, _, _| this.pane_dragged()), "{what}");
        let at = it.cx.update(|window, _| window.mouse_position());
        requests.try_iter().for_each(drop);
        list(&mut it, &then);
        assert!(!view.update_in(it.cx, |this, _, _| this.pane_dragged()), "{what} {then:?}");
        let said = view.update_in(it.cx, |this, _, _| this.overlays.iter().filter(|o| o.instance.as_ref().is_some_and(|of| of.props["title"] == "Nothing was moved")).count());
        assert_eq!(said, 1, "{what} {then:?}: it says so");
        let before = (it.front(), it.tabs());
        assert_eq!(front, before.0, "{what} {then:?}");
        it.up(at);
        assert_eq!((it.front(), it.tabs()), before, "{what} {then:?}");
        assert!(requests.try_iter().all(|(method, _)| method != "doc.set"), "{what} {then:?}: nothing is moved");
    }
}

#[test]
fn a_tab_that_is_only_looked_at_gets_no_keys_and_no_shortcuts() {
    in_own_process("drag_keys");
}

#[gpui::test]
fn drag_keys(cx: &mut gpui::TestAppContext) {
    use apollo_shell::action::ShellAction;
    use serde_json::json;
    if !running_alone("drag_keys") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    cx.update(|window, cx| {
        window.activate_window();
        let bind = |keys: &'static str, name: &str, context| gpui::KeyBinding::new(keys, ShellAction::new(name.to_owned()), context);
        cx.bind_keys([bind("f5", "tab.close", None), bind("f6", "pane.split:right", None), bind("f7", "pane.zoom", None), bind("f8", "tab.rename", None), bind("f9", "terminal.paste", Some("Terminal")), bind("f10 x", "pane.close", None), bind("f12", "app.palette", None)]);
        cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted".into()));
    });
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    it.run("pane.focus", json!({"pane":"w1:p2"}));
    it.run("pane.focus", json!({"pane":"w1:p1"}));
    let typed = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, cx| {
        let mut all: Vec<_> = this.terms.values().filter(|t| t.view.read(cx).test_was_typed()).map(|t| t.address.clone()).collect();
        all.sort();
        all
    });
    let has_keyboard = |it: &mut PaneDragger| view.update_in(it.cx, |this, window, _| this.terms.values().find(|t| t.focus.is_focused(window)).map(|t| t.address.clone()));
    let tabs = it.tabs();
    assert_eq!((has_keyboard(&mut it).as_deref(), typed(&mut it)), (Some("t1"), vec![]));
    for key in ["f5", "f6", "f7", "f8", "f9", "f10 x", "f12"] {
        it.take("w1:p2");
        it.rest("w2:t1");
        assert_eq!(it.front(), "w2:t1");
        let at = it.at("w2:p1", 0.5, 0.2);
        it.to(at);
        assert_eq!(has_keyboard(&mut it), None, "{key}: nobody sees who has it");
        requests.try_iter().for_each(drop);
        it.cx.simulate_keystrokes(key);
        it.paint();
        view.update_in(it.cx, |this, window, cx| {
            assert!(!this.pane_dragged() && !this.is_peeking(), "{key} ends the drag");
            // Also one that is for the app alone. It is said.
            assert_eq!(this.overlays.iter().filter(|o| o.kind.modal_keys()).count(), 0, "{key}");
            assert_eq!(this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).count(), 1, "{key}");
            for id in this.overlays.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { this.close_overlay(&id, window, cx); }
            assert!(this.model.tabs().all(|tab| tab.zoomed.is_none()), "{key}");
        });
        it.up(at);
        assert_eq!((it.front().as_str(), it.tabs()), ("w1:t1", tabs.clone()), "{key}");
        assert_eq!(has_keyboard(&mut it).as_deref(), Some("t1"), "{key}");
        assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run" | "doc.set")), "{key}");
    }
    assert!(!typed(&mut it).contains(&"t4".to_owned()), "{:?}", typed(&mut it));
    // From the menu bar.
    it.take("w1:p2");
    it.rest("w2:t1");
    view.update_in(it.cx, |this, window, cx| this.run_action("tab.close", window, cx));
    it.up(BAR);
    assert_eq!((it.front().as_str(), it.tabs()), ("w1:t1", tabs.clone()));
    // What is typed goes nowhere either, with the rest of its line. The next line is for the pane that has the keyboard again.
    for (keys, gets) in [("l s enter", vec![]), ("l enter s", vec!["t1".to_owned()])] {
        it.take("w1:p2");
        it.rest("w2:t1");
        it.cx.simulate_keystrokes(keys);
        it.paint();
        assert_eq!((it.front().as_str(), has_keyboard(&mut it).as_deref(), typed(&mut it)), ("w1:t1", Some("t1"), gets), "{keys}");
        it.up(BAR);
    }
    // What a script types into what is in front finds nobody, also when that shows a child for now.
    view.update_in(it.cx, |this, _, _| { this.live.insert("t9".into(), json!({"address":"t9","state":"live","parent":"t1","labels":{}})); });
    it.run("terminal.show", json!({"pane":"w1:p1","terminal":"t9"}));
    it.take("w1:p2");
    it.rest("w2:t1");
    for (name, args) in [("terminal.paste", json!({})), ("terminal.send_key", json!({"keys":"x"}))] {
        let answer = view.update_in(it.cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        assert!(answer["error"].is_string(), "{name}: {answer}");
    }
    it.cx.simulate_keystrokes("escape");
    it.up(BAR);
    it.run("terminal.show", json!({"pane":"w1:p1"}));
    // A drop is a choice: what was dropped has the keyboard.
    it.take("w1:p2");
    it.rest("w2:t1");
    let at = it.at("w2:p1", 0.5, 0.2);
    it.to(at);
    it.up(at);
    assert_eq!((it.front().as_str(), has_keyboard(&mut it).as_deref()), ("w2:t1", Some("t2")));
}

#[test]
fn looking_at_a_tab_is_no_going_there_for_what_is_on_its_way() {
    in_own_process("drag_and_early_keys");
}

#[gpui::test]
fn drag_and_early_keys(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("drag_and_early_keys") { return; }
    let (view, cx, _requests) = with_machines(cx);
    with_bar(&view, cx);
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    it.cx.update(|window, _| window.activate_window());
    it.paint();
    let typed = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, cx| this.terms.values().filter(|t| t.view.read(cx).test_was_typed()).map(|t| t.address.clone()).collect::<Vec<_>>());
    let notes = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, _| this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).map(|o| o.instance.as_ref().unwrap().props.clone()).collect::<Vec<_>>());
    // A new tab is on its way, and the person types for it, looks at another tab and goes back, or is still there when it comes.
    for (end, address) in [("escape", "t20"), ("still looks", "t21"), ("went there", "t22")] {
        it.run("pane.focus", json!({"pane":"w1:p1"}));
        let before = typed(&mut it);
        it.cx.update(|window, cx| {
            view.update(cx, |this, cx| {
                this.run("tab.new", json!({"space":"w1"}), window, cx);
            });
            for key in ["l", "s"] { window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx); }
            view.update(cx, |this, cx| {
                this.tab_press("w1:t1", cx).unwrap();
                let revision = this.navigation_revision;
                this.tab_rest("w1:t1", "w2:t1", window, cx);
                assert!(this.is_peeking());
                this.publish(cx);
                assert_eq!(this.navigation_revision, revision, "{end}");
            });
            match end {
                "escape" => {
                    window.dispatch_keystroke(gpui::Keystroke::parse("escape").unwrap(), cx);
                    view.update(cx, |this, _| assert!(!this.is_peeking()));
                }
                "went there" => view.update(cx, |this, cx| { this.stop_pane_drag(window, cx); this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx); }),
                _ => {}
            }
        });
        it.paint();
        let now: Vec<_> = typed(&mut it).into_iter().filter(|t| !before.contains(t)).collect();
        let front = view.update_in(it.cx, |this, _, _| { assert!(!this.pane_dragged()); this.model.address_of(&this.model.focused_pane().unwrap()).unwrap() });
        if end == "went there" {
            assert_eq!((now, front.as_str()), (vec![], "t4"));
            let notes = notes(&mut it);
            assert_eq!(notes.len(), 1, "said once: {notes:?}");
            assert!(notes[0]["title"].as_str().unwrap().contains("not sent") && notes[0]["level"] == "error", "{notes:?}");
        } else {
            assert_eq!((now, front.as_str()), (vec![address.to_owned()], address), "{end} {:?}", notes(&mut it));
            assert!(notes(&mut it).is_empty(), "{end}");
        }
        it.up(BAR);
    }
}

#[test]
fn of_a_line_for_a_pane_that_did_not_come_no_part_goes_to_another_one() {
    in_own_process("rest_of_early_keys");
}

#[gpui::test]
fn rest_of_early_keys(cx: &mut gpui::TestAppContext) {
    use apollo_shell::action::ShellAction;
    use serde_json::json;
    if !running_alone("rest_of_early_keys") { return; }
    // How the line for a pane on its way begins, what is typed after that is dropped, and what of it the pane in front gets.
    for (why, begins, then, gets) in [
        ("went elsewhere", vec!["r", "m"], vec!["x", "enter"], false), ("went elsewhere", vec!["r", "m"], vec!["x", "enter", "l"], true),
        ("went elsewhere", vec!["l", "enter"], vec!["l"], true), ("went elsewhere", vec!["r"], vec!["x", "ctrl-c"], true),
        ("went elsewhere", vec!["r"], vec!["pause", "x"], true), ("went elsewhere", vec!["r"], vec!["x", "f9", "f6", "x"], false),
        ("too long", vec!["r"], vec!["x", "enter"], false), ("too long", vec!["r"], vec!["x", "enter", "l"], true),
        ("another start", vec!["r"], vec!["x"], true),
    ] {
        let (view, cx, _requests) = with_machines(cx);
        cx.update(|window, cx| {
            window.activate_window();
            let bind = |keys: &'static str, name: &str, context| gpui::KeyBinding::new(keys, ShellAction::new(name.to_owned()), context);
            cx.bind_keys([bind("f9", "terminal.paste", Some("Terminal")), bind("f6", "pane.zoom", None)]);
            cx.write_to_clipboard(gpui::ClipboardItem::new_string("pasted".into()));
        });
        view.update_in(cx, |this, window, cx| this.run("pane.focus", json!({"pane":"w1:p1"}), window, cx));
        cx.run_until_parked();
        let press = |cx: &mut gpui::VisualTestContext, keys: &[&'static str]| for key in keys {
            if *key == "pause" { cx.executor().advance_clock(std::time::Duration::from_secs(1)); continue; }
            cx.update(|window, cx| window.dispatch_keystroke(gpui::Keystroke::parse(key).unwrap(), cx));
        };
        view.update_in(cx, |this, window, cx| this.start_begins("one", window, cx));
        if why == "too long" {
            press(cx, &["a"]);
            cx.executor().advance_clock(std::time::Duration::from_millis(9500));
        }
        press(cx, &begins);
        if why == "too long" { cx.executor().advance_clock(std::time::Duration::from_millis(500)); } else { view.update_in(cx, |this, window, cx| this.start_ended("one", None, window, cx)); }
        cx.run_until_parked();
        // The next pane that the person asks for comes at once: what is typed then is for that one.
        if why == "another start" { view.update_in(cx, |this, window, cx| { this.start_begins("other", window, cx); this.start_ended("other", Some("t1"), window, cx); }); }
        press(cx, &then);
        cx.run_until_parked();
        view.update_in(cx, |this, _, cx| {
            let typed: Vec<_> = this.terms.values().filter(|t| t.view.read(cx).test_was_typed()).map(|t| t.address.as_str()).collect();
            assert_eq!(typed, if gets { vec!["t1"] } else { vec![] }, "{why}: {begins:?} {then:?}");
            assert_eq!(this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).count(), 1, "{why}: said once");
            // A shortcut is no part of the line.
            assert_eq!(this.model.active_tab().unwrap().zoomed.is_some(), then.contains(&"f6"), "{why}");
        });
    }
}

#[test]
fn keys_for_a_start_go_to_its_terminal_alone_and_none_during_a_drag() {
    in_own_process("keys_of_one_start");
}

#[gpui::test]
fn keys_of_one_start(cx: &mut gpui::TestAppContext) {
    use apollo_shell::action::ShellAction;
    use serde_json::json;
    if !running_alone("keys_of_one_start") { return; }
    let (view, cx, requests) = with_machines(cx);
    with_bar(&view, cx);
    cx.update(|window, cx| { window.activate_window(); cx.bind_keys([gpui::KeyBinding::new("f5", ShellAction::new("tab.close".to_owned()), None)]); });
    let mut it = PaneDragger { view: &view, cx, _of: Default::default() };
    it.paint();
    let typed = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, cx| { let mut all: Vec<_> = this.terms.values().filter(|t| t.view.read(cx).test_was_typed()).map(|t| t.address.clone()).collect(); all.sort(); all });
    let press = |it: &mut PaneDragger, key: &'static str| { let key = gpui::Keystroke::parse(key).unwrap(); it.cx.update(|window, cx| window.dispatch_keystroke(key, cx)); };
    let notes = |it: &mut PaneDragger| view.update_in(it.cx, |this, window, cx| {
        let all: Vec<_> = this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).map(|o| o.id.clone()).collect();
        for id in &all { this.close_overlay(id, window, cx); }
        all.len()
    });
    // A tab is on its way, another one is looked at, and a key would close what is in front.
    it.run("pane.focus", json!({"pane":"w1:p1"}));
    it.cx.update(|window, cx| {
        view.update(cx, |this, cx| {
            this.run("tab.new", json!({"space":"w1"}), window, cx);
            this.tab_press("w1:t1", cx).unwrap();
            this.tab_rest("w1:t1", "w2:t1", window, cx);
            assert!(this.is_peeking());
        });
        window.dispatch_keystroke(gpui::Keystroke::parse("f5").unwrap(), cx);
    });
    it.paint();
    it.up(BAR);
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.kill"));
    assert!(view.update_in(it.cx, |this, _, _| this.model.pane_of("t20")).is_some());
    assert_eq!(notes(&mut it), 1);

    // Two starts: each gets what was typed for it, and the first is no longer in front.
    it.run("pane.focus", json!({"pane":"w1:p1"}));
    view.update_in(it.cx, |this, window, cx| this.start_begins("first", window, cx));
    press(&mut it, "a");
    view.update_in(it.cx, |this, window, cx| this.start_begins("second", window, cx));
    press(&mut it, "b");
    view.update_in(it.cx, |this, window, cx| this.start_ended("first", Some("t3"), window, cx));
    it.cx.run_until_parked();
    assert_eq!((typed(&mut it), notes(&mut it)), (vec![], 1), "t3 has no keyboard");
    view.update_in(it.cx, |this, window, cx| this.start_ended("second", Some("t1"), window, cx));
    it.cx.run_until_parked();
    assert_eq!((typed(&mut it), notes(&mut it)), (vec!["t1".to_owned()], 0));

    // One that was started before a newer one gets no more keys, when that is there first. Nor one that the person left.
    it.run("pane.focus", json!({"pane":"w1:p3"}));
    view.update_in(it.cx, |this, window, cx| { this.start_begins("popup", window, cx); this.start_begins("tab", window, cx); this.start_ended("tab", None, window, cx); });
    press(&mut it, "k");
    it.cx.run_until_parked();
    assert_eq!(typed(&mut it), ["t1", "t3"]);
    view.update_in(it.cx, |this, window, cx| { this.start_ended("popup", None, window, cx); this.start_begins("slow", window, cx); });
    it.run("pane.focus", json!({"pane":"box/w1:p1"}));
    press(&mut it, "k");
    it.cx.run_until_parked();
    assert_eq!((typed(&mut it), notes(&mut it)), (["box/t1", "t1", "t3"].map(str::to_owned).to_vec(), 0));
    view.update_in(it.cx, |this, window, cx| this.start_ended("slow", None, window, cx));

    // A line that one pane did not take is over for all, until the person goes somewhere.
    it.run("pane.focus", json!({"pane":"w1:p2"}));
    let drop = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, cx| { let last = cx.background_executor().now(); let term = this.terms["w1:p2"].view.clone(); term.update(cx, |_, cx| cx.emit(crate::terminal::TerminalEvent::NotSent { last, is_over: false, told: false })); });
    drop(&mut it);
    view.update_in(it.cx, |this, window, cx| { this.model.remove_pane("w1:p2"); this.model.focus_pane("w2:p1"); this.sync(window, cx); });
    for key in ["x", "enter"] { press(&mut it, key); }
    it.cx.run_until_parked();
    assert!(!typed(&mut it).contains(&"t4".to_owned()), "{:?}", typed(&mut it));
    // The next one that is refused is told nobody, and its rest is for nobody either.
    let again = |it: &mut PaneDragger| view.update_in(it.cx, |this, _, cx| { let last = cx.background_executor().now(); let term = this.terms["w2:p1"].view.clone(); term.update(cx, |_, cx| cx.emit(crate::terminal::TerminalEvent::NotSent { last, is_over: false, told: true })); });
    notes(&mut it);
    again(&mut it);
    for key in ["y", "enter"] { press(&mut it, key); }
    it.cx.run_until_parked();
    assert_eq!((typed(&mut it).contains(&"t4".to_owned()), notes(&mut it)), (false, 0));
    press(&mut it, "l");
    it.cx.run_until_parked();
    assert!(typed(&mut it).contains(&"t4".to_owned()));
}

#[test]
fn a_pane_goes_one_step_to_each_side_and_its_program_runs_on() {
    in_own_process("step_a_pane");
}

#[gpui::test]
fn step_a_pane(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("step_a_pane") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let step = |cx: &mut gpui::VisualTestContext, pane: &str, to: &str| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as("pane.move", json!({"pane":pane,"to":to}), false, window, cx));
        cx.run_until_parked();
        view.update_in(cx, |this, _, _| {
            let tab = this.model.tab_of(pane).unwrap();
            let layout = this.documents[""].shared.layout();
            assert_eq!(layout.workspaces[0].tabs.iter().find(|t| t.id == tab.id).unwrap().layout.panes(), tab.root.panes().iter().map(|p| p.id.as_str()).collect::<Vec<_>>(), "the layout has it, too");
            assert!(this.documents[""].shared.is_saved());
            assert_eq!(answer, json!({"space":"w1","tab":tab.id,"pane":pane}));
            drawn(&tab.root)
        })
    };
    // The three that the plan names, and what is at the edge stays.
    for (pane, to, is) in [
        ("w1:p2", "down", "down(t1, t2)"), ("w1:p2", "down", "down(t1, t2)"), ("w1:p2", "right", "right(t1, t2)"),
        ("w1:p2", "right", "right(t1, t2)"), ("w1:p2", "left", "right(t2, t1)"), ("w1:p1", "left", "right(t1, t2)"),
    ] { assert_eq!(step(cx, pane, to), is, "{pane} {to}"); }
    view.update_in(cx, |this, window, cx| {
        assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p1"), "the focus stays where it is");
        this.run("pane.split", json!({"pane":"w1:p2","direction":"down","mod":"unused"}), window, cx);
    });
    cx.run_until_parked();
    // A pane of a mod goes as one with a program does.
    assert_eq!(step(cx, "w1:p4", "left"), "right(t1, mod, t2)");
    // A pane nobody sees is stepped over, and one that is zoomed away or the zoomed one doesn't move.
    view.update_in(cx, |this, _, _| {
        this.model.tab_mut("w1:t1").unwrap().root.find_mut("w1:p4").unwrap().hidden = true;
        this.share_tab("w1:t1");
    });
    assert_eq!(step(cx, "w1:p2", "left"), "right(t2, t1, mod)");
    view.update_in(cx, |this, window, cx| this.run("pane.zoom", json!({"pane":"w1:p2"}), window, cx));
    for pane in ["w1:p2", "w1:p1"] { assert_eq!(step(cx, pane, "down"), "right(t2, t1, mod)"); }
    // In a tab behind, alone in a tab, and on another machine.
    assert_eq!(step(cx, "w1:p3", "up"), "t3");
    view.update_in(cx, |this, window, cx| {
        for (args, why) in [
            (json!({"pane":"w9:p1","to":"left"}), "no pane"),
            (json!({"pane":"w1:p1","to":"left","place":"down"}), "place"),
        ] { assert!(this.run_as("pane.move", args.clone(), false, window, cx)["error"].as_str().is_some_and(|e| e.contains(why)), "{args}"); }
    });
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "its program runs on");
}

#[test]
fn a_tab_goes_into_another_tab_and_its_programs_run_on() {
    in_own_process("merge_tabs");
}

#[gpui::test]
fn merge_tabs(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("merge_tabs") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let merge = |cx: &mut gpui::VisualTestContext, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as("tab.merge", args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    let seen = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| {
        (this.model.tabs().map(|t| format!("{} {}", t.id, drawn(&t.root))).collect::<Vec<_>>().join("; "), this.model.focused_pane().unwrap())
    });
    let back = |cx: &mut gpui::VisualTestContext, pane: &str| {
        let made = view.update_in(cx, |this, window, cx| this.run_as("pane.move", json!({"pane":pane,"to":"tab"}), false, window, cx));
        cx.run_until_parked();
        made["tab"].as_str().unwrap().to_owned()
    };
    // The name of a tab with one pane goes to that pane.
    view.update_in(cx, |this, window, cx| this.run("tab.rename", json!({"id":"w1:t2","name":"Cart tests"}), window, cx));
    assert_eq!(merge(cx, json!({"id":"w1:t2","to":"w1:t1","place":"down"})), json!({"space":"w1","tab":"w1:t1","pane":"w1:p3"}));
    assert_eq!(seen(cx), ("w1:t1 down(right(t1, t2), t3); w2:t1 t4; box/w1:t1 box/t1".into(), "w1:p3".into()));
    let title = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.model.tab_of("w1:p3").unwrap().root.find("w1:p3").unwrap().title.clone());
    assert_eq!(title(cx).as_deref(), Some("Cart tests"));
    // A pane that has a name keeps it. In the back, what is in front stays.
    let tab = back(cx, "w1:p3");
    view.update_in(cx, |this, window, cx| {
        this.run("tab.rename", json!({"id":tab,"name":"Another name"}), window, cx);
        this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx);
    });
    assert_eq!(merge(cx, json!({"id":tab,"to":"w1:t1","focus":false}))["tab"], "w1:t1");
    assert_eq!((title(cx).as_deref(), seen(cx).1.as_str()), (Some("Cart tests"), "w2:p1"));
    view.update_in(cx, |this, window, cx| this.run("pane.focus", json!({"pane":"w1:p3"}), window, cx));
    // Beside one pane, on each side.
    for (place, is) in [("left", "right(t3, t1, t2)"), ("right", "right(t1, t3, t2)"), ("up", "right(down(t3, t1), t2)"), ("down", "right(down(t1, t3), t2)")] {
        let tab = back(cx, "w1:p3");
        merge(cx, json!({"id":tab,"to":"w1:p1","place":place}));
        assert_eq!(seen(cx).0, format!("w1:t1 {is}; w2:t1 t4; box/w1:t1 box/t1"));
    }
    // Into a tab of another space that is zoomed. The splits stay, the space goes with its last tab, and
    // what was in front of it is in front.
    view.update_in(cx, |this, window, cx| {
        this.run("pane.split", json!({"pane":"w2:p1","direction":"down","mod":"unused"}), window, cx);
        this.run("pane.zoom", json!({"pane":"w2:p1"}), window, cx);
        this.run("pane.focus", json!({"pane":"w1:p2"}), window, cx);
    });
    cx.run_until_parked();
    let before = seen(cx);
    // Nothing is done to what is asked wrongly, and nothing goes to or from a machine that is away.
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    for (args, why) in [
        (json!({"id":"w1:t1","to":"box/w1:t1"}), "box is away"), (json!({"id":"box/w1:t1","to":"w1:p1"}), "layout is unavailable"),
        (json!({"id":"w1:t1","to":"w1:t1"}), "into itself"), (json!({"id":"w1:t1","to":"w1:p2"}), "into itself"),
        (json!({"id":"w9:t1","to":"w1:t1"}), "no tab"), (json!({"to":"w2"}), "no tab or pane"), (json!({"to":"w9:p1"}), "no tab or pane"),
        (json!({"to":"w2:t1","place":"over"}), "place"), (json!({"to":"w2:t1","focus":"no"}), "true or false"), (json!({}), "tab.merge needs to"),
    ] {
        let answer = merge(cx, args.clone());
        assert!(answer["error"].as_str().is_some_and(|e| e.contains(why)), "{args}: {answer}");
        assert_eq!(seen(cx), before, "{args}");
    }
    view.update_in(cx, |this, _, _| assert_eq!((this.goes_with("w1:t1", "w2:t1").as_deref(), this.goes_with("w2:t1", "w2:t1")), (Some("storefront closes, its programs run on"), None)));
    let made = merge(cx, json!({"to":"w2:t1"}));
    assert_eq!((&made["space"], &made["tab"]), (&json!("w2"), &json!("w2:t1")));
    assert_eq!(seen(cx).0, "w2:t1 right(down(t4, mod), down(t1, t3), t2); box/w1:t1 box/t1");
    view.update_in(cx, |this, _, _| {
        assert_eq!((this.model.pane_of("t2"), this.model.tab("w2:t1").unwrap().zoomed.clone()), (this.model.focused_pane(), None));
        assert!(this.model.space("w1").is_none() && this.documents[""].shared.is_saved());
    });
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "its programs run on");
    // A person is asked, in the picker.
    view.update_in(cx, |this, window, cx| {
        this.folders.insert("picker".into(), this.folders["unused"].clone());
        assert_eq!(this.run_as("tab.merge", json!({}), true, window, cx), json!({"asked":"to"}));
        assert_eq!(this.overlays.last().unwrap().instance.as_ref().unwrap().props["merge"], json!("w2:t1"));
    });
}

#[test]
fn panes_and_tabs_go_where_the_pointer_lets_them_go() {
    in_own_process("drag_panes");
}

#[gpui::test]
fn drag_panes(cx: &mut gpui::TestAppContext) {
    use gpui::{Modifiers, MouseButton, point, px};
    use serde_json::json;
    if !running_alone("drag_panes") { return; }
    let (view, cx, requests) = with_spaces(cx);
    // A header that hears clicks, as the shipped ones do, and a button in it that keeps the press to itself.
    let folder = crate::mods::app_dir().join("mods/head");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("mod.json"), r#"{ "place": "none" }"#).unwrap();
    std::fs::write(folder.join("main.js"), r#"import { View, div } from "gpui-kit";
import { props, setShared, shared } from "apollo";
export default class extends View {
  render() {
    const pane = props().pane, heard = what => setShared("heard", [...(shared("heard") ?? []), `${what} ${pane}`]);
    return div().id(`h-${pane}`).size_full().flex().on_click(() => heard("header"))
      .child(div().flex_1()).child(div().id(`b-${pane}`).size(20).on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_click((_e, cx) => { cx.stop_propagation(); heard("button"); }));
  }
}"#).unwrap();
    view.update_in(cx, |this, window, cx| {
        let mut head = this.folders["unused"].clone();
        head.dir = folder;
        this.folders.insert("head".into(), head);
        let header = json!({"content":{"mod":"head"},"height":30});
        *this.chrome_mut() = serde_json::from_value(json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active","pane":{"header":header}}}]})).unwrap();
        this.sync(window, cx);
    });
    let paint = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); cx.update(|window, cx| window.draw(cx).clear(cx)); };
    let of = |cx: &mut gpui::VisualTestContext, id: &str| view.update_in(cx, |this, _, _| this.bounds.borrow()[id]);
    // Where in a pane: parts of its width and height.
    let in_pane = |cx: &mut gpui::VisualTestContext, id: &str, x: f32, y: f32| { let b = of(cx, id); point(b.origin.x + b.size.width * x, b.origin.y + b.size.height * y) };
    let to = |cx: &mut gpui::VisualTestContext, at| { cx.simulate_mouse_move(at, Some(MouseButton::Left), Modifiers::default()); paint(cx); };
    let up = |cx: &mut gpui::VisualTestContext, at| { cx.simulate_mouse_up(at, MouseButton::Left, Modifiers::default()); paint(cx); };
    let is = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| (drawn(&this.model.active_tab().unwrap().root), this.pane_drag.is_some()));
    let header = |cx: &mut gpui::VisualTestContext, id: &str| { let b = of(cx, id); point(b.origin.x + px(20.), b.origin.y + px(12.)) };
    paint(cx);

    // By its header. A press that stays in that row is a click, and the edge above it is not meant.
    let start = header(cx, "w1:p2");
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    to(cx, start + point(px(30.), px(4.)));
    view.update_in(cx, |this, _, _| assert!(this.pane_drag.as_ref().is_some_and(|d| !d.is_moving())));
    up(cx, start + point(px(30.), px(4.)));
    assert_eq!(is(cx), ("right(t1, t2)".into(), false));
    // The header and its buttons hear their clicks. Slid off a button, nothing is dragged.
    let button = { let b = of(cx, "w1:p2"); point(b.right() - px(8.), b.origin.y + px(10.)) };
    cx.simulate_mouse_down(button, MouseButton::Left, Modifiers::default());
    up(cx, button);
    assert_eq!(crate::mods::shared("heard").unwrap(), json!(["header w1:p2", "button w1:p2"]));
    cx.simulate_mouse_down(button, MouseButton::Left, Modifiers::default());
    to(cx, button + point(px(0.), px(90.)));
    assert!(!is(cx).1);
    up(cx, button + point(px(0.), px(90.)));
    // By its grip, a small move on that row isn't for the edge above it either.
    cx.simulate_mouse_move(start, None, Modifiers::default());
    paint(cx);
    let grip = { let b = of(cx, "w1:p2"); point(b.center().x, b.origin.y + px(15.)) };
    cx.simulate_mouse_down(grip, MouseButton::Left, Modifiers::default());
    to(cx, grip + point(px(9.), px(3.)));
    view.update_in(cx, |this, _, _| { let drag = this.pane_drag.as_ref().unwrap(); assert!(drag.is_moving() && !drag.has_place()); });
    up(cx, grip + point(px(9.), px(3.)));
    assert_eq!(is(cx), ("right(t1, t2)".into(), false));
    // To the edge of the tab: beside all.
    let area = of(cx, "w1:t1");
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    let below = point(area.center().x, area.bottom() - px(8.));
    to(cx, below);
    up(cx, below);
    assert_eq!(is(cx), ("down(t1, t2)".into(), false));
    // Escape leaves all as it is.
    let start = header(cx, "w1:p2");
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    let left = point(area.left() + px(5.), area.origin.y + area.size.height * 0.3);
    to(cx, left);
    cx.simulate_keystrokes("escape");
    to(cx, below);
    view.update_in(cx, |this, _, _| assert!(!this.pane_drag.as_ref().unwrap().has_place(), "over, also when it goes on"));
    up(cx, below);
    assert_eq!(is(cx), ("down(t1, t2)".into(), false));
    // Let go outside the window, which hears nothing of it: Escape is for the program again, and the next press counts.
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    to(cx, left);
    cx.simulate_keystrokes("escape");
    view.update_in(cx, |this, _, _| assert!(!this.pane_dragged()));
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    view.update_in(cx, |this, _, _| assert!(this.pane_dragged()));
    up(cx, start);
    // Nothing moves while the layout can't be written, and the label says why.
    view.update_in(cx, |this, _, _| this.documents.get_mut("").unwrap().available = false);
    cx.simulate_mouse_down(start, MouseButton::Left, Modifiers::default());
    to(cx, left);
    view.update_in(cx, |this, _, _| {
        assert!(this.drag_label().unwrap().1.unwrap().contains("is away") && !this.pane_drag.as_ref().unwrap().has_place());
    });
    up(cx, left);
    assert_eq!(is(cx), ("down(t1, t2)".into(), false));
    view.update_in(cx, |this, _, _| this.documents.get_mut("").unwrap().available = true);

    // A tab out of the bar, which only says where the button went down.
    let press = |cx: &mut gpui::VisualTestContext, tab: &str| view.update_in(cx, |this, window, cx| {
        this.pointer = point(px(-50.), px(-50.));
        this.run("tab.drag", json!({"id":tab}), window, cx);
    });
    // Resting on another tab brings that to the front, but only while the first one is dragged.
    let rest = |cx: &mut gpui::VisualTestContext, tab: &str, on: &str| view.update_in(cx, |this, window, cx| { this.run("tab.drag", json!({"id":tab,"to":on}), window, cx); this.model.active_tab().unwrap().id.clone() });
    assert_eq!(rest(cx, "w1:t1", "w1:t2"), "w1:t1");
    press(cx, "w1:t1");
    assert_eq!([rest(cx, "w1:t2", "w2:t1"), rest(cx, "w1:t1", "w1:t2"), rest(cx, "w1:t1", "w1:t1")], ["w1:t1", "w1:t2", "w1:t1"]);
    cx.simulate_keystrokes("escape");
    assert_eq!(rest(cx, "w1:t1", "w1:t2"), "w1:t1", "Escape ended it");
    up(cx, point(px(5.), px(5.)));
    // Over its own panes, and back over the bar, nothing happens.
    press(cx, "w1:t1");
    let on_two = in_pane(cx, "w1:p2", 0.5, 0.5);
    to(cx, on_two);
    view.update_in(cx, |this, _, _| assert_eq!(this.drag_label().unwrap().1, None));
    up(cx, on_two);
    assert_eq!(is(cx), ("down(t1, t2)".into(), false));
    // One of a machine that is away isn't taken, and the label says why.
    view.update_in(cx, |this, _, _| { let slot = this.documents.get_mut("box").unwrap(); (slot.available, slot.connected) = (false, false); });
    press(cx, "box/w1:t1");
    to(cx, on_two);
    view.update_in(cx, |this, _, _| {
        assert!(this.drag_label().unwrap().1.unwrap().contains("box is away"));
        assert!(!this.pane_drag.as_ref().unwrap().has_place(), "no place is marked for it");
    });
    up(cx, on_two);
    assert_eq!(is(cx), ("down(t1, t2)".into(), false));
    // One that somebody closed meanwhile isn't dropped anywhere.
    press(cx, "w9:gone");
    assert!(!is(cx).1);
    // The middle of a pane counts as its right side.
    press(cx, "w1:t2");
    to(cx, on_two);
    up(cx, on_two);
    assert_eq!(is(cx), ("down(t1, right(t2, t3))".into(), false));
    view.update_in(cx, |this, _, _| assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p3")));
    // The last tab of a space goes, too: the label says it before.
    press(cx, "w2:t1");
    let right = point(area.right() - px(6.), area.center().y);
    to(cx, right);
    view.update_in(cx, |this, _, _| assert_eq!(this.drag_label().unwrap().1.as_deref(), Some("docs closes, its programs run on")));
    up(cx, right);
    assert_eq!(is(cx), ("right(down(t1, right(t2, t3)), t4)".into(), false));
    // Without the button the drag is over, wherever that went up.
    press(cx, "w1:t1");
    cx.simulate_mouse_move(on_two, None, Modifiers::default());
    assert!(!is(cx).1);
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")), "the programs run on");
}

#[test]
fn the_sidebar_is_grouped_by_machine_or_by_space_and_nothing_else_changes() {
    in_own_process("group_the_sidebar");
}

#[gpui::test]
fn group_the_sidebar(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("group_the_sidebar") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let group = |cx: &mut gpui::VisualTestContext, args: serde_json::Value| view.update_in(cx, |this, window, cx| this.run_as("sidebar.group", args, false, window, cx));
    let front = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| (this.model.active_tab().unwrap().id.clone(), this.model.focused_pane(), this.model.spaces.iter().map(|s| (s.id.clone(), s.tabs.len())).collect::<Vec<_>>()));
    let was = front(cx);
    let by = || crate::mods::shared("sidebar.group");
    for (args, now) in [(json!({}), "space"), (json!({}), "machine"), (json!({"by":"space"}), "space"), (json!({"by":"space"}), "space"), (json!({"by":"machine"}), "machine")] {
        group(cx, args.clone());
        assert_eq!(by(), Some(json!(now)), "{args}");
    }
    let no = group(cx, json!({"by":"color"}));
    assert!(no.to_string().contains("\"space\\\" or"), "it says what there is: {no}");
    assert_eq!(by(), Some(json!("machine")), "and changes nothing");
    cx.run_until_parked();
    assert_eq!(front(cx), was);
    assert_eq!(requests.try_iter().filter(|(method, _)| method == "doc.set").count(), 0, "only this computer knows of it");
}

#[test]
fn panes_are_gone_through_in_turn_and_back_to_the_one_before() {
    in_own_process("panes_in_turn");
}

#[gpui::test]
fn panes_in_turn(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("panes_in_turn") { return; }
    let (view, cx, _requests) = with_spaces(cx);
    view.update_in(cx, |this, window, cx| {
        let mut go = |name: &str, args: serde_json::Value| {
            this.run(name, args, window, cx);
            this.model.focused_pane().unwrap()
        };
        // The first one of the window was box's: it was made last.
        for (name, pane) in [("pane.next", "w1:p2"), ("pane.next", "w1:p1"), ("pane.prev", "w1:p2"), ("pane.last", "w1:p1"), ("pane.last", "w1:p2")] {
            assert_eq!(go(name, json!({})), pane, "{name}");
        }
        // Also in another tab and another space, there and back.
        for (pane, back) in [("w1:p3", "w1:p2"), ("w2:p1", "w1:p2")] {
            assert_eq!(go("pane.focus", json!({"pane":pane})), pane);
            assert_eq!(go("pane.last", json!({})), back);
        }
        assert_eq!(go("pane.last", json!({})), "w2:p1");
        assert_eq!(go("pane.next", json!({})), "w2:p1", "the only one of its tab");
        // One that is closed is not gone back to.
        go("pane.focus", json!({"pane":"w1:p2"}));
        go("pane.focus", json!({"pane":"w1:p1"}));
        this.model.remove_pane("w1:p2");
        this.sync(window, cx);
        this.run("pane.last", json!({}), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("w2:p1"));
    });
}

#[test]
fn an_alert_waits_a_second_and_the_newest_is_gone_to() {
    in_own_process("alerts_wait");
}

#[gpui::test]
fn alerts_wait(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::time::Duration;
    if !running_alone("alerts_wait") { return; }
    let (view, cx, _requests) = with_spaces(cx);
    let now = |cx: &mut gpui::VisualTestContext, states: &[(&str, &str)]| {
        view.update_in(cx, |this, window, cx| {
            let list: Vec<_> = this.live.keys().map(|t| json!({"address":t,"state":"live","labels":{},"status":{"state":states.iter().find(|(of, _)| of == t).map_or("working", |(_, s)| s),"app":"claude-code"},"foreground":{"argv":["claude"]}})).collect();
            this.terminals_listed(json!({"terminals":list}), window, cx);
        });
        cx.run_until_parked();
    };
    let wait = |cx: &mut gpui::VisualTestContext, ms: u64| { cx.executor().advance_clock(Duration::from_millis(ms)); cx.run_until_parked(); };
    let told = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.overlays.iter().filter_map(|o| {
        let toast = o.instance.as_ref().filter(|_| o.kind == super::OverlayKind::Toast)?;
        Some(format!("{} {}", toast.props["action"]["args"]["terminal"].as_str()?, toast.props["level"].as_str()?))
    }).collect::<Vec<_>>());
    // It asked, and went on by itself.
    now(cx, &[("t3", "blocked")]);
    wait(cx, 900);
    assert_eq!(told(cx), [""; 0], "not yet");
    now(cx, &[]);
    wait(cx, 1000);
    assert_eq!(told(cx), [""; 0], "it went on");
    // Done, and at work again.
    now(cx, &[("t3", "done")]);
    now(cx, &[]);
    wait(cx, 1000);
    assert_eq!(told(cx), [""; 0]);
    // It asks, goes on, and asks again: one alert, a second after the last one.
    now(cx, &[("t3", "blocked")]);
    wait(cx, 600);
    now(cx, &[]);
    now(cx, &[("t3", "blocked")]);
    wait(cx, 600);
    assert_eq!(told(cx), [""; 0]);
    wait(cx, 400);
    assert_eq!(told(cx), ["t3 error"]);
    now(cx, &[("t3", "blocked"), ("t4", "done")]);
    wait(cx, 1000);
    assert_eq!(told(cx), ["t3 error", "t4 info"]);
    // The newest first, then the one before it. Their messages go.
    view.update_in(cx, |this, window, cx| {
        this.run("agent.alert", json!({}), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("w2:p1"));
    });
    assert_eq!(told(cx), ["t3 error"]);
    view.update_in(cx, |this, window, cx| {
        this.run("agent.alert", json!({}), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p3"));
    });
    // It is answered.
    now(cx, &[]);
    view.update_in(cx, |this, window, cx| {
        this.run("pane.focus", json!({"pane":"w1:p1"}), window, cx);
        assert_eq!(this.run_as("agent.alert", json!({}), false, window, cx), json!({"error":"no agent needs you"}));
        this.run("agent.alert", json!({}), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p1"));
        assert!(this.overlays.is_empty(), "a key says nothing then");
    });
}

#[test]
fn a_terminal_is_emptied_by_core_and_a_script_shows_a_message() {
    in_own_process("empty_and_tell");
}

#[gpui::test]
fn empty_and_tell(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("empty_and_tell") { return; }
    let (view, cx, requests) = with_spaces(cx);
    for (args, terminal, cleared) in [(json!({}), "t1", true), (json!({"terminal":"t2"}), "t2", false), (json!({"terminal":"box/t1"}), "box/t1", true)] {
        let (reply, answer) = std::sync::mpsc::channel();
        view.update_in(cx, |this, window, cx| this.handle(super::Request::Control { cmd: json!({"do":"terminal.clear","args":args}), reply }, window, cx));
        cx.run_until_parked();
        assert_eq!(answer.try_recv(), Ok(json!({"cleared":cleared})));
        assert!(requests.try_iter().any(|(method, params)| method == "terminal.clear" && params == json!({"terminal":terminal})));
    }
    view.update_in(cx, |this, window, cx| {
        let gone = this.run_as("terminal.clear", json!({"terminal":"t99"}), false, window, cx);
        assert_eq!(gone, json!({"error":"no terminal to empty"}));

        let shown = this.run_as("app.notify", json!({"title":"Build done","body":"42 s","level":"success"}), false, window, cx);
        let toast = this.overlays.last().unwrap();
        assert!(toast.kind == super::OverlayKind::Toast && shown["message"] == toast.id.as_str());
        let props = &toast.instance.as_ref().unwrap().props;
        assert_eq!((&props["title"], &props["body"], &props["level"]), (&json!("Build done"), &json!("42 s"), &json!("success")));
        for (args, why) in [(json!({}), "needs title"), (json!({"title":"x","level":"loud"}), "level is"), (json!({"title":["x"]}), "is text"), (json!({"title":"x","body":3}), "is text")] {
            let answer = this.run_as("app.notify", args, false, window, cx);
            assert!(answer["error"].as_str().is_some_and(|e| e.contains(why)), "{answer}");
        }
        assert_eq!(this.overlays.len(), 1);
    });
}

#[test]
fn a_start_takes_variables_a_size_and_may_leave_the_keyboard() {
    in_own_process("start_options");
}

#[gpui::test]
fn start_options(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("start_options") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: serde_json::Value| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    for (name, args) in [("space.new", json!({})), ("tab.new", json!({})), ("pane.split", json!({"direction":"right"})), ("terminal.open", json!({}))] {
        let mut args = args;
        args["env"] = json!({"PORT":"3000","TERM_PROGRAM":"mine"});
        assert_eq!(run(cx, name, args), json!({"ok":true}), "{name}");
        let (_, asked) = requests.try_iter().find(|(method, _)| method == "terminal.run").unwrap();
        assert_eq!((&asked["env"]["PORT"], &asked["env"]["TERM_PROGRAM"], &asked["env"]["COLORTERM"]), (&json!("3000"), &json!("mine"), &json!("truecolor")), "{name}");
        view.update_in(cx, |this, window, cx| this.run("pane.focus", json!({"pane":"w1:p1"}), window, cx));
    }
    for (env, why) in [(json!("PORT=3000"), "env is"), (json!({"PORT":3000}), "env is"), (json!({"A=B":"x"}), "env is"), (json!({"":"x"}), "env is")] {
        let answer = run(cx, "tab.new", json!({"env":env}));
        assert!(answer["error"].as_str().is_some_and(|e| e.contains(why)), "{answer}");
    }
    for ratio in [json!(0), json!(1), json!("half"), json!(-0.2)] {
        let answer = run(cx, "pane.split", json!({"direction":"right","ratio":ratio}));
        assert!(answer["error"].as_str().is_some_and(|e| e.contains("ratio is")), "{answer}");
    }
    let answer = run(cx, "pane.split", json!({"direction":"right","mod":"unused","env":{"A":"b"}}));
    assert!(answer["error"].as_str().is_some_and(|e| e.contains("env")), "{answer}");
    assert!(requests.try_iter().all(|(method, _)| method != "terminal.run"));

    // The pane that was there keeps a third, and the keyboard.
    run(cx, "pane.split", json!({"direction":"down","ratio":0.3,"focus":false}));
    view.update_in(cx, |this, _, _| {
        assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p1"));
        let pane = this.model.pane_of("t24").unwrap();
        let root = &this.model.tab("w1:t1").unwrap().root;
        let sizes: Vec<_> = root.parent_of(&pane).unwrap().children().iter().map(|c| c.size).collect();
        assert_eq!(sizes, [0.3f32, 0.7].map(|weight| Some(crate::layout::Size::Weight { weight })));
    });
    // A mod, the same way.
    let made = run(cx, "pane.split", json!({"pane":"w2:p1","direction":"right","mod":"unused","ratio":0.8,"focus":false}));
    view.update_in(cx, |this, _, _| {
        assert_eq!(this.model.focused_pane().as_deref(), Some("w1:p1"));
        let size = this.model.tab("w2:t1").unwrap().root.find(made["pane"].as_str().unwrap()).unwrap().size;
        assert!(matches!(size, Some(crate::layout::Size::Weight { weight }) if (weight - 0.2).abs() < 1e-5), "{size:?}");
    });
}

#[test]
fn a_program_starts_once_after_its_place_is_written() {
    in_own_process("one_start");
}

/// `taken`: another client got the pane id first, so the write is refused once.
#[gpui::test]
fn one_start(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("one_start") { return; }
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    let (send, calls) = std::sync::mpsc::channel();
    let taken = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (take, mut started) = (taken.clone(), 0);
    let core = crate::apc::with_test_rpc(move |request| {
        let (method, params) = (request["method"].as_str().unwrap().to_owned(), &request["params"]);
        if method == "doc.set" && params["name"] == apollo_layout::DOCUMENT { send.send("write".to_owned()).unwrap(); }
        if method == "doc.set" && params["name"] == apollo_layout::DOCUMENT && take.swap(false, std::sync::atomic::Ordering::SeqCst) {
            let mut documents = crate::apc::TEST_DOCUMENTS.lock().unwrap();
            let (version, value) = documents.get_mut(&(String::new(), apollo_layout::DOCUMENT.to_owned())).unwrap();
            let to = apollo_layout::Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None };
            let content = Box::new(apollo_layout::Pane::new(format!("theirs{started}")));
            let theirs = apollo_layout::Layout::read(value.clone()).unwrap().apply(&apollo_layout::Intent::Adopt { terminal: format!("theirs{started}"), content, to }).unwrap();
            (*version, *value) = (*version + 1, json!(theirs.layout));
            return Some(Err(json!({"message":"somebody else wrote it","data":{"kind":"conflict"}})));
        }
        Some(Ok(match method.as_str() {
            "terminal.run" => {
                started += 1;
                send.send(format!("run {}", params["labels"]["apollo.pane"].as_str().unwrap())).unwrap();
                json!({ "address": format!("t{started}") })
            }
            "terminal.kill" => { send.send(format!("kill {}", params["terminal"].as_str().unwrap())).unwrap(); json!({}) }
            _ => json!({}),
        }))
    });
    view.update_in(cx, |this, _, _| {
        this.core = core;
        this.documents.entry(String::new()).or_default().available = true;
        this.model.add_space("w1", "one", "", crate::model::Tab::new("w1:t1", "", "w1:p1", "t0"));
        this.seed_layouts();
        // As it comes from core: with the next free ids.
        let slot = this.documents.get_mut("").unwrap();
        let (layout, version) = (apollo_layout::Layout::read(json!(slot.shared.layout())).unwrap(), slot.shared.version);
        slot.shared.read(layout.clone(), version);
        crate::apc::TEST_DOCUMENTS.lock().unwrap().insert((String::new(), apollo_layout::DOCUMENT.to_owned()), (version, json!(layout)));
    });
    let split = |cx: &mut gpui::VisualTestContext, args: serde_json::Value| {
        view.update_in(cx, |this, window, cx| this.run_as("pane.split", args, false, window, cx));
        cx.run_until_parked();
        calls.try_iter().collect::<Vec<_>>()
    };
    assert_eq!(split(cx, json!({"direction":"right"})), ["write", "run w1:p2", "write"]);
    for argv in [json!([]), json!(["make"])] {
        taken.store(true, std::sync::atomic::Ordering::SeqCst);
        let told = split(cx, json!({"direction":"down","argv":argv}));
        let pane = if argv == json!([]) { "run w1:p4" } else { "run w1:p6" };
        assert_eq!(told, ["write", "write", pane, "write"], "it knows the pane that it got");
    }
    view.update_in(cx, |this, _, _| {
        let mut all = this.model.all_addresses();
        all.retain(|t| !t.starts_with("theirs"));
        all.sort();
        assert_eq!(all, ["t0", "t1", "t2", "t3"]);
        assert!(this.documents[""].shared.layout().pending.is_empty());
    });
}

#[test]
fn a_command_for_a_tab_or_a_pane_takes_the_id_of_nothing_else() {
    in_own_process("ids_of_their_own_kind");
}

#[gpui::test]
fn ids_of_their_own_kind(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("ids_of_their_own_kind") { return; }
    let (view, cx, requests) = with_spaces(cx);
    // Two panes on top of each other, beside a third: they have a container of their own.
    let made = view.update_in(cx, |this, window, cx| this.run_as("pane.split", json!({"pane":"w1:p2","direction":"down","mod":"unused","focus":false}), false, window, cx));
    let of = |this: &super::AppWindow| {
        let tabs: Vec<_> = this.model.tabs().map(|t| (t.id.clone(), t.name.clone(), t.settled, t.zoomed.clone(), t.root.panes().iter().map(|p| p.id.clone()).collect::<Vec<_>>())).collect();
        (tabs, this.model.focused_pane())
    };
    let (container, before) = view.update_in(cx, |this, _, _| (this.model.tab("w1:t1").unwrap().root.parent_of(made["pane"].as_str().unwrap()).unwrap().id.clone(), of(this)));
    assert_ne!(container, "w1:t1");
    let tab = [("tab.close", json!({"confirmed":true})), ("tab.close", json!({"keep_agents":true,"confirmed":true})), ("tab.rename", json!({"name":"x"})), ("tab.move", json!({"index":1})), ("tab.settle", json!({})), ("tab.unsettle", json!({})), ("tab.select", json!({}))];
    let pane = [("pane.close", json!({})), ("pane.focus", json!({})), ("pane.zoom", json!({})), ("pane.split", json!({"direction":"right"})), ("pane.split", json!({"direction":"right","mod":"unused"})), ("pane.rename", json!({"name":"x"})),
        ("pane.move", json!({"to":"tab"})), ("pane.swap", json!({"target":"w1:p1"})), ("pane.resize", json!({"direction":"right","share":0.3})), ("pane.info", json!({})), ("terminal.show", json!({"terminal":"t4"}))];
    // What it is a command for, and the ids of something else.
    for (commands, key, ids) in [(&tab[..], "id", vec!["w2:p1", "w1:p1", &container, "w2"]), (&pane[..], "pane", vec!["w2:t1", "w1:t1", &container])] {
        for (name, args) in commands { for id in &ids { for person in [false, true] {
            let mut args = args.clone();
            args[key] = json!(id);
            view.update_in(cx, |this, window, cx| {
                let answer = this.run_as(name, args.clone(), person, window, cx);
                assert!(answer["error"].is_string(), "{name} {args}: {answer}");
                assert!(of(this) == before && this.overlays.is_empty(), "{name} {args}");
            });
        } } }
    }
    cx.run_until_parked();
    assert!(requests.try_iter().all(|(method, _)| !matches!(method.as_str(), "terminal.kill" | "terminal.run")));
}

#[test]
fn a_tab_that_somebody_else_uses_by_now_does_not_close() {
    in_own_process("close_meets_another");
}

#[gpui::test]
fn close_meets_another(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("close_meets_another") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        answer
    };
    // Another window starts something in both tabs, and this one doesn't know it yet.
    let key = (String::new(), apollo_layout::DOCUMENT.to_owned());
    let (version, value) = crate::apc::TEST_DOCUMENTS.lock().unwrap()[&key].clone();
    let mut theirs = apollo_layout::Layout::read(value).unwrap();
    let to = apollo_layout::Spot::Beside { pane: "w1:p3".into(), split: apollo_layout::Split::Right, ratio: 0.5, before: false };
    theirs = theirs.apply(&apollo_layout::Intent::Adopt { terminal: "theirs".into(), content: Box::new(apollo_layout::Pane::new("theirs".into())), to }).unwrap().layout;
    crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(key, (version + 1, json!(theirs)));
    requests.try_iter().count();
    ANSWERS.lock().unwrap().push("conflict");
    run(cx, "tab.close", json!({"id":"w1:t2"}));
    run(cx, "tab.close", json!({"id":"w1:t1"}));
    let mut ended: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect();
    ended.sort();
    assert_eq!(ended, ["t1", "t2"], "not what somebody else works beside");
    view.update_in(cx, |this, _, _| {
        assert_eq!(this.model.all_addresses(), ["t3", "theirs", "t4", "box/t1"]);
        assert!(!this.closing_terminals.contains_key("t3"));
    });
}

#[test]
fn a_lost_answer_does_nothing_twice_and_a_no_for_good_blocks_nothing() {
    in_own_process("lost_answers");
}

#[gpui::test]
fn lost_answers(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("lost_answers") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let run = |cx: &mut gpui::VisualTestContext, answer: &'static str, name: &str, args| {
        // Each on its own: that a program is gone is written later.
        view.update_in(cx, |this, window, cx| this.flush_documents(false, window, cx));
        cx.run_until_parked();
        ANSWERS.lock().unwrap().push(answer);
        let said = view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        assert!(said.get("error").is_none(), "{name}: {said}");
        cx.run_until_parked();
        assert!(ANSWERS.lock().unwrap().is_empty());
        view.update_in(cx, |this, _, _| {
            assert!(this.documents[""].available);
            (this.model.all_addresses().join(" "), this.model.tabs().count())
        })
    };
    let ended = || requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    assert_eq!(run(cx, "lost", "pane.swap", json!({"pane":"w1:p1","target":"w1:p2"})), ("t2 t1 t3 t4 box/t1".into(), 4));
    assert_eq!(run(cx, "lost", "tab.new", json!({"space":"w1","mod":"unused"})).1, 5);
    assert_eq!(run(cx, "lost", "tab.close", json!({"id":"w1:t2"})), ("t2 t1 t4 box/t1".into(), 4));
    assert_eq!(ended(), ["t3"]);
    // Refused for good: the pane is there again, with its program.
    assert_eq!(run(cx, "invalid_params", "pane.close", json!({"pane":"w1:p1"})).0, "t2 t1 t4 box/t1");
    assert_eq!(ended(), [""; 0]);
    view.update_in(cx, |this, _, _| {
        assert!(!this.closing_terminals.contains_key("t1") && this.documents[""].shared.is_saved());
        assert!(this.overlays.iter().any(|o| o.kind == super::OverlayKind::Toast), "nobody else tells the person");
    });
}

#[test]
fn a_start_finds_its_machine_by_another_name_and_gives_up_when_it_is_gone() {
    in_own_process("start_on_a_renamed_machine");
}

#[gpui::test]
fn start_on_a_renamed_machine(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("start_on_a_renamed_machine") { return; }
    let (view, cx, requests) = with_spaces(cx);
    let list = |cx: &mut gpui::VisualTestContext, all: &[(&str, &str)]| view.update_in(cx, |this, window, cx| {
        this.documents_updated(Some(json!({"machines": all.iter().map(|(id, name)| json!({"id":id,"name":name,"state":"connected"})).collect::<Vec<_>>()})), Vec::new(), window, cx);
        for (_, name) in all { this.documents.get_mut(*name).unwrap().available = true; }
        this.sync(window, cx);
    });
    let split = |cx: &mut gpui::VisualTestContext, pane: &str| {
        let (reply, result) = std::sync::mpsc::channel();
        view.update_in(cx, |this, window, cx| this.handle(super::Request::Control { cmd: json!({"do":"pane.split","args":{"pane":pane,"direction":"right"}}), reply }, window, cx));
        result
    };
    // The machines that core was asked to do something on.
    let asked = |method: &str| requests.try_iter().filter(|(m, _)| m == method).map(|(_, p)| p["on"].as_str().or(p["terminal"].as_str()).unwrap_or_default().to_owned()).collect::<Vec<_>>();
    list(cx, &[("m1", "box")]);
    cx.run_until_parked();
    asked("");
    let answer = split(cx, "box/w1:p1");
    // It is called den now, and another machine box.
    list(cx, &[("m1", "den"), ("m2", "box")]);
    cx.run_until_parked();
    assert_eq!(asked("terminal.run"), ["m1"]);
    let started = answer.try_recv().unwrap();
    assert_eq!((&started["terminal"], started["pane"].as_str().map(|p| p.starts_with("den/w1:"))), (&json!("den/t20"), Some(true)), "{started}");
    // What is closed there ends there, whatever is called so by then.
    view.update_in(cx, |this, window, cx| { this.run_as("pane.close", json!({"pane":"den/w1:p1"}), false, window, cx); });
    list(cx, &[("m1", "hut"), ("m2", "den")]);
    cx.run_until_parked();
    assert_eq!(asked("terminal.kill"), ["m1/t1"]);
    // Gone before the start.
    let answer = split(cx, &format!("hut/{}", started["pane"].as_str().unwrap().trim_start_matches("den/")));
    list(cx, &[("m2", "hut")]);
    cx.run_until_parked();
    assert_eq!(asked("terminal.run"), [""; 0]);
    assert!(answer.try_recv().unwrap()["error"].is_string());
    view.update_in(cx, |this, _, _| assert!(!this.model.all_addresses().iter().any(|a| a.starts_with("hut/"))));
}

#[test]
fn a_window_that_closes_ends_the_command_that_is_about_to_start_over_it() {
    in_own_process("closes_before_its_popup");
}

#[gpui::test]
fn closes_before_its_popup(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("closes_before_its_popup") { return; }
    let (view, cx, requests) = with_spaces(cx);
    // A command over the tabs starts on a thread of its own.
    cx.executor().allow_parking();
    view.update_in(cx, |this, window, cx| assert_eq!(this.run_as("shell.run", json!({"line":"top"}), false, window, cx), json!({"ok":true})));
    let labels = requests.recv_timeout(std::time::Duration::from_secs(10)).unwrap().1["labels"].clone();
    let by: apollo_layout::Writer = serde_json::from_str(labels["apollo.popup"].as_str().unwrap()).unwrap();
    assert_eq!(by.pid, std::process::id());
    view.update_in(cx, |this, window, cx| this.drain_documents(window, cx));
    let ended: Vec<_> = requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, p)| p["terminal"].clone()).collect();
    assert_eq!(ended, [json!("t20")]);
}

#[test]
fn a_command_over_the_tab_belongs_to_its_machine_whatever_that_is_called() {
    in_own_process("popup_on_a_renamed_machine");
}

#[gpui::test]
fn popup_on_a_renamed_machine(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("popup_on_a_renamed_machine") { return; }
    let (view, cx, requests) = with_spaces(cx);
    // A command over the tabs starts on a thread of its own.
    cx.executor().allow_parking();
    let list = |cx: &mut gpui::VisualTestContext, all: &[(&str, &str)]| {
        view.update_in(cx, |this, window, cx| {
            this.documents_updated(Some(json!({"machines": all.iter().map(|(id, name)| json!({"id":id,"name":name,"state":"connected"})).collect::<Vec<_>>()})), Vec::new(), window, cx);
            for (_, name) in all { this.documents.get_mut(*name).unwrap().available = true; }
            this.sync(window, cx);
        });
        cx.run_until_parked();
    };
    let over = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.overlays.iter().find(|o| o.id == "shell-popup").map(|o| {
        let layout = o.layout.as_ref().unwrap();
        (layout.terminals()[0].terminal().unwrap().to_owned(), json!(layout).to_string().matches("/t2").count())
    }));
    let open = |cx: &mut gpui::VisualTestContext, space: &str| {
        view.update_in(cx, |this, window, cx| {
            this.run("space.select", json!({"id":space}), window, cx);
            assert_eq!(this.run_as("shell.run", json!({"line":"top"}), false, window, cx), json!({"ok":true}));
        });
        let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
        loop {
            cx.run_until_parked();
            if let Some(shown) = over(cx) { return shown.0; }
            assert!(std::time::Instant::now() < end, "it never came");
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    let asked = |method: &str, key: &str| requests.try_iter().filter(|(m, _)| m == method).map(|(_, p)| p[key].as_str().unwrap_or_default().to_owned()).collect::<Vec<_>>();
    list(cx, &[("m1", "box")]);
    assert_eq!(open(cx, "box/w1"), "box/t20");
    assert_eq!(asked("terminal.run", "on"), ["m1"]);
    // It is called den now, and another machine box.
    list(cx, &[("m1", "den"), ("m2", "box")]);
    assert_eq!(over(cx), Some(("den/t20".into(), 2)), "what is typed there goes to the same program");
    view.update_in(cx, |this, window, cx| this.close_overlay("shell-popup", window, cx));
    cx.run_until_parked();
    assert_eq!(asked("terminal.kill", "terminal"), ["m1/t20"]);
    // Kept, it is a tab there, and goes on.
    assert_eq!(open(cx, "den/w1"), "den/t21");
    list(cx, &[("m1", "hut"), ("m2", "den")]);
    view.update_in(cx, |this, window, cx| {
        this.live.insert("hut/t21".into(), json!({"address":"hut/t21","state":"live","labels":{}}));
        this.run("terminal.keep", json!({"terminal":"hut/t21"}), window, cx);
        this.close_overlay("shell-popup", window, cx);
        assert!(this.model.pane_of("hut/t21").is_some());
    });
    cx.run_until_parked();
    assert_eq!(asked("terminal.kill", "terminal"), [""; 0]);
    // The window closes after the next change of names, and before it had a look at them.
    open(cx, "hut/w1");
    list(cx, &[("m1", "cabin"), ("m2", "hut")]);
    view.update_in(cx, |this, window, cx| this.drain_documents(window, cx));
    assert_eq!(asked("terminal.kill", "terminal"), ["m1/t22"]);
}

#[test]
fn a_late_answer_about_a_terminal_counts_only_for_the_machine_that_was_asked() {
    in_own_process("late_answer_about_a_terminal");
}

#[gpui::test]
fn late_answer_about_a_terminal(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("late_answer_about_a_terminal") { return; }
    let (view, cx, _) = with_spaces(cx);
    let (send, requests) = std::sync::mpsc::channel();
    let core = crate::apc::with_test_rpc(move |request| {
        let (method, terminal) = (request["method"].as_str().unwrap().to_owned(), request["params"]["terminal"].as_str().unwrap_or_default().to_owned());
        let answer = if method == "terminal.get" { Err(json!({"message":"no such terminal","data":{"kind":"not_found"}})) } else { Ok(json!({})) };
        let _ = send.send((method, terminal));
        Some(answer)
    });
    view.update_in(cx, |this, window, cx| {
        this.core = core;
        this.documents_updated(Some(json!({"machines":[{"id":"m1","name":"box","state":"connected"}]})), Vec::new(), window, cx);
        this.documents.get_mut("box").unwrap().available = true;
        this.born.borrow_mut().clear();
        // t2 is gone here, and t1 on box.
        for gone in ["t2", "box/t1"] { this.live.remove(gone); }
        this.tend_terminals(true, window, cx);
        assert!(this.checking_closed);
        // Another machine is called box when that is answered, and has the same ids.
        this.documents_updated(Some(json!({"machines":[{"id":"m1","name":"den","state":"connected"},{"id":"m2","name":"box","state":"connected"}]})), Vec::new(), window, cx);
        this.model.add_space("box/w1", "other", "/srv", crate::model::Tab::new("box/w1:t1", "", "box/w1:p1", "box/t1"));
        this.model.space_mut("box/w1").unwrap().machine = Some("box".into());
        for name in ["box", "den"] { this.documents.get_mut(name).unwrap().available = true; }
        this.seed_layouts();
        for there in ["box/t1", "den/t1"] { this.live.insert(there.into(), json!({"address":there,"state":"live","labels":{}})); }
    });
    cx.run_until_parked();
    let asked: Vec<_> = requests.try_iter().collect();
    let of = |method: &str| { let mut all: Vec<_> = asked.iter().filter(|(m, _)| m == method).map(|(_, t)| t.as_str()).collect(); all.sort(); all };
    assert_eq!(of("terminal.get"), ["m1/t1", "t2"]);
    assert_eq!(of("terminal.kill"), [""; 0], "core doesn't know it: there is nothing to end");
    view.update_in(cx, |this, _, _| {
        let mut all = this.model.all_addresses();
        all.sort();
        assert_eq!(all, ["box/t1", "den/t1", "t1", "t3", "t4"]);
        for name in ["", "box"] { assert!(this.documents[name].shared.layout().closing.is_empty()); }
    });
}

#[test]
fn a_place_is_written_before_core_hears_what_goes_with_it() {
    in_own_process("place_before_lifetime");
}

#[gpui::test]
fn place_before_lifetime(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("place_before_lifetime") { return; }
    let (view, cx, _) = with_spaces(cx);
    let (send, requests) = std::sync::mpsc::channel();
    let core = crate::apc::with_test_rpc(move |request| {
        let (method, params) = (request["method"].as_str().unwrap(), &request["params"]);
        let terminal = params["terminal"].as_str().unwrap_or_default();
        let answer = match method {
            "doc.set" if params["name"] == apollo_layout::DOCUMENT && ANSWERS.lock().unwrap().pop().is_some() => Err(json!({"message":"too large","data":{"kind":"invalid_params"}})),
            "terminal.get" if terminal == "t9" => Ok(json!({"address":"t9","keep":false,"labels":{"apollo.popup":"{}"}})),
            "terminal.get" => Ok(json!({"address":terminal,"keep":true,"labels":{"apollo.untied":"1"}})),
            _ => Ok(json!({})),
        };
        let what = match method {
            "doc.set" if params["name"] == apollo_layout::DOCUMENT => format!("write {}", if answer.is_ok() { apollo_layout::Layout::read(params["value"].clone()).unwrap().panes().filter_map(|(.., p)| p.terminal.clone()).collect::<Vec<_>>().join(" ") } else { "refused".into() }),
            "terminal.keep" => format!("keep {terminal} {}", params["keep"]),
            "terminal.label" if params["labels"]["apollo.popup"].is_string() || params["labels"]["apollo.untied"].is_string() => format!("label {terminal}"),
            _ => return Some(answer),
        };
        let _ = send.send(what);
        Some(answer)
    });
    view.update_in(cx, |this, _, _| {
        this.core = core;
        this.live.insert("t9".into(), json!({"address":"t9","state":"live","labels":{"apollo.popup":"{}"}}));
    });
    let run = |cx: &mut gpui::VisualTestContext, name: &str, terminal: &str| {
        let answer = view.update_in(cx, |this, window, cx| this.run_as(name, json!({"terminal":terminal}), false, window, cx));
        assert_eq!(answer["pending"], true, "{answer}");
        cx.run_until_parked();
        requests.try_iter().collect::<Vec<_>>()
    };
    let shown = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.model.all_addresses());
    assert_eq!(run(cx, "terminal.park", "t2"), ["write t1 t3 t4", "keep t2 false", "label t2"]);
    assert_eq!(run(cx, "terminal.keep", "t9"), ["write t1 t9 t3 t4", "keep t9 true", "label t9"]);
    assert_eq!(run(cx, "terminal.park", "t9")[..2], ["write t1 t3 t4", "keep t9 false"]);
    // Core never takes that place: it ends with its window, as before.
    ANSWERS.lock().unwrap().push("invalid_params");
    assert_eq!(run(cx, "terminal.keep", "t9"), ["write refused"]);
    assert_eq!(shown(cx), ["t1", "t3", "t4", "box/t1"]);
    view.update_in(cx, |this, _, _| assert!(this.changing_terminals.is_empty() && this.documents[""].shared.is_saved()));
    // Its machine is called den when core answers, and another one box.
    view.update_in(cx, |this, window, cx| {
        let listed = |all: &[(&str, &str)]| -> Option<Value> { Some(json!({"machines": all.iter().map(|(id, name)| json!({"id":id,"name":name,"state":"connected"})).collect::<Vec<_>>()})) };
        this.documents_updated(listed(&[("m1", "box")]), Vec::new(), window, cx);
        this.documents.get_mut("box").unwrap().available = true;
        assert_eq!(this.run_as("terminal.park", json!({"terminal":"box/t1"}), false, window, cx)["pending"], true);
        this.documents_updated(listed(&[("m1", "den"), ("m2", "box")]), Vec::new(), window, cx);
        this.model.add_space("box/w1", "other", "/srv", crate::model::Tab::new("box/w1:t1", "", "box/w1:p1", "box/t1"));
        this.model.space_mut("box/w1").unwrap().machine = Some("box".into());
        for name in ["box", "den"] { this.documents.get_mut(name).unwrap().available = true; }
        this.seed_layouts();
    });
    cx.run_until_parked();
    let asked: Vec<_> = requests.try_iter().filter(|what| what.contains("/t1")).collect();
    assert_eq!(asked, ["keep m1/t1 false", "label m1/t1"]);
    assert_eq!(shown(cx), ["t1", "t3", "t4", "box/t1"]);
    view.update_in(cx, |this, _, _| assert!(this.changing_terminals.is_empty()));
}

#[test]
fn a_notice_about_lost_typing_names_its_pane_and_goes_there() {
    in_own_process("not_sent");
}

#[gpui::test]
fn not_sent(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("not_sent") { return; }
    let (view, cx, _requests) = with_machines(cx);
    view.update_in(cx, |this, window, cx| {
        for (address, name) in [("t2", "Cart tests"), ("box/t1", "Orders API")] { this.model.names.insert(address.into(), crate::model::Names { short: name.into(), agent: name.into(), ..Default::default() }); }
        this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx);
    });
    cx.run_until_parked();
    for (address, pane, name) in [("t2", "w1:p2", "Cart tests"), ("box/t1", "box/w1:p1", "Orders API")] {
        // From the terminal itself, which is in another tab than the one in front.
        view.update_in(cx, |this, _, cx| { let term = this.terms[pane].view.clone(); assert_eq!(this.terms[pane].address, address); term.update(cx, |_, cx| cx.emit(crate::terminal::TerminalEvent::NotSent { last: std::time::Instant::now(), is_over: true, told: false })); });
        cx.run_until_parked();
        view.update_in(cx, |this, window, cx| {
            let note = this.overlays.iter().rev().find(|o| o.kind == super::OverlayKind::Toast).unwrap().instance.as_ref().unwrap().props.clone();
            assert_eq!(note["title"], format!("Not sent to {name}"), "{note}");
            assert!(this.model.focused_pane().as_deref() != Some(pane));
            let action = note["action"].clone();
            this.run(action["name"].as_str().unwrap(), action["args"].clone(), window, cx);
            assert_eq!(this.model.focused_pane().as_deref(), Some(pane));
        });
    }
    // Its pane is gone by the click, and it runs on: it opens over the tab.
    view.update_in(cx, |this, window, cx| {
        this.live.insert("t2".into(), json!({"address":"t2","state":"live","labels":{}}));
        this.not_sent("t2", window, cx);
        let action = this.overlays.iter().rev().find(|o| o.kind == super::OverlayKind::Toast).unwrap().instance.as_ref().unwrap().props["action"].clone();
        this.model.remove_pane("w1:p2");
        let answer = this.run_as(action["name"].as_str().unwrap(), action["args"].clone(), true, window, cx);
        assert!(answer["error"].is_null(), "{answer}");
        assert!(this.overlays.iter().any(|o| o.id == super::PEEK));
        this.close_overlay(super::PEEK, window, cx);
    });
    // Another machine gets the name meanwhile, and has the same ids: a click goes to the one it was about, by then.
    view.update_in(cx, |this, window, cx| {
        let list = |this: &mut super::AppWindow, all: &[(&str, &str)], window: &mut gpui::Window, cx: &mut gpui::Context<super::AppWindow>| {
            this.documents_updated(Some(json!({"machines": all.iter().map(|(id, name)| json!({"id":id,"name":name,"state":"connected"})).collect::<Vec<_>>()})), Vec::new(), window, cx);
            this.sync(window, cx);
        };
        let toast = |this: &super::AppWindow| this.overlays.iter().rev().find(|o| o.kind == super::OverlayKind::Toast).unwrap().instance.as_ref().unwrap().props.clone();
        for address in ["box/t1", "zeta/t1"] { this.live.insert(address.into(), json!({"address":address,"state":"live","labels":{}})); }
        this.model.agents.insert("box/t1".into(), crate::model::Agent { word: Some("blocked".into()), running: true, ..Default::default() });
        this.not_sent("box/t1", window, cx);
        let lost = toast(this)["action"].clone();
        this.alert("box/t1", crate::model::Alert::Blocked, false, window, cx);
        let asks = toast(this)["action"].clone();
        this.live.get_mut("box/t1").unwrap()["missing_folder"] = json!("/srv/gone");
        this.tell_missing_folders(window, cx);
        let waits = toast(this)["action"].clone();
        assert_eq!(waits["name"], "terminal.start_again");
        list(this, &[("id-zeta", "box"), ("id-box", "zeta")], window, cx);
        for action in [&lost, &asks] {
            this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx);
            this.run(action["name"].as_str().unwrap(), action["args"].clone(), window, cx);
            assert_eq!(this.model.focused_pane().as_deref(), Some("zeta/w1:p1"), "{action}");
        }
        assert_eq!(this.terminal_called(waits["args"]["terminal"].as_str().unwrap()), Ok(Some("zeta/t1".into())));
        // The key for the last alert goes there, too, and takes its message away.
        this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx);
        this.live.insert("zeta/t1".into(), json!({"address":"zeta/t1","state":"live","labels":{}}));
        this.model.agents.insert("zeta/t1".into(), crate::model::Agent { word: Some("blocked".into()), running: true, ..Default::default() });
        this.run("agent.alert", json!({}), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("zeta/w1:p1"));
        assert!(!this.overlays.iter().any(|o| o.instance.as_ref().is_some_and(|i| i.props["action"] == asks)));
        // Its machine is gone: that is said, and nobody else is gone to.
        list(this, &[("id-zeta", "box")], window, cx);
        this.live.insert("box/t1".into(), json!({"address":"box/t1","state":"live","labels":{}}));
        this.run("pane.focus", json!({"pane":"w2:p1"}), window, cx);
        this.run(lost["name"].as_str().unwrap(), lost["args"].clone(), window, cx);
        assert_eq!(this.model.focused_pane().as_deref(), Some("w2:p1"));
        let said = toast(this);
        assert!(said["body"].as_str().unwrap().contains("not there any more") && !said.to_string().contains("id-box"), "{said}");
        list(this, &[("id-zeta", "zeta"), ("id-box", "box")], window, cx);
    });
    // One that only is looked at, without a pane, has no place of its own.
    view.update_in(cx, |this, window, cx| {
        this.model.add_space("box/w1", "there", "/srv", crate::model::Tab::new("box/w1:t1", "", "box/w1:p1", "box/t1"));
        this.model.space_mut("box/w1").unwrap().machine = Some("box".into());
        this.live.insert("t8".into(), json!({"address":"t8","state":"live","parent":"t1","labels":{}}));
        this.not_sent("t8", window, cx);
        let note = this.overlays.iter().rev().find(|o| o.kind == super::OverlayKind::Toast).unwrap().instance.as_ref().unwrap().props.clone();
        // It stands where its starter does. One that got a pane stands there, and not with its starter.
        let home = this.place_of("t1").unwrap();
        assert!(note["body"].as_str().unwrap().starts_with(&format!("{home}: What you typed")), "{note}");
        let own = this.place_of("box/t1").unwrap();
        assert_ne!(own, home);
        this.live.insert("box/t1".into(), json!({"address":"box/t1","state":"live","parent":"t1","labels":{}}));
        this.not_sent("box/t1", window, cx);
        let note = this.overlays.iter().rev().find(|o| o.kind == super::OverlayKind::Toast).unwrap().instance.as_ref().unwrap().props.clone();
        assert!(note["body"].as_str().unwrap().starts_with(&format!("{own}: What you typed")), "{note}");
    });
}
