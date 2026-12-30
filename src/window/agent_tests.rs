/// A window with an agent (t1) and a shell (t2) beside it, an agent t1 started (t3, no pane), and an
/// agent in a tab of its own (t9). What core is asked goes to the receiver.
fn with_a_child<'a>(cx: &'a mut gpui::TestAppContext, mod_name: &str, main_js: &str, layout: serde_json::Value) -> (gpui::Entity<super::AppWindow>, &'a mut gpui::VisualTestContext, std::sync::mpsc::Receiver<(String, serde_json::Value)>) {
    use serde_json::json;
    let (view, cx) = open_window(cx, mod_name, main_js, layout);
    let (send, requests) = std::sync::mpsc::channel();
    let core = crate::apc::with_test_rpc(move |request| { let _ = send.send((request["method"].as_str().unwrap().to_owned(), request["params"].clone())); Some(Ok(json!({}))) });
    let terminal = |address: &str, parent: serde_json::Value, argv: &str| json!({"address":address,"parent":parent,"state":"live","title":address,"labels":{},"created_ms":1,
        "status":if argv == "zsh" { json!(null) } else { json!({"state":"working","app":"claude-code"}) },"foreground":{"argv":[argv]}});
    view.update_in(cx, |this, window, cx| {
        this.core = core;
        this.model.add_space("s", "local", "", crate::model::Tab::new("t", "", "p", "t1"));
        this.model.split("p", crate::layout::Axis::Row, "p2", "t2");
        this.model.add_tab_unselected("s", crate::model::Tab::new("u", "", "p9", "t9"));
        this.model.focus_pane("p");
        this.documents.entry(String::new()).or_default().available = true;
        this.terminals_listed(json!({"terminals":[terminal("t1", json!(null), "claude"), terminal("t2", json!(null), "zsh"), terminal("t3", json!("t1"), "claude"), terminal("t9", json!(null), "claude")]}), window, cx);
    });
    cx.run_until_parked();
    (view, cx, requests)
}

#[test]
fn closing_what_is_in_front_closes_a_childs_view_and_ends_nothing() {
    in_own_process("close_child_view");
}

#[gpui::test]
fn close_child_view(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("close_child_view") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let over = |this: &super::AppWindow| this.overlays.iter().any(|o| o.id == super::PEEK);
    // Nothing ended, and every pane is there.
    let whole = |cx: &mut gpui::VisualTestContext, what: &str| {
        cx.run_until_parked();
        assert!(!requests.try_iter().any(|(method, _)| method == "terminal.kill"), "{what} ended something");
        view.update_in(cx, |this, _, _| assert_eq!(["p", "p2", "p9"].map(|p| this.model.address_of(p)), ["t1", "t2", "t9"].map(|t| Some(t.to_owned())), "{what}"));
    };
    for name in ["pane.close", "tab.close"] {
        for by in ["a key", "a mod", "a script"] {
            view.update_in(cx, |this, window, cx| {
                this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
                assert!(over(this));
                match by {
                    "a key" => this.run_action(name, window, cx),
                    // The palette, and what else runs `run(name)`.
                    "a mod" => this.handle(super::Request::Run { name: name.into(), args: json!({}) }, window, cx),
                    _ => assert_eq!(this.run_as(name, json!({}), false, window, cx), json!({"ok":true})),
                }
                assert!(!over(this), "{name} by {by}");
            });
            whole(cx, &format!("{name} by {by}"));
        }
    }
    // Shown in its starter's pane: the starter is there again.
    for (name, args, person) in [("pane.close", json!({}), false), ("pane.close", json!({}), true), ("tab.close", json!({}), true), ("pane.close", json!({"pane":"p"}), true)] {
        view.update_in(cx, |this, window, cx| {
            this.run_as("terminal.show", json!({"terminal":"t3","pane":"p"}), person, window, cx);
            assert_eq!(this.agent_in("p").as_deref(), Some("t3"));
            this.run_as(name, args, person, window, cx);
            assert_eq!(this.agent_in("p").as_deref(), Some("t1"));
        });
        whole(cx, name);
    }
    // In a block that shows the chosen agent, too.
    view.update_in(cx, |this, window, cx| {
        this.chrome = serde_json::from_value(json!({"id":"test","type":"column","children":[{"id":"one","type":"block","content":{"agent":"focused"}}]})).unwrap();
        this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
        assert_eq!(this.shown_child().as_deref(), Some("t3"));
        this.run("pane.close", json!({}), window, cx);
        assert_eq!((this.shown_child(), this.shown_agent().as_deref()), (None, Some("t1")));
        this.chrome = serde_json::from_value(json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]})).unwrap();
    });
    whole(cx, "pane.close in an agent block");
    // What a script names closes, also behind a view.
    view.update_in(cx, |this, window, cx| {
        this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
        this.run_as("pane.close", json!({"pane":"p2"}), false, window, cx);
        assert!(over(this) && this.model.address_of("p2").is_none());
    });
    cx.run_until_parked();
    assert!(requests.try_iter().any(|(method, params): (_, Value)| method == "terminal.kill" && params["terminal"] == "t2"));
}

#[test]
fn going_somewhere_closes_the_view_of_a_child() {
    in_own_process("go_from_child_view");
}

#[gpui::test]
fn go_from_child_view(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("go_from_child_view") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let over = |this: &super::AppWindow| this.overlays.iter().any(|o| o.id == super::PEEK);
    // The tab the view is over, and another one: each is there, with the keyboard.
    for (tab, pane) in [("t", "p"), ("u", "p9")] {
        view.update_in(cx, |this, window, cx| {
            this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
            this.run("tab.select", json!({"id":tab}), window, cx);
            assert_eq!((over(this), this.model.active_tab().unwrap().id.as_str()), (false, tab));
            assert!(this.terms[pane].focus.is_focused(window), "{pane} is typed into");
        });
    }
    view.update_in(cx, |this, window, cx| {
        // To a child, as the picker goes there.
        this.run("tab.select", json!({"id":"t"}), window, cx);
        this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
        assert!(over(this));
        // What a script shows doesn't take the view away from the person.
        this.run_as("tab.select", json!({"id":"u"}), false, window, cx);
        assert!(over(this));
        this.run("overlay.close", json!({}), window, cx);

        // The pane's header: a click on it leaves the child there. Any other way to the pane brings its own agent back.
        this.run("terminal.show", json!({"terminal":"t3","pane":"p"}), window, cx);
        this.run("pane.focus", json!({"pane":"p","terminal":"t3"}), window, cx);
        assert_eq!(this.agent_in("p").as_deref(), Some("t3"));
        this.run("pane.focus", json!({"pane":"p","terminal":"t1"}), window, cx);
        assert_eq!(this.agent_in("p").as_deref(), Some("t1"));
        this.run("terminal.show", json!({"terminal":"t3","pane":"p"}), window, cx);
        this.run("pane.focus", json!({"pane":"p"}), window, cx);
        assert_eq!(this.agent_in("p").as_deref(), Some("t1"));
    });
}

#[test]
fn one_click_goes_from_a_childs_view_to_the_card_under_it() {
    in_own_process("click_through");
}

#[gpui::test]
fn click_through(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use gpui::{Modifiers, MouseButton, point, px};
    if !running_alone("click_through") { return; }
    // Cards of 100 px as the shipped lists name them, a row for a space, and one of a fold at the bottom.
    let list = r#"import { View, div } from "gpui-kit"; import { agents, run } from "apollo";
        const row = (id, name, args) => div().id(id).h(100).w_full().on_click(() => run(name, args));
        export default class extends View { render() { return div().size_full()
            .children(agents().filter(a => a.pane).map(a => row(`agent-${a.address}`, "agent.focus", { terminal: a.address })))
            .child(row("space-s", "tab.select", { id: "u" })).child(row("agent-section-t9", "tab.select", { id: "u" })); } }"#;
    let (view, cx, _requests) = with_a_child(cx, "agents", list, json!({"id":"test","type":"row","children":[
        {"id":"list","type":"block","size":{"px":60},"content":{"mod":"agents"}}, {"id":"main","type":"block","content":{"tab":"active"}},
    ]}));
    let click = |cx: &mut gpui::VisualTestContext, down: (f32, f32), up: (f32, f32), between: bool| {
        view.update_in(cx, |this, window, cx| { this.run("tab.select", json!({"id":"t"}), window, cx); this.run("agent.focus", json!({"terminal":"t3"}), window, cx); });
        cx.run_until_parked();
        cx.simulate_mouse_down(point(px(down.0), px(down.1)), MouseButton::Left, Modifiers::default());
        // The list changes under the pointer: t9 comes first now.
        if between { view.update_in(cx, |this, window, cx| { this.run_as("tab.move", json!({"id":"u","index":1}), false, window, cx); }); }
        cx.run_until_parked();
        cx.simulate_mouse_up(point(px(up.0), px(up.1)), MouseButton::Left, Modifiers::default());
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_millis(60));
        cx.run_until_parked();
        view.update_in(cx, |this, _, _| (this.overlays.iter().any(|o| o.id == super::PEEK), this.model.active_tab().unwrap().id.clone()))
    };
    // Beside the view, over the tab: it closes, and nothing under it gets the click. On a card: on to that agent.
    assert_eq!(click(cx, (80., 300.), (80., 300.), false), (false, "t".into()));
    assert_eq!(click(cx, (30., 150.), (30., 150.), false), (false, "u".into()));
    // Nothing else in the list gets it, and no card that was only near the release.
    for (down, up) in [((30., 250.), (30., 250.)), ((30., 350.), (30., 350.)), ((30., 250.), (30., 150.)), ((30., 150.), (80., 300.))] {
        assert_eq!(click(cx, down, up, false), (false, "t".into()), "{down:?} to {up:?}");
    }
    // The card that was pressed, wherever the list has it by now.
    assert_eq!(click(cx, (30., 150.), (30., 150.), true), (false, "u".into()));
}

#[test]
fn a_new_terminal_has_the_names_of_its_pane_and_space_from_its_start() {
    in_own_process("launch_names");
}

#[gpui::test]
fn launch_names(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("launch_names") { return; }
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    let (send, requests) = std::sync::mpsc::channel();
    let mut last = 0;
    let core = crate::apc::with_test_rpc(move |request| {
        if request["method"] != "terminal.run" { return Some(Ok(json!({}))); }
        send.send(request["params"]["labels"].clone()).unwrap();
        last += 1;
        Some(Ok(json!({"address":format!("t{last}")})))
    });
    view.update_in(cx, |this, _, _| {
        this.core = core;
        this.documents.entry(String::new()).or_default().available = true;
    });
    for (name, args, pane, space) in [
        ("space.new", json!({"folder":"/src/storefront"}), "storefront #1", "storefront"),
        ("tab.new", json!({"name":"release"}), "storefront #2", "storefront"),
        ("pane.split", json!({"direction":"right"}), "storefront #3", "storefront"),
        ("space.new", json!({"name":"店面","folder":"/src/storefront"}), "店面 #1", "店面"),
    ] {
        view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        let labels = requests.try_recv().unwrap();
        assert_eq!((labels["apollo.pane-name"].as_str(), labels["apollo.space-name"].as_str()), (Some(pane), Some(space)), "{name}: {labels}");
        // As the window calls it once it is there.
        view.update_in(cx, |this, _, _| {
            let space = this.model.active_space().unwrap();
            let id = labels["apollo.launch"].as_str().unwrap();
            let node = space.tabs.iter().find_map(|t| t.root.find(id)).unwrap();
            assert_eq!(this.model.pane_name(space, node, "/"), pane);
        });
    }
}

#[test]
fn a_tab_the_app_named_shows_its_agents_name() {
    in_own_process("automatic_tab_names");
}

#[gpui::test]
fn automatic_tab_names(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("automatic_tab_names") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    let mut last = 20;
    let core = crate::apc::with_test_rpc(move |request| Some(Ok(if request["method"] == "terminal.run" { last += 1; json!({"address":format!("t{last}")}) } else { json!({}) })));
    view.update_in(cx, |this, _, _| this.core = core);
    // Kept as a tab, or opened without a name, it is called after its program; whoever gives a name names it.
    for (name, args, called, automatic) in [
        ("terminal.keep", json!({"terminal":"t3"}), "Claude Code", true),
        ("terminal.open", json!({"argv":["claude"]}), "claude", true),
        ("terminal.open", json!({"argv":["claude"],"name":"claude"}), "claude", false),
        ("tab.new", json!({"argv":["claude"],"name":"claude"}), "claude", false),
    ] {
        view.update_in(cx, |this, window, cx| this.run_as(name, args, true, window, cx));
        cx.run_until_parked();
        view.update_in(cx, |this, _, _| {
            let tab = this.model.active_tab().unwrap();
            assert_eq!((tab.name.as_str(), tab.automatic), (called, automatic), "{name}");
        });
    }
    // Every window knows, and a name typed later is the person's.
    view.update_in(cx, |this, window, cx| {
        let of = |this: &super::AppWindow| this.model.tabs().map(|t| t.automatic).collect::<Vec<_>>();
        let before = of(this);
        let text = serde_json::to_string(&crate::mirror::Document::capture(&this.model, None)).unwrap();
        serde_json::from_str::<crate::mirror::Document>(&text).unwrap().replace(&mut this.model, None);
        assert_eq!((of(this), before.iter().filter(|a| **a).count()), (before, 2));
        let tab = this.model.tabs().find(|t| t.automatic).unwrap().id.clone();
        this.run_as("tab.rename", json!({"id":tab,"name":"Claude Code"}), true, window, cx);
        assert!(!this.model.tab(&tab).unwrap().automatic);
    });
}
