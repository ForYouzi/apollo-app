/// A window with an agent (t1) and a shell (t2) beside it, an agent t1 started (t3, no pane), and an
/// agent in a tab of its own (t9). What core is asked goes to the receiver.
fn with_a_child<'a>(cx: &'a mut gpui::TestAppContext, mod_name: &str, main_js: &str, layout: serde_json::Value) -> (gpui::Entity<super::AppWindow>, &'a mut gpui::VisualTestContext, std::sync::mpsc::Receiver<(String, serde_json::Value)>) {
    use serde_json::json;
    let (view, cx) = open_window(cx, mod_name, main_js, layout);
    let (send, requests) = std::sync::mpsc::channel();
    let core = crate::apc::with_test_rpc(move |request| { let _ = send.send((request["method"].as_str().unwrap().to_owned(), request["params"].clone())); Some(Ok(json!({}))) });
    let terminal = |address: &str, parent: serde_json::Value, argv: &str| json!({"address":address,"parent":parent,"state":"live","title":address,"labels":{},"created_ms":1,
        "status":if argv == "zsh" { json!(null) } else { json!({"state":if parent.is_null() { "working" } else { "idle" },"app":"claude-code"}) },"foreground":{"argv":[argv]}});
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
        // As a click on the starter's card, so the picker and the keys that go to it.
        for (name, args) in [("pane.focus", json!({"pane":"p"})), ("agent.focus", json!({"terminal":"t1"})), ("agent.select", json!({"index":1}))] {
            this.run("terminal.show", json!({"terminal":"t3","pane":"p"}), window, cx);
            this.run(name, args, window, cx);
            assert_eq!(this.agent_in("p").as_deref(), Some("t1"), "{name}");
            assert!(this.terms["p"].focus.is_focused(window), "{name}");
        }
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
    use serde_json::{Value, json};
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
    for (name, args, given, order) in [
        ("space.new", json!({"folder":"/src/storefront"}), [Value::Null, Value::Null], "1.1"),
        ("tab.new", json!({"name":"release"}), [Value::Null, "release".into()], "2.1"),
        ("pane.split", json!({"direction":"right"}), [Value::Null, "release".into()], "2.2"),
        ("space.new", json!({"name":"店面","folder":"/src/storefront"}), ["店面".into(), Value::Null], "1.1"),
    ] {
        view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
        cx.run_until_parked();
        let labels = requests.try_recv().unwrap();
        // Core names it by these. What nobody named has no label, so core knows that.
        assert_eq!(["apollo.given-space", "apollo.given-tab"].map(|label| labels[label].clone()), given, "{name}: {labels}");
        assert_eq!((&labels["apollo.order"], &labels["apollo.given-pane"]), (&json!(order), &Value::Null), "{name}: {labels}");
        for old in ["apollo.pane-name", "apollo.space-name", "where"] { assert_eq!(labels[old], Value::Null, "{name}: {old}"); }
    }
    // Two at once, in one space: the second counts the one that is on its way.
    view.update_in(cx, |this, window, cx| for name in ["one", "two"] { this.run_as("tab.new", json!({"name":name}), false, window, cx); });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| { this.run_as("tab.new", json!({"name":"three"}), false, window, cx); });
    cx.run_until_parked();
    // They are asked for with the name that was free, and get their own once they are there.
    view.update_in(cx, |this, _, _| {
        let space = this.model.active_space().unwrap();
        let mut names: Vec<_> = space.tabs.iter().flat_map(|t| t.root.panes()).map(|p| this.model.default_pane_name(space, p, "/")).collect();
        names.sort();
        assert_eq!(names, ["店面 #1", "店面 #2", "店面 #3", "店面 #4"]);
    });
}

#[test]
fn a_peek_has_a_field_whose_text_goes_to_the_agent() {
    in_own_process("peek_field");
}

#[gpui::test]
fn peek_field(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("peek_field") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let (send, sent) = std::sync::mpsc::channel();
    // It refuses a text that says so.
    let core = crate::apc::with_test_rpc(move |request| {
        if request["method"] != "terminal.send" { return Some(Ok(json!({}))); }
        send.send(request["params"].clone()).unwrap();
        let refused = |kind: &str| Err(json!({ "message": format!("t3 is {kind}"), "data": { "kind": kind } }));
        Some(match request["params"]["text"].as_str().unwrap() { "too late" => refused("blocked"), "nobody there" => refused("finished"), _ => Ok(json!({})) })
    });
    view.update_in(cx, |this, _, _| this.core = core);
    let open = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, window, cx| { this.run_as("agent.focus", json!({"terminal":"t3"}), true, window, cx); }); cx.run_until_parked(); };
    let text = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, cx| this.peek_text("t3", cx));
    // Whether the field has the keyboard, and whether the program has it.
    let keys = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| (this.peek_written(window, cx), this.peek_term().is_some_and(|t| t.focus.is_focused(window))));
    let status = |cx: &mut gpui::VisualTestContext, state: &str| view.update_in(cx, |this, window, cx| {
        let mut list: Vec<Value> = this.live.values().cloned().collect();
        for t in &mut list { if t["address"] == "t3" { t["status"] = json!({"state":state,"app":"claude-code"}); } else if t["address"] != "t2" { t["status"] = json!({"state":"working","app":"claude-code"}); } else { t["status"] = json!(null); } }
        this.terminals_listed(json!({"terminals":list}), window, cx);
    });

    open(cx);
    assert_eq!(keys(cx), (true, false), "it opens with the cursor in the field");
    // Core doesn't say yet which process is in front: what is written waits in the field.
    cx.simulate_input("too early");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!((sent.try_iter().count(), text(cx).as_str()), (0, "too early"));
    view.update_in(cx, |this, window, cx| {
        this.live.get_mut("t3").unwrap()["foreground"]["pid"] = json!(10);
        this.set_peek_text("t3", "", window, cx);
    });
    cx.simulate_input("one");
    for key in ["shift-enter", "alt-enter", "ctrl-j"] { cx.simulate_keystrokes(key); }
    cx.simulate_input("two");
    assert_eq!(text(cx), "one\n\n\ntwo");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!((sent.try_iter().collect::<Vec<_>>(), text(cx).as_str()), (vec![json!({"terminal":"t3","text":"one\n\n\ntwo","if_front":10})], ""));
    // Nothing to send.
    cx.simulate_keystrokes("space enter");
    cx.run_until_parked();
    assert_eq!(sent.try_iter().count(), 0);

    // Tab goes to the program and back; the text stays.
    cx.simulate_input("later");
    cx.simulate_keystrokes("tab");
    assert_eq!((keys(cx), text(cx)), ((false, true), " later".to_owned()));
    cx.simulate_keystrokes("y enter");
    assert_eq!((text(cx).as_str(), sent.try_iter().count()), (" later", 0));
    cx.simulate_keystrokes("tab");
    assert_eq!(keys(cx), (true, false));
    // Esc closes it, and what was not sent is there again.
    cx.simulate_keystrokes("escape");
    cx.run_until_parked();
    assert!(view.update_in(cx, |this, _, _| this.overlays.is_empty()));
    open(cx);
    assert_eq!((keys(cx), text(cx)), ((true, false), " later".to_owned()));

    // One that asks something is answered with keys: nothing goes out.
    status(cx, "blocked");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    assert_eq!((sent.try_iter().count(), text(cx).as_str()), (0, " later"));
    status(cx, "working");
    // Core knew first, or couldn't: the text is back, before what was written since.
    let told = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| this.overlays.iter().filter(|o| o.id != super::PEEK).count());
    for (words, notices) in [("too late", 0), ("nobody there", 1)] {
        view.update_in(cx, |this, window, cx| {
            this.set_peek_text("t3", words, window, cx);
            this.send_from_peek("t3", window, cx);
            assert_eq!(this.peek_text("t3", cx), "");
            this.set_peek_text("t3", "more", window, cx);
        });
        cx.run_until_parked();
        assert_eq!((text(cx), told(cx)), (format!("{words}\nmore"), notices));
    }
    // A terminal with a pane is only looked at.
    view.update_in(cx, |this, window, cx| {
        this.peek_terminal("t9", window, cx);
        assert!(this.peek_term().is_none());
    });
    // What is written stays with its agent when the machine is called something else.
    view.update_in(cx, |this, window, cx| {
        this.live.insert("box/t7".into(), json!({"address":"box/t7","state":"live"}));
        this.open_peek_field("box/t7", window, cx);
        this.set_peek_text("box/t7", "a draft", window, cx);
        this.rename_machine("box", "den", None);
        assert_eq!((this.peek_text("den/t7", cx).as_str(), this.peek_fields.contains_key("box/t7")), ("a draft", false));
    });
}

#[test]
fn a_message_that_waited_goes_to_the_agent_it_was_written_to_or_back_into_the_field() {
    in_own_process("peek_message_waits");
}

#[gpui::test]
fn peek_message_waits(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use std::sync::{Arc, atomic::{AtomicU64, Ordering::SeqCst}};
    if !running_alone("peek_message_waits") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let (send, sent) = std::sync::mpsc::channel();
    let front = Arc::new(AtomicU64::new(10));
    let now = front.clone();
    let core = crate::apc::with_test_rpc(move |request| Some(Ok(match request["method"].as_str().unwrap() {
        "terminal.send" => {
            if request["params"]["if_front"] != now.load(SeqCst) { return Some(Err(json!({"message":"another program is in front","data":{"kind":"refused"}}))); }
            let text = request["params"]["text"].as_str().unwrap().to_owned();
            // It ends once it has this one, and its shell is in front.
            if text == "bye" { now.store(11, SeqCst); }
            send.send(text).unwrap();
            json!({})
        }
        _ => json!({}),
    })));
    view.update_in(cx, |this, window, cx| {
        this.core = core;
        this.live.get_mut("t3").unwrap()["foreground"]["pid"] = json!(10);
        this.run("agent.focus", json!({"terminal":"t3"}), window, cx);
    });
    cx.run_until_parked();
    let write = |cx: &mut gpui::VisualTestContext, texts: &[&str]| {
        view.update_in(cx, |this, window, cx| for text in texts {
            this.set_peek_text("t3", text, window, cx);
            this.send_from_peek("t3", window, cx);
        });
        cx.run_until_parked();
        (sent.try_iter().collect::<Vec<_>>(), view.update_in(cx, |this, _, cx| (this.peek_text("t3", cx), this.overlays.iter().filter(|o| o.id != super::PEEK).count())))
    };
    assert_eq!(write(cx, &["one", "two"]), (vec!["one".into(), "two".into()], (String::new(), 0)));
    assert_eq!(write(cx, &["bye", "then this", "and this"]), (vec!["bye".into()], ("then this\nand this".into(), 1)));
}

#[test]
fn a_kept_helper_is_a_tab_of_its_starters_space_and_nobodys_child() {
    in_own_process("keep_beside_the_starter");
}

#[gpui::test]
fn keep_beside_the_starter(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("keep_beside_the_starter") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    let below = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, cx| {
        this.publish(cx);
        crate::mods::published("agents").as_array().unwrap().iter().map(|a| (a["address"].clone(), a["starter"].clone(), a["depth"].clone(), a["space"].clone())).collect::<Vec<_>>()
    });
    assert!(below(cx).contains(&(json!("t3"), json!("t1"), json!(1), json!("s"))));
    view.update_in(cx, |this, window, cx| {
        this.model.add_space("s2", "other", "", crate::model::Tab::new("v", "", "p5", "t5"));
        this.run_as("space.select", json!({"id":"s2"}), true, window, cx);
        this.run_as("terminal.keep", json!({"terminal":"t3"}), true, window, cx);
    });
    cx.run_until_parked();
    // It is shown at once, in the space of the one that started it, and stands below nobody.
    view.update_in(cx, |this, _, _| {
        let pane = this.model.pane_of("t3").unwrap();
        assert_eq!((this.model.active.as_deref(), this.model.focused_pane(), this.model.tab_of(&pane).unwrap().root.panes().len()), (Some("s"), Some(pane), 1));
    });
    assert!(below(cx).contains(&(json!("t3"), json!(null), json!(0), json!("s"))));
    // Next to the pane the person is in: there it stays.
    view.update_in(cx, |this, window, cx| { this.run_as("terminal.park", json!({"terminal":"t3"}), true, window, cx); });
    cx.run_until_parked();
    view.update_in(cx, |this, window, cx| {
        this.run_as("space.select", json!({"id":"s2"}), true, window, cx);
        this.run_as("terminal.keep", json!({"terminal":"t3","place":"right"}), true, window, cx);
    });
    cx.run_until_parked();
    view.update_in(cx, |this, _, _| assert_eq!(this.model.space_of(&this.model.pane_of("t3").unwrap()).unwrap().id, "s2"));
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
        this.documents[""].shared.show(&mut this.model, None);
        assert_eq!((of(this), before.iter().filter(|a| **a).count()), (before, 2));
        let tab = this.model.tabs().find(|t| t.automatic).unwrap().id.clone();
        this.run_as("tab.rename", json!({"id":tab,"name":"Claude Code"}), true, window, cx);
        assert!(!this.model.tab(&tab).unwrap().automatic);
    });
}

/// Who is in front, how it is closed, and what ends. `t` is a tab with the agent t1 (pane p) and the
/// shell t2 (p2), `u` one with the agent t9. t1 started t3, which has no pane, and t3 started t4.
/// A front that changed by itself (the child that was shown ended) is not closed for a second.
/// The menu bar runs what the keys run, and "End helper" in the palette what "End" of the child's card does.
const ENDS: &[(&str, &str, &str, &str, &str)] = &[
    // in front, closed by, terminal.kill, only CLOSE, in front after
    ("shell", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t1"),
    ("shell", "palette tab, key tab, do tab, tab x, picker, do tab t", "t1 t2", "", "t9"),
    ("shell", "starter's card, do pane p", "t1", "", "t2"),
    ("shell", "child's card, do kill t3", "t3 t4", "", "t2"),
    ("shell", "palette space, space menu", "", "", "asks: Close space?"),
    ("shell", "do space", "", "", "refused"),
    ("shell", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("agent", "palette pane, key pane, do pane, pane menu, header x, starter's card, do pane p", "t1", "", "t2"),
    ("agent", "palette tab, key tab, do tab, tab x, picker, do tab t", "t1 t2", "", "t9"),
    ("agent", "child's card, do kill t3", "t3 t4", "", "t1"),
    ("agent", "palette space, space menu", "", "", "asks: Close space?"),
    ("agent", "do space", "", "", "refused"),
    ("agent", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("agent in the last tab", "palette pane, key pane, pane menu, header x, starter's card, palette tab, key tab, tab x, picker", "", "", "asks: Close space?"),
    ("agent in the last tab", "do pane, do pane p, do tab, do tab t", "", "", "refused"),
    ("child over the tab", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child over the tab", "palette space", "", "", "asks: Close space?"),
    ("child over the tab", "do space", "", "", "refused"),
    ("child over the tab", "picker, do tab t", "t1 t2", "", "t9"),
    ("child over the tab", "do pane p", "t1", "", "t2"),
    ("child over the tab", "do kill t3", "t3 t4", "", "t1"),
    ("child over the tab", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("child in its starter's pane", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x, starter's card", "", "t3", "t1"),
    ("child in its starter's pane", "palette space, space menu", "", "", "asks: Close space?"),
    ("child in its starter's pane", "do space", "", "", "refused"),
    ("child in its starter's pane", "tab x, picker, do tab t", "t1 t2", "t3", "t9"),
    ("child in its starter's pane", "do pane p", "t1", "t3", "t2"),
    ("child in its starter's pane", "do kill t3, child's card", "t3 t4", "", "t1"),
    ("child in its starter's pane", "do space s confirmed", "t1 t2 t9", "t3", "nothing"),
    ("child in a block", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child in a block", "palette space, space menu", "", "", "asks: Close space?"),
    ("child in a block", "do space", "", "", "refused"),
    ("child in a block", "starter's card, do pane p", "t1", "", "t9"),
    ("child in a block", "picker, do tab t", "t1 t2", "", "t9"),
    ("child in a block", "do kill t3, child's card", "t3 t4", "", "t1"),
    ("child in a block", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("child over the tab, stopped", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child over the tab, stopped", "palette space", "", "", "asks: Close space?"),
    ("child over the tab, stopped", "do space", "", "", "refused"),
    ("child over the tab, stopped", "picker, do tab t", "t1 t2", "", "t9"),
    ("child over the tab, stopped", "do pane p", "t1", "", "t2"),
    ("child over the tab, stopped", "do kill t3", "t3 t4", "", "t1"),
    ("child over the tab, stopped", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("child in its starter's pane, stopped", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x, starter's card", "", "t3", "t1"),
    ("child in its starter's pane, stopped", "palette space, space menu", "", "", "asks: Close space?"),
    ("child in its starter's pane, stopped", "do space", "", "", "refused"),
    ("child in its starter's pane, stopped", "tab x, picker, do tab t", "t1 t2", "t3", "t9"),
    ("child in its starter's pane, stopped", "do pane p", "t1", "t3", "t2"),
    ("child in its starter's pane, stopped", "do kill t3", "t3 t4", "", "t1"),
    ("child in its starter's pane, stopped", "do space s confirmed", "t1 t2 t9", "t3", "nothing"),
    ("child in a block, stopped", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child in a block, stopped", "palette space, space menu", "", "", "asks: Close space?"),
    ("child in a block, stopped", "do space", "", "", "refused"),
    ("child in a block, stopped", "starter's card, do pane p", "t1", "", "t9"),
    ("child in a block, stopped", "picker, do tab t", "t1 t2", "", "t9"),
    ("child in a block, stopped", "do kill t3", "t3 t4", "", "t1"),
    ("child in a block, stopped", "do space s confirmed", "t1 t2 t9", "", "nothing"),
    ("child over the tab, core knows of its end", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child over the tab, core knows of its end 1 s later", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child over the tab, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t1"),
    ("child over the tab, stream over", "tab x, do tab t", "t1 t2", "", "t9"),
    ("child over the tab, stream over", "do pane p", "t1", "", "t2"),
    ("child over the tab, stream over 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("child over the tab, stream over 1 s later", "palette tab, key tab, do tab", "t1 t2", "", "t9"),
    ("child in its starter's pane, core knows of its end", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t1"),
    ("child in its starter's pane, core knows of its end", "tab x, do tab t", "t1 t2", "", "t9"),
    ("child in its starter's pane, core knows of its end", "do pane p", "t1", "", "t2"),
    ("child in its starter's pane, core knows of its end 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("child in its starter's pane, core knows of its end 1 s later", "palette tab, key tab, do tab", "t1 t2", "", "t9"),
    ("child in its starter's pane, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t1"),
    ("child in its starter's pane, stream over", "tab x, do tab t", "t1 t2", "", "t9"),
    ("child in its starter's pane, stream over", "do pane p", "t1", "", "t2"),
    ("child in its starter's pane, stream over 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("child in its starter's pane, stream over 1 s later", "palette tab, key tab, do tab", "t1 t2", "", "t9"),
    ("child in a block, core knows of its end", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "", "t1"),
    ("child in a block, core knows of its end 1 s later", "palette pane, key pane, do pane", "t1", "", "t9"),
    ("child in a block, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "t3", "t1"),
    ("child over the tab, stream over, but the person ended it", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("child in its starter's pane, stream over, but the person ended it", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("child over the tab, stream over, then the person went to t2", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t1"),
    ("child in its starter's pane, stream over, then the person went to t2", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t1"),
    ("child over the tab, stream over, then the person went to t1", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("agent in a block, tab u chosen", "palette pane, key pane, do pane", "t1", "", "t9"),
    ("agent in a block, tab u chosen", "palette tab, key tab, do tab", "t1 t2", "", "t9"),
    ("agent in a block, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t9"),
    ("popup over the tab", "palette pane, key pane, do pane, palette tab, key tab, do tab", "t5", "", "t1"),
    ("popup over the tab, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t1"),
    ("popup over the tab, stream over", "do pane p", "t1", "", "t2"),
    ("popup over the tab, stream over 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t2"),
    ("agent, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t2"),
    ("agent, stream over", "tab x, do tab t", "t2", "", "t9"),
    ("agent, stream over 1 s later", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "t2", "", "t9"),
    ("agent, stream over, but the person ended it", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t9"),
    ("agent, stream over, then the person went to t2", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t9"),
    ("agent, core knows of its end", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t2"),
    ("agent, core knows of its end 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t2", "", "t9"),
    ("shell, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab, pane menu, header x", "", "", "t1"),
    ("shell, stream over 1 s later", "palette pane, key pane, do pane, pane menu, header x", "t1", "", "t9"),
    ("shell in the last tab, stream over", "palette pane, key pane, do pane, palette tab, key tab, do tab", "", "", "t8"),
];

#[test]
fn only_what_a_person_closes_ends() {
    in_own_process("what_ends");
}

#[gpui::test]
fn what_ends(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("what_ends") { return; }
    let tab = json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]});
    let block = json!({"id":"test","type":"column","children":[{"id":"one","type":"block","content":{"agent":"focused"}}]});
    let (view, cx) = open_window(cx, "unused", "", tab.clone());
    // What the core is told, in words: `kill t1`, `close t3`.
    let (send, all_told) = std::sync::mpsc::channel();
    let streams: std::sync::Arc<std::sync::Mutex<Vec<String>>> = Default::default();
    let (attached, send_close) = (streams.clone(), send.clone());
    let core = crate::apc::with_test_closes(move |request| {
        let terminal = request["params"]["terminal"].as_str().unwrap_or_default().to_owned();
        Some(Ok(match request["method"].as_str().unwrap() {
            "terminal.attach" => { let mut all = attached.lock().unwrap(); all.push(terminal); json!({"channel":all.len()}) }
            "terminal.kill" => { let _ = send.send(format!("kill {terminal}")); json!({}) }
            // Asked for one that is no longer listed.
            "terminal.get" => json!({"state":"finished","reason":"exited","exit_code":0}),
            _ => json!({}),
        }))
    }, move |channel| { let _ = send_close.send(format!("close {}", streams.lock().unwrap()[channel as usize - 1])); });
    view.update_in(cx, |this, _, _| {
        this.core = core;
        this.documents.entry(String::new()).or_default().available = true;
    });
    let settle = |cx: &mut gpui::VisualTestContext| for _ in 0..3 {
        cx.run_until_parked();
        cx.executor().advance_clock(std::time::Duration::from_millis(100));
        cx.run_until_parked();
    };
    // What the core is told goes through a thread, in its order: once this is answered, all before it is there.
    let arrived = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, _, _| this.core.clone()).call("server.status", json!({})).unwrap(); };
    let mut wrong = Vec::new();
    let mut row = 0;
    for &(front, ways, kills, closes, after) in ENDS { for way in ways.split(", ") {
        row += 1;
        // Every row has terminals, panes and tabs of its own.
        let own = format!("r{row}-");
        let id = |s: &str| format!("{own}{s}");
        let record = |address: &str, parent: Option<&str>, argv: &str| json!({"address":id(address),"parent":parent.map(id),"state":"live","title":"","labels":{},"created_ms":1,
            "status":if argv == "zsh" { json!(null) } else { json!({"state":if parent.is_none() { "working" } else { "idle" },"app":"claude-code"}) },"foreground":{"argv":[argv]}});
        let mut live = vec![record("t1", None, "claude"), record("t2", None, "zsh"), record("t3", Some("t1"), "claude"), record("t4", Some("t3"), "claude"), record("t9", None, "claude")];
        let last = front.contains("last tab");
        // Who is in front.
        let who = id(if front.starts_with("child") { "t3" } else if front.starts_with("popup") { "t5" } else if front.starts_with("shell") { "t2" } else { "t1" });
        if front.starts_with("popup") {
            live.push(record("t5", None, "zsh"));
            live[5]["labels"] = json!({"apollo.popup":"1"});
        }
        view.update_in(cx, |this, window, cx| {
            for o in this.overlays.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { this.close_overlay(&o, window, cx); }
            for s in this.model.spaces.iter().map(|s| s.id.clone()).collect::<Vec<_>>() { this.model.remove_space(&s); }
            this.swapped.clear();
            this.closing_terminals.clear();
            this.agent = None;
            this.chrome = serde_json::from_value(if front.contains("block") { block.clone() } else { tab.clone() }).unwrap();
            this.model.add_space(&id("s"), "local", "", crate::model::Tab::new(&id("t"), "", &id("p"), &id("t1")));
            if !last {
                this.model.split(&id("p"), crate::layout::Axis::Row, &id("p2"), &id("t2"));
                this.model.add_tab_unselected(&id("s"), crate::model::Tab::new(&id("u"), "", &id("p9"), &id("t9")));
            }
            else if front.starts_with("shell") {
                // In a space of its own, and another one beside it.
                this.model.add_space(&id("s8"), "beside", "", crate::model::Tab::new(&id("v"), "", &id("p8"), &id("t8")));
                this.model.remove_space(&id("s"));
                this.model.add_space(&id("s"), "local", "", crate::model::Tab::new(&id("t"), "", &id("p2"), &id("t2")));
                live.push(record("t8", None, "zsh"));
            }
            this.model.focus_pane(&id(if front.starts_with("shell") { "p2" } else { "p" }));
            this.terminals_listed(json!({"terminals":live}), window, cx);
        });
        settle(cx);
        view.update_in(cx, |this, window, cx| {
            let child = json!({"terminal":id("t3")});
            if front.starts_with("child over the tab") || front.starts_with("child in a block") { this.run("agent.focus", child, window, cx); }
            else if front.starts_with("child in its starter's pane") { this.run("terminal.show", json!({"terminal":id("t3"),"pane":id("p")}), window, cx); }
            else if front.starts_with("popup") {
                this.popup = super::shell_run::Popup::Shows(id("t5"));
                this.open_overlay(super::shell_run::POPUP.into(), super::peek_spec(&id("t5")), window, cx);
            }
            else if front == "agent in a block, tab u chosen" { this.run("agent.focus", json!({"terminal":id("t1")}), window, cx); this.run("tab.select", json!({"id":id("u")}), window, cx); }
        });
        settle(cx);
        // Attaching takes a real thread: without its stream there is none to close.
        let end = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while front.starts_with("child") && !view.update_in(cx, |this, _, cx| this.terms.values().any(|t| t.address == id("t3") && t.view.read(cx).is_attached())) {
            assert!(std::time::Instant::now() < end, "never attached: {front} | {way}");
            std::thread::sleep(std::time::Duration::from_millis(5));
            settle(cx);
        }
        // The child is stopped with Ctrl+Z; its end is known; only its stream has ended yet.
        if front.ends_with("stopped") { (live[2]["suspended"], live[2]["foreground"]["argv"]) = (true.into(), json!(["zsh"])); }
        let later = front.ends_with(" 1 s later");
        if front.contains("core knows of its end") { if front.starts_with("child") { live.drain(2..4); } else { live.retain(|r| r["address"] != who.as_str()); } }
        if front.ends_with("the person ended it") {
            view.update_in(cx, |this, window, cx| this.run("terminal.kill", json!({"terminal":who}), window, cx));
            settle(cx);
        }
        view.update_in(cx, |this, window, cx| {
            this.terminals_listed(json!({"terminals":live}), window, cx);
            this.sync(window, cx);
            if front.contains("stream over") {
                let slot = this.terms.iter().find(|(_, t)| t.address == who).unwrap().0.clone();
                this.terms[&slot].view.update(cx, |v, _| v.ended = Some("exited".into()));
                this.terminal_ended(&slot, window, cx);
                this.sync(window, cx);
            }
            if let Some((_, to)) = front.split_once("then the person went to ") { this.run("pane.focus", json!({"pane":id(if to == "t1" { "p" } else { "p2" })}), window, cx); }
        });
        settle(cx);
        if later { cx.executor().advance_clock(std::time::Duration::from_secs(1)); }
        arrived(cx);
        all_told.try_iter().count();

        let pane = id(if front == "shell" || front.starts_with("agent, ") || front.ends_with("went to t2") { "p2" } else { "p" });
        let answer = view.update_in(cx, |this, window, cx| {
            // A click, the palette and a menu ask as the person; `do` doesn't.
            let mut person = |name: &str, args: Value| { this.handle(super::Request::Run { name: name.into(), args }, window, cx); Value::Null };
            match way {
                "palette pane" => person("pane.close", json!({})),
                "palette tab" => person("tab.close", json!({})),
                "palette space" => person("space.close", json!({})),
                "pane menu" | "header x" => person("pane.close", json!({"pane":pane})),
                "starter's card" => person("pane.close", json!({"pane":id("p")})),
                "child's card" => person("terminal.kill", json!({"terminal":id("t3")})),
                "picker" | "tab x" => person("tab.close", json!({"id":id("t")})),
                "space menu" => person("space.close", json!({"id":id("s")})),
                "key pane" => { this.run_action("pane.close", window, cx); Value::Null }
                "key tab" => { this.run_action("tab.close", window, cx); Value::Null }
                "do pane" => this.run_as("pane.close", json!({}), false, window, cx),
                "do tab" => this.run_as("tab.close", json!({}), false, window, cx),
                "do space" => this.run_as("space.close", json!({}), false, window, cx),
                "do pane p" => this.run_as("pane.close", json!({"pane":id("p")}), false, window, cx),
                "do tab t" => this.run_as("tab.close", json!({"id":id("t")}), false, window, cx),
                "do space s confirmed" => this.run_as("space.close", json!({"id":id("s"),"confirmed":true}), false, window, cx),
                "do kill t3" => this.run_as("terminal.kill", json!({"terminal":id("t3")}), false, window, cx),
                _ => panic!("{way}"),
            }
        });
        settle(cx);
        arrived(cx);
        let mut told: Vec<String> = all_told.try_iter().collect();
        told.sort();
        let of = |what: &str| told.iter().filter_map(|t| t.strip_prefix(what)?.strip_prefix(own.as_str())).map(str::to_owned).collect::<Vec<_>>();
        let killed = of("kill ");
        let closed: Vec<_> = of("close ").into_iter().filter(|t| !killed.contains(t)).collect();
        // What the core does then: they end, and those they started that have no pane.
        let gone = |t: &str| killed.iter().any(|k| k == t) || matches!(t, "t3" | "t4") && killed.iter().any(|k| k == "t1" || k == "t3");
        live.retain(|r| !gone(r["address"].as_str().unwrap().strip_prefix(own.as_str()).unwrap()));
        let now = view.update_in(cx, |this, window, cx| {
            let ended: Vec<_> = this.terms.iter().filter(|(_, t)| gone(t.address.strip_prefix(own.as_str()).unwrap_or_default())).map(|(slot, _)| slot.clone()).collect();
            this.terminals_listed(json!({"terminals":live}), window, cx);
            for slot in ended { this.terminal_ended(&slot, window, cx); }
            this.sync(window, cx);
            let named = |t: Option<String>| t.map_or("nothing".to_owned(), |t| t.strip_prefix(own.as_str()).unwrap().to_owned());
            if answer["error"].is_string() { return "refused".to_owned(); }
            if let Some(o) = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")) {
                return format!("asks: {}", o.instance.as_ref().unwrap().props["title"].as_str().unwrap());
            }
            if let Some(o) = this.overlays.iter().find(|o| o.id == super::PEEK) { return format!("{} over the tab", named(o.layout.as_ref().unwrap().terminals()[0].terminal().map(str::to_owned))); }
            if this.shows_agent() { return named(this.shown_agent()); }
            named(this.model.focused_pane().and_then(|p| this.terminal_in(&p)))
        });
        let got = (killed.join(" "), closed.join(" "), now);
        if got != (kills.to_owned(), closes.to_owned(), after.to_owned()) { wrong.push(format!("{front} | {way} | kill {:?} | close {:?} | after {:?}, not {:?}", got.0, got.1, got.2, (kills, closes, after))); }
    } }
    assert!(wrong.is_empty(), "{} of {row}\n{}", wrong.len(), wrong.join("\n"));
}

#[test]
fn the_menu_bar_closes_the_child_it_was_opened_over_or_nothing() {
    in_own_process("menu_bar_keeps_child");
}

#[gpui::test]
fn menu_bar_keeps_child(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("menu_bar_keeps_child") { return; }
    let (view, cx, requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    // The child ends while the menu is open, long before the choice.
    let ends = |cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            let slot = this.terms.iter().find(|(_, t)| t.address == "t3").unwrap().0.clone();
            this.terminal_ended(&slot, window, cx);
        });
        cx.executor().advance_clock(std::time::Duration::from_secs(60));
        cx.run_until_parked();
    };
    let killed = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); requests.try_iter().filter(|(method, _)| method == "terminal.kill").count() };
    for (gone, key_first, kills) in [(false, false, 0), (true, false, 0), (true, true, 1)] {
        view.update_in(cx, |this, window, cx| this.run("agent.focus", json!({"terminal":"t3"}), window, cx));
        cx.run_until_parked();
        cx.update(|_, cx| { let opened = cx.global::<gpui::AppMenuOpened>().0.clone(); opened(cx); });
        if gone { ends(cx); }
        // A key in the window: the menu was closed without a choice.
        if key_first { cx.simulate_keystrokes("x"); }
        view.update_in(cx, |this, window, cx| this.run_action("pane.close", window, cx));
        assert_eq!(killed(cx), kills, "ended {gone}, key {key_first}");
    }
}

#[test]
fn a_menu_closes_the_child_it_was_opened_over_or_nothing() {
    in_own_process("menu_keeps_child");
}

#[gpui::test]
fn menu_keeps_child(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    use gpui::{Modifiers, point, px};
    if !running_alone("menu_keeps_child") { return; }
    // As the palette and the shipped menus do it: closed first, then the command.
    let menu = r#"import { View, div } from "gpui-kit"; import { closeOverlay, props, run } from "apollo";
        export default class extends View { render() { return div().id("all").size(400).on_click(() => { closeOverlay(props().overlay); if (props().command) run(props().command, props().args); }); } }"#;
    let (view, cx, requests) = with_a_child(cx, "menu", menu, json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let settle = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); cx.executor().advance_clock(std::time::Duration::from_millis(100)); cx.run_until_parked(); };
    let killed = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, params)| params["terminal"].as_str().unwrap().to_owned()).collect::<Vec<_>>() };
    let open = |cx: &mut gpui::VisualTestContext, props: Value| {
        view.update_in(cx, |this, window, cx| this.open_overlay("palette".into(), json!({"mod":"menu","kind":"popup","at":{"x":10,"y":10},"width":400,"height":400,"props":props}), window, cx));
        settle(cx);
    };
    let choose = |cx: &mut gpui::VisualTestContext| { cx.simulate_click(point(px(100.), px(100.)), Modifiers::default()); settle(cx); };
    let ends = |cx: &mut gpui::VisualTestContext| {
        view.update_in(cx, |this, window, cx| {
            let slot = this.terms.iter().find(|(_, t)| t.address == "t3").unwrap().0.clone();
            this.terminal_ended(&slot, window, cx);
        });
        // Long after the second in which no close counts.
        cx.executor().advance_clock(std::time::Duration::from_secs(60));
        cx.run_until_parked();
    };
    let front = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, _, _| (this.overlays.len(), this.terminal_in(&this.model.focused_pane().unwrap())));
    let show = [("agent.focus", json!({"terminal":"t3"})), ("terminal.show", json!({"terminal":"t3","pane":"p"}))];
    for (name, args) in &show { for (command, target) in [("pane.close", json!({})), ("tab.close", json!({})), ("pane.close", json!({"pane":"p"}))] {
        if *name == "agent.focus" && target["pane"].is_string() { continue; } // No menu of a pane opens under the view.
        let what = format!("{name}, {command} {target}");
        let shown = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, window, cx| this.run(name, args.clone(), window, cx)); settle(cx); };
        // It is still there: it closes.
        shown(cx);
        open(cx, json!({"command":command,"args":target}));
        choose(cx);
        assert_eq!((killed(cx), front(cx)), (vec![], (0, Some("t1".into()))), "{what}");
        // It ended meanwhile: nothing does.
        shown(cx);
        open(cx, json!({"command":command,"args":target}));
        ends(cx);
        choose(cx);
        assert_eq!((killed(cx), front(cx)), (vec![], (0, Some("t1".into()))), "{what}, ended");
    } }
    // A menu that was closed without a choice says nothing about the next close, and one opened now is about what is in front now.
    for menu in [None, Some(json!({"command":"pane.close","args":{}}))] {
        view.update_in(cx, |this, window, cx| { this.run("agent.focus", json!({"terminal":"t3"}), window, cx); });
        settle(cx);
        open(cx, json!({}));
        ends(cx);
        choose(cx);
        match menu {
            None => view.update_in(cx, |this, window, cx| this.run("pane.close", json!({"pane":"p2"}), window, cx)),
            Some(props) => { open(cx, props); choose(cx); }
        }
        assert_eq!(killed(cx).len(), 1);
    }
}

#[test]
fn a_menu_closes_the_pane_or_popup_it_was_opened_over_or_nothing() {
    in_own_process("menu_keeps_pane");
}

#[gpui::test]
fn menu_keeps_pane(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use gpui::{Modifiers, point, px};
    if !running_alone("menu_keeps_pane") { return; }
    let menu = r#"import { View, div } from "gpui-kit"; import { closeOverlay, props, run } from "apollo";
        export default class extends View { render() { return div().id("all").size(400).on_click(() => { closeOverlay(props().overlay); run(props().command, {}); }); } }"#;
    let (view, cx, requests) = with_a_child(cx, "menu", menu, json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let settle = |cx: &mut gpui::VisualTestContext, ms: u64| { cx.run_until_parked(); cx.executor().advance_clock(std::time::Duration::from_millis(ms)); cx.run_until_parked(); };
    let killed = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, params)| params["terminal"].as_str().unwrap().to_owned()).collect::<Vec<_>>() };
    let ends = |cx: &mut gpui::VisualTestContext, terminal: &str| view.update_in(cx, |this, window, cx| {
        let slot = this.terms.iter().find(|(_, t)| t.address == terminal).unwrap().0.clone();
        this.terms[&slot].view.update(cx, |v, _| v.ended = Some("exited".into()));
        this.terminal_ended(&slot, window, cx);
    });
    let go = |cx: &mut gpui::VisualTestContext, pane: &str| view.update_in(cx, |this, window, cx| { this.run_as("pane.focus", json!({"pane":pane}), false, window, cx); });
    let popup = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| {
        this.live.insert("t7".into(), json!({"address":"t7","state":"live","labels":{"apollo.popup":"1"}}));
        this.popup = super::shell_run::Popup::Shows("t7".into());
        this.open_overlay(super::shell_run::POPUP.into(), super::peek_spec("t7"), window, cx);
    });
    // The menu opens over `front`, then something happens, long before the choice.
    let chosen = |cx: &mut gpui::VisualTestContext, command: &str, front: &dyn Fn(&mut gpui::VisualTestContext), then: &dyn Fn(&mut gpui::VisualTestContext)| {
        front(cx);
        settle(cx, 100);
        view.update_in(cx, |this, window, cx| this.open_overlay("palette".into(), json!({"mod":"menu","kind":"popup","at":{"x":10,"y":10},"width":400,"height":400,"props":{"command":command}}), window, cx));
        settle(cx, 100);
        then(cx);
        settle(cx, 60_000);
        killed(cx);
        cx.simulate_click(point(px(100.), px(100.)), Modifiers::default());
        settle(cx, 100);
        (killed(cx), view.update_in(cx, |this, _, _| (this.overlays.len(), this.model.focused_pane())))
    };
    let on = |pane: &str| (0, Some(pane.to_owned()));
    for command in ["pane.close", "tab.close"] {
        // A script goes to the other pane, or to another tab.
        assert_eq!(chosen(cx, command, &|cx| go(cx, "p"), &|cx| go(cx, "p2")), (vec![], on("p2")), "{command}");
        assert_eq!(chosen(cx, command, &|cx| go(cx, "p"), &|cx| go(cx, "p9")), (vec![], on("p9")), "{command}");
        // The line in the popup is done.
        assert_eq!(chosen(cx, command, &|cx| { go(cx, "p"); popup(cx) }, &|cx| ends(cx, "t7")), (vec![], on("p")), "{command}");
    }
    // Its program ends.
    assert_eq!(chosen(cx, "pane.close", &|cx| go(cx, "p"), &|cx| ends(cx, "t1")), (vec![], on("p2")));
    // What is there still closes.
    assert_eq!(chosen(cx, "pane.close", &|cx| go(cx, "p2"), &|_| {}), (vec!["t2".into()], on("p9")));
}

#[test]
fn of_two_views_over_the_tab_the_one_that_opened_last_is_in_front() {
    in_own_process("last_view_in_front");
}

#[gpui::test]
fn last_view_in_front(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use gpui::{Modifiers, point, px};
    if !running_alone("last_view_in_front") { return; }
    let menu = r#"import { View, div } from "gpui-kit"; import { closeOverlay, props, run } from "apollo";
        export default class extends View { render() { return div().id("all").size(400).on_click(() => { closeOverlay(props().overlay); run("pane.close", {}); }); } }"#;
    let (view, cx, requests) = with_a_child(cx, "menu", menu, json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let settle = |cx: &mut gpui::VisualTestContext| { cx.run_until_parked(); cx.executor().advance_clock(std::time::Duration::from_secs(2)); cx.run_until_parked(); };
    let child = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, window, cx| this.run("agent.focus", json!({"terminal":"t3"}), window, cx)); settle(cx); };
    let popup = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, window, cx| {
        this.live.insert("t7".into(), json!({"address":"t7","state":"live","labels":{"apollo.popup":"1"}}));
        this.popup = super::shell_run::Popup::Shows("t7".into());
        this.open_overlay(super::shell_run::POPUP.into(), super::peek_spec("t7"), window, cx);
    }); settle(cx); };
    let palette = |cx: &mut gpui::VisualTestContext| { view.update_in(cx, |this, window, cx| this.open_overlay("palette".into(), json!({"mod":"menu","kind":"popup","at":{"x":10,"y":10},"width":400,"height":400}), window, cx)); settle(cx); };
    let choose = |cx: &mut gpui::VisualTestContext| { cx.simulate_click(point(px(100.), px(100.)), Modifiers::default()); settle(cx); };
    // What is left over the tab, and what ended.
    let left = |cx: &mut gpui::VisualTestContext| (
        view.update_in(cx, |this, _, _| this.overlays.iter().map(|o| if o.id == super::PEEK { "child" } else { "popup" }).collect::<Vec<_>>()),
        requests.try_iter().filter(|(method, _)| method == "terminal.kill").map(|(_, params)| params["terminal"].as_str().unwrap().to_owned()).collect::<Vec<_>>(),
    );
    let agent = |cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| this.agent_arg(&json!({}), window, cx));
    // From the palette, and by a script.
    for from_palette in [true, false] {
        let close = |cx: &mut gpui::VisualTestContext| if from_palette { palette(cx); choose(cx); } else { view.update_in(cx, |this, window, cx| { this.run_as("pane.close", json!({}), false, window, cx); }); settle(cx); };
        popup(cx);
        child(cx);
        assert_eq!(agent(cx).as_deref(), Some("t3"));
        close(cx);
        assert_eq!(left(cx), (vec!["popup"], vec![]));
        close(cx);
        assert_eq!(left(cx), (vec![], vec!["t7".into()]));
        child(cx);
        popup(cx);
        assert_eq!(agent(cx).as_deref(), Some("t7"));
        close(cx);
        assert_eq!(left(cx), (vec!["child"], vec!["t7".into()]));
        close(cx);
        assert_eq!(left(cx), (vec![], vec![]));
    }
    // The child ends while the palette is open: its choice was not for the popup below.
    popup(cx);
    child(cx);
    palette(cx);
    view.update_in(cx, |this, window, cx| {
        let slot = this.terms.iter().find(|(_, t)| t.address == "t3").unwrap().0.clone();
        this.terminal_ended(&slot, window, cx);
    });
    settle(cx);
    view.update_in(cx, |this, _, _| {
        this.menu_view = this.overlays.last().unwrap().view.clone();
        assert!(this.menu_is_late(), "nor is what the clipboard has");
        this.menu_view = None;
    });
    choose(cx);
    assert_eq!(left(cx), (vec!["popup"], vec![]));
    // A close key that comes right after it ended is not for the popup either.
    child(cx);
    view.update_in(cx, |this, window, cx| {
        this.run("agent.interrupt", json!({}), window, cx);
        let slot = this.terms.iter().find(|(_, t)| t.address == "t3").unwrap().0.clone();
        this.terminal_ended(&slot, window, cx);
        this.run_key("pane.close", serde_json::Value::Null, window, cx);
    });
    cx.run_until_parked();
    assert_eq!(view.update_in(cx, |this, _, _| this.overlays.len()), 1);
    let stop = requests.try_iter().find(|(method, _)| method == "terminal.interrupt").unwrap().1;
    assert_eq!((&stop["terminal"], &stop["key"]), (&json!("t3"), &json!("esc")));
    settle(cx);
    view.update_in(cx, |this, window, cx| this.run_key("pane.close", serde_json::Value::Null, window, cx));
    settle(cx);
    assert_eq!(left(cx), (vec![], vec!["t7".into()]));
}

#[test]
fn what_opens_over_the_view_of_a_child_is_told_that_the_child_is_in_front() {
    in_own_process("front_when_opened");
}

#[gpui::test]
fn front_when_opened(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("front_when_opened") { return; }
    // As the palette does it, when it opens.
    let list = r#"import { View, div } from "gpui-kit"; import { focused, setShared } from "apollo";
        export default class extends View { init() { const { pane, terminal, shown } = focused(); setShared("probe", { pane, terminal, shown }); } render() { return div(); } }"#;
    let (view, cx, _requests) = with_a_child(cx, "list", list, json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    for (name, args, told) in [("agent.focus", json!({"terminal":"t3"}), json!({"pane":null,"terminal":"t3","shown":null})), ("terminal.show", json!({"terminal":"t3","pane":"p"}), json!({"pane":"p","terminal":"t1","shown":"t3"}))] {
        view.update_in(cx, |this, window, cx| this.run(name, args, window, cx));
        cx.run_until_parked();
        view.update_in(cx, |this, window, cx| this.open_overlay("palette".into(), json!({"mod":"list","kind":"dialog"}), window, cx));
        cx.run_until_parked();
        assert_eq!(crate::mods::shared("probe"), Some(told), "{name}");
        view.update_in(cx, |this, window, cx| { for id in ["palette", super::PEEK] { this.close_overlay(id, window, cx); } });
        cx.run_until_parked();
    }
}

#[test]
fn closing_an_agent_asks_while_one_that_it_started_is_not_done() {
    in_own_process("closing_asks");
}

#[gpui::test]
fn closing_asks(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("closing_asks") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let one = "1 agent started here is not done and ends too.";
    let two = "2 agents started here are not done and end too.";
    // What t3 and t4, which t3 started, do; whether t3 has a pane; what is closed, and what is asked.
    let pane = ("pane.close", json!({"pane":"p"}), "Close pane?");
    let tab = ("tab.close", json!({"id":"t"}), "Close tab?");
    let kill = ("terminal.kill", json!({"terminal":"t3"}), "End agent?");
    let cases = [
        ("working", "idle", false, &pane, Some(one)), ("blocked", "done", false, &pane, Some(one)), ("working", "blocked", false, &tab, Some(two)),
        ("idle", "working", false, &kill, Some(one)), ("working", "idle", false, &kill, None),
        ("idle", "done", false, &pane, None), ("done", "idle", false, &tab, None),
        // One with a pane stays, with what it started.
        ("working", "working", true, &pane, None),
    ];
    let listed = |this: &mut super::AppWindow, t3: &str, t4: &str, kept: bool, window: &mut gpui::Window, cx: &mut gpui::Context<super::AppWindow>| {
        let terminal = |address: &str, parent: Value, state: &str| json!({"address":address,"parent":parent,"state":"live","title":address,"labels":{},"created_ms":1,"status":{"state":state,"app":"claude-code"},"foreground":{"argv":["claude"]}});
        this.closing_terminals.clear();
        this.model.remove_space("s");
        this.model.remove_space("s2");
        this.model.add_space("s", "local", "", crate::model::Tab::new("t", "", "p", "t1"));
        this.model.split("p", crate::layout::Axis::Row, "p2", "t2");
        this.model.add_tab_unselected("s", crate::model::Tab::new("u", "", "p9", if kept { "t3" } else { "t9" }));
        this.terminals_listed(json!({"terminals":[terminal("t1", json!(null), "idle"), terminal("t2", json!(null), "idle"), terminal("t9", json!(null), "idle"), terminal("t3", json!("t1"), t3), terminal("t4", json!("t3"), t4)]}), window, cx);
    };
    let asked = |this: &mut super::AppWindow, window: &mut gpui::Window, cx: &mut gpui::Context<super::AppWindow>| {
        let found = this.overlays.iter().find(|o| o.instance.as_ref().is_some_and(|i| i.name == "confirm")).map(|o| (o.id.clone(), o.instance.as_ref().unwrap().props.clone()));
        found.map(|(id, props)| { this.close_overlay(&id, window, cx); props })
    };
    for (t3, t4, kept, (name, args, title), said) in cases {
        for person in [true, false] {
            view.update_in(cx, |this, window, cx| {
                listed(this, t3, t4, kept, window, cx);
                let answer = this.run_as(name, args.clone(), person, window, cx);
                assert!(answer["error"].is_null(), "{answer}");
                let props = asked(this, window, cx);
                let said = said.filter(|_| person);
                assert_eq!(props.as_ref().map(|p| (p["title"].as_str().unwrap(), p["detail"].as_str().unwrap())), said.map(|said| (*title, said)), "{name}: {t3} {t4}, person {person}");
                let ends = if *name == "terminal.kill" { "t3" } else { "t1" };
                assert_eq!(this.closing_terminals.contains_key(ends), said.is_none(), "nothing ends before the answer");
                let Some(props) = props else { return };
                this.run_as(props["command"]["name"].as_str().unwrap(), props["command"]["args"].clone(), true, window, cx);
                assert!(asked(this, window, cx).is_none() && this.closing_terminals.contains_key(ends), "asked once");
            });
            cx.run_until_parked();
        }
    }
    // A space asks anyway, and says it too.
    view.update_in(cx, |this, window, cx| {
        for (t3, end) in [("working", format!("3 terminals. {one}")), ("idle", "3 terminals".to_owned())] {
            listed(this, t3, "idle", false, window, cx);
            this.run("space.close", json!({"id":"s"}), window, cx);
            let props = asked(this, window, cx).unwrap();
            assert!(props["title"] == "Close space?" && props["detail"].as_str().unwrap().ends_with(&end), "{props}");
        }
    });
}

#[test]
fn everything_is_called_as_core_calls_it() {
    in_own_process("names_of_core");
}

#[gpui::test]
fn names_of_core(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("names_of_core") { return; }
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let record = |address: &str, title: &str, names: Value| {
        let mut record = json!({"address":address,"state":"live","title":title,"labels":{},"foreground":{"argv":["claude"]},"status":{"state":"idle","app":"claude-code"}});
        if names.is_object() { record["names"] = names; }
        record
    };
    let names = |short: &str, given: bool| json!({"agent":if given { short.to_owned() } else { format!("shop \u{b7} {short}") },"short":short,"given":given,"tab":"Fix the login","workspace":"shop","folder":"web","cwd":"/src/web"});
    view.update_in(cx, |this, window, cx| {
        this.core = crate::apc::with_test_rpc(|_| Some(Ok(json!({}))));
        this.documents.entry(String::new()).or_default().available = true;
        this.model.add_space("s", "", "/src/old", crate::model::Tab::new("t", "", "p", "t1"));
        this.model.split("p", crate::layout::Axis::Row, "p2", "t2");
        this.model.add_tab("s", crate::model::Tab::new("t3", "", "p3", "t3"));
        this.terminals_listed(json!({"terminals":[record("t1", "* Fix the login", names("Fix the login", false)), record("t2", "", names("web #2", false)), record("t3", "Secret plan", Value::Null)]}), window, cx);
        this.publish(cx);
    });
    let published = |what: &str| if what == "terminals" { crate::mods::published_terminals() } else { crate::mods::published(what) };
    let short = |what: &str| published(what).as_array().unwrap().iter().map(|one| one["names"]["short"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
    // One that core says nothing of yet is called by its program, whatever its title is.
    for what in ["agents", "panes", "terminals"] { assert_eq!(short(what), ["Fix the login", "web #2", "Claude Code"], "{what}"); }
    assert_eq!(published("terminals")[0]["names"], names("Fix the login", false), "all of it, for mods");
    let space = published("spaces")[0].clone();
    assert_eq!((&space["name"], &space["named"]), (&json!("shop"), &json!(false)));
    assert_eq!([0, 1].map(|i| (space["tabs"][i]["title"].clone(), space["tabs"][i]["name"].clone())), [(json!("Fix the login"), json!("1")), (json!("Claude Code"), json!("2"))]);
    assert_eq!(published("panes")[1]["default_name"], "web #0", "its folder, and the number that a pane has");
    view.update_in(cx, |this, window, cx| {
        assert_eq!((this.names_of("t1").agent.as_str(), this.place_of("t1").as_deref()), ("shop \u{b7} Fix the login", Some("shop")));
        assert_eq!(crate::logs::terminal("t1"), "t1", "a title is no name for the log");
        // What a person types shows at once, before core says it too.
        this.run_as("pane.rename", json!({"pane":"p2","name":"server"}), false, window, cx);
        this.run_as("tab.rename", json!({"id":"t","name":"deploy"}), false, window, cx);
        this.run_as("space.rename", json!({"id":"s","name":"Store"}), false, window, cx);
        assert_eq!((this.names_of("t2").agent.as_str(), this.place_of("t1").as_deref()), ("server", Some("Store / deploy")));
        this.publish(cx);
    });
    let space = published("spaces")[0].clone();
    assert_eq!((&space["name"], &space["tabs"][0]["title"], short("panes")[1].as_str()), (&json!("Store"), &json!("deploy"), "server"));
    // A machine that is away has no terminals in the list. What they are called stays.
    view.update_in(cx, |this, _, _| {
        this.live.clear();
        assert_eq!(this.names_of("t1").short, "Fix the login");
        assert_eq!(this.message_hint("t1"), "Message to shop \u{b7} Fix the login");
        // Also when the machine is called something else meanwhile.
        this.model.names.insert("box/t1".into(), serde_json::from_value(names("Plan it", false)).unwrap());
        this.rename_machine("box", "den", None);
        assert_eq!((this.names_of("den/t1").short.as_str(), this.model.names.contains_key("box/t1")), ("Plan it", false));
        assert_eq!(this.names_of("t1").short, "Fix the login", "this computer's stay");
    });
}

#[test]
fn an_agent_is_what_core_found_or_what_the_app_knows() {
    in_own_process("agents_of_core");
}

#[gpui::test]
fn agents_of_core(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("agents_of_core") { return; }
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let record = |address: &str, argv: Value, agent: Option<Value>| {
        let mut record = json!({"address":address,"state":"live","title":"","labels":{"apollo.conversation":"claude/old","apollo.conversation-pid":"20"},"foreground":{"pid":20,"argv":argv},"status":null});
        if let Some(agent) = agent { record["agent"] = agent; }
        record
    };
    let found = |pid: u32, group: Value| Some(json!({"kind":"amp","pid":pid,"started_ms":1,"group":group,"conversation":"one"}));
    let node = json!(["node", "/srv/start.js"]);
    // What core lists, and the kind of agent that is in the list. `None`: none is.
    let cases = [
        (record("t1", node.clone(), found(20, json!(20))), Some("amp")),
        // Below npm's launcher, which leads the group.
        (record("t1", node.clone(), found(31, json!(20))), Some("amp")),
        // Windows has no groups.
        (record("t1", node.clone(), found(31, Value::Null)), Some("amp")),
        // One from before: something else is in front by now.
        (record("t1", node.clone(), found(9, json!(9))), None),
        // Core knows none, or is an older one: the table of the app has more.
        (record("t1", json!(["goose"]), Some(Value::Null)), Some("goose")),
        (record("t1", json!(["claude"]), None), Some("claude")),
        (record("t1", node, Some(Value::Null)), None),
    ];
    for (record, kind) in cases {
        view.update_in(cx, |this, window, cx| {
            this.core = crate::apc::with_test_rpc(|_| Some(Ok(json!({}))));
            if this.model.space("s").is_none() { this.model.add_space("s", "", "/src", crate::model::Tab::new("t", "", "p", "t1")); }
            this.terminals_listed(json!({"terminals":[record]}), window, cx);
            this.publish(cx);
            let listed = crate::mods::published("agents").as_array().unwrap().clone();
            assert_eq!(listed.first().map(|agent| agent["program"]["key"].as_str().unwrap()), kind, "{record}");
            assert_eq!((this.agent_kind("t1").as_deref(), this.model.status("t1")), (kind, kind.map(|_| "idle")), "{record}");
            let said = if kind == Some("amp") { "one" } else { "old" };
            assert_eq!(this.conversation("t1", record.as_object().unwrap()), Some(said), "{record}");
            // The shell is in front while it is stopped.
            let mut stopped = record.clone();
            stopped["suspended"] = true.into();
            this.terminals_listed(json!({"terminals":[stopped]}), window, cx);
            assert_eq!(this.model.status("t1"), None, "{record}");
        });
    }
    // Nothing is in front yet, or any more.
    view.update_in(cx, |this, window, cx| {
        let mut nothing = record("t1", json!(["x"]), found(20, Value::Null));
        for front in [Value::Null, json!({"pid":null,"argv":null})] {
            nothing["foreground"] = front;
            this.terminals_listed(json!({"terminals":[nothing]}), window, cx);
            assert_eq!(this.model.status("t1"), None, "{nothing}");
        }
    });
}

#[test]
fn an_agent_that_another_one_started_calls_once_when_it_needs_the_person() {
    in_own_process("child_calls");
}

#[gpui::test]
fn child_calls(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("child_calls") { return; }
    let (view, cx, _requests) = with_a_child(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    // t3 is of t1, t5 of an agent in none of the spaces.
    let mut now = |state: &str| {
        let terminal = |address: &str, parent: Value, state: &str| json!({"address":address,"parent":parent,"state":"live","title":address,"labels":if address == "t8" { json!({"tui.popup":"1"}) } else { json!({}) },"created_ms":1,"status":{"state":state,"app":"claude-code"},"foreground":{"argv":["claude"]}});
        view.update_in(cx, |this, window, cx| this.terminals_listed(json!({"terminals":[terminal("t1", json!(null), "working"), terminal("t2", json!(null), "idle"), terminal("t9", json!(null), "working"),
            terminal("t8", json!(null), "working"), terminal("t3", json!("t1"), state), terminal("t5", json!("t8"), state)]}), window, cx));
        cx.executor().advance_clock(std::time::Duration::from_secs(3));
        cx.run_until_parked();
        view.update_in(cx, |this, _, _| {
            let toasts = this.overlays.iter().filter(|o| o.kind == super::OverlayKind::Toast).filter_map(|o| o.instance.as_ref()).map(|i| i.props.clone()).collect::<Vec<_>>();
            this.overlays.clear();
            toasts.iter().map(|p| format!("{} | {} | {}", p["title"].as_str().unwrap(), p["body"].as_str().unwrap(), p["action"]["args"]["terminal"].as_str().unwrap())).collect::<Vec<_>>()
        })
    };
    assert_eq!(now("working"), [""; 0]);
    let called = now("blocked");
    assert_eq!(called.len(), 1, "{called:?}");
    assert_eq!(called, ["Claude Code needs you | local | t3"], "the space, and no tab that nobody named");
    for state in ["blocked", "working", "done", "working", "idle"] { assert_eq!(now(state), [""; 0], "{state}"); }
    assert_eq!(now("blocked").len(), 1, "the next question");
}
