#[test]
fn a_pane_hidden_before_first_paint_still_attaches() {
    in_own_process("unpainted_hidden_pane");
}

#[gpui::test]
fn unpainted_hidden_pane(cx: &mut gpui::TestAppContext) {
    if !running_alone("unpainted_hidden_pane") { return; }
    let plain = serde_json::json!({"id": "context", "type": "block", "content": {"tab": "active"}});
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", plain);
    view.update_in(cx, |this, window, cx| {
        this.folders.retain(|id, _| id == "size-probe");
        this.core = crate::apc::offline();
        this.model = crate::model::Model::default();
        let mut tab = super::Tab::new("tab", "", "a", "probe-a");
        tab.root.split("a", super::Axis::Row, crate::model::pane("b", "probe-b"), "split".into());
        this.model.add_space("space", "test", "/", tab);
        this.sync(window, cx);
        assert!(!this.terms["b"].view.read(cx).lost);
        this.model.tab_mut("tab").unwrap().zoomed = Some("a".into());
        this.sync(window, cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    assert!(view.update(cx, |this, cx| this.terms["b"].view.read(cx).lost),
        "the hidden pane must attempt to attach without ever being painted");
}

#[test]
fn a_covered_pane_attaches_without_painting() {
    in_own_process("covered_pane_deadline");
}

#[gpui::test]
fn covered_pane_deadline(cx: &mut gpui::TestAppContext) {
    if !running_alone("covered_pane_deadline") { return; }
    let plain = serde_json::json!({"id": "context", "type": "block", "content": {"tab": "active"}});
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", plain);
    view.update_in(cx, |this, window, cx| {
        this.folders.retain(|id, _| id == "size-probe");
        this.core = crate::apc::offline();
        this.model = crate::model::Model::default();
        this.model.add_space("space", "test", "/", super::Tab::new("tab", "", "a", "probe-a"));
        this.sync(window, cx);
        this.live.insert("replacement".into(), serde_json::json!({"state": "live"}));
        this.swapped.insert("a".into(), "replacement".into());
        this.sync(window, cx);
    });
    cx.run_until_parked();
    cx.executor().advance_clock(std::time::Duration::from_millis(100));
    cx.run_until_parked();
    assert!(view.update(cx, |this, cx| this.terms["a"].view.read(cx).lost),
        "a covered original pane must still attempt to attach");
}

#[test]
fn an_agent_only_layout_fits_its_pane_before_attaching() {
    in_own_process("agent_only_first_fit");
}

#[gpui::test]
fn agent_only_first_fit(cx: &mut gpui::TestAppContext) {
    if !running_alone("agent_only_first_fit") { return; }
    let layout = serde_json::json!({"id": "agent", "type": "block", "content": {"agent": "focused"}});
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", layout);
    view.update_in(cx, |this, window, cx| {
        this.folders.retain(|id, _| id == "size-probe");
        this.core = crate::apc::offline();
        this.model = crate::model::Model::default();
        this.model.add_space("space", "test", "/", super::Tab::new("tab", "", "a", "probe-a"));
        this.live.insert("probe-a".into(), serde_json::json!({"state": "live"}));
        this.agent = Some("probe-a".into());
        this.sync(window, cx);
        assert!(!this.terms["a"].view.read(cx).lost);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    cx.run_until_parked();
    view.update(cx, |this, cx| {
        let terminal = this.terms["a"].view.read(cx);
        assert!(terminal.lost, "the drawn agent pane must attach before the deadline");
        assert_ne!(terminal.dimensions(), (120, 40), "replay must use agent-block layout");
    });
}

#[test]
fn initial_pane_size_matches_the_rendered_terminal() {
    in_own_process("initial_pane_size");
}

#[gpui::test]
fn initial_pane_size(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    use super::Axis::{Column, Row};
    if !running_alone("initial_pane_size") { return; }
    let plain = json!({"id": "context", "type": "block", "content": {"tab": "active"}});
    let framed = json!({"id": "context", "type": "block", "padding": [8, 10],
        "border": {"width": 1, "color": "border"},
        "content": {"tab": "active", "pane": {
            "gap": 6, "border": {"width": 2, "color": "border"},
            "header": {"height": 23, "content": {"mod": "size-probe"}}
        }}
    });
    let main: serde_json::Value = serde_json::from_str(include_str!("../../defaults/layouts/main.json")).unwrap();
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", plain.clone());
    for (label, layout, steps) in [
        ("lone", plain.clone(), vec![]),
        ("right", plain.clone(), vec![Row]),
        ("down", plain.clone(), vec![Column]),
        ("nested", plain.clone(), vec![Row, Column, Row]),
        ("constrained-max", plain.clone(), vec![Row]),
        ("constrained-min", plain.clone(), vec![Row]),
        ("constrained-mixed", plain.clone(), vec![Row, Row]),
        ("thick-border", json!({"id": "context", "type": "block", "padding": [8, 10],
            "border": {"width": 20, "color": "border"}, "content": {"tab": "active"}}), vec![Row]),
        ("headers-padding", framed, vec![Row, Column]),
        ("main-right", main.clone(), vec![Row]),
        ("main-down", main.clone(), vec![Column]),
        ("main-nested", main, vec![Row, Column, Row]),
    ] {
        let mut root = crate::model::pane("a", "probe-a");
        let mut target = "a".to_owned();
        for (i, &axis) in steps.iter().enumerate().take(steps.len().saturating_sub(1)) {
            let next = format!("p{i}");
            root.split(&target, axis, crate::model::pane(&next, &format!("probe-{next}")), format!("s{i}"));
            target = next;
        }
        view.update_in(cx, |this, window, cx| {
            this.folders.retain(|id, _| id == "size-probe");
            this.chrome = serde_json::from_value(layout).unwrap();
            this.bounds.borrow_mut().clear();
            this.model = crate::model::Model::default();
            let mut tab = super::Tab::new("tab", "", "a", "probe-a");
            tab.root = root.clone();
            tab.focus(&target);
            this.model.add_space("space", "test", "/", tab);
            this.sync(window, cx);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        if let Some(&axis) = steps.last() {
            root.split(&target, axis, crate::model::pane("new", "probe-new"), "last".into());
            target = "new".into();
        }
        match label {
            "constrained-max" => root.find_mut("a").unwrap().max = Some(100.0),
            "constrained-min" => root.find_mut("a").unwrap().min = Some(1000.0),
            "constrained-mixed" => {
                root.find_mut("a").unwrap().min = Some(1100.0);
                root.find_mut("p0").unwrap().max = Some(100.0);
            }
            _ => {}
        }
        let predicted = view.update_in(cx, |this, window, _| this.initial_size(&root, &target, window)).expect(label);
        view.update_in(cx, |this, window, cx| {
            let tab = &mut this.model.spaces[0].tabs[0];
            tab.root = root.clone();
            tab.focus(&target);
            this.sync(window, cx);
        });
        cx.update(|window, cx| window.draw(cx).clear(cx));
        let actual = view.update(cx, |this, cx| this.terms[&target].view.read(cx).dimensions());
        let delta = (predicted.0.abs_diff(actual.0), predicted.1.abs_diff(actual.1));
        eprintln!("{label}: initial {predicted:?}, rendered {actual:?}, delta {delta:?} cells");
        assert_eq!(predicted, actual, "{label}: initial size must match the rendered grid exactly");
    }
}

#[test]
fn hidden_tabs_follow_the_window() {
    in_own_process("hidden_tabs_follow");
}

#[gpui::test]
fn hidden_tabs_follow(cx: &mut gpui::TestAppContext) {
    use gpui::{px, size};
    if !running_alone("hidden_tabs_follow") { return; }
    let mut main: serde_json::Value = serde_json::from_str(include_str!("../../defaults/layouts/main.json")).unwrap();
    main["options"] = serde_json::json!({"gap":{"kind":"switch","label":"Wide gap","default":false,
        "set":{"on":{"main":{"content":{"pane":{"gap":120}}}}}}});
    main["children"].as_array_mut().unwrap().push(serde_json::json!({
        "id":"click-target","type":"block","hidden":true,"size":{"px":0},"content":{"mod":"size-probe"}
    }));
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", main);
    // Tab "a" has two panes side by side; tab "b" is the one shown.
    let mut root = crate::model::pane("a", "probe-a");
    root.split("a", super::Axis::Row, crate::model::pane("a2", "probe-a2"), "s".into());
    view.update_in(cx, |this, window, cx| {
        this.folders.retain(|id, _| id == "size-probe");
        this.model = crate::model::Model::default();
        let mut tab = super::Tab::new("ta", "", "a", "probe-a");
        tab.root = root;
        tab.focus("a2");
        this.model.add_space("space", "test", "/", tab);
        this.model.add_tab("space", super::Tab::new("tb", "", "b", "probe-b"));
        this.sync(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let dims = |cx: &mut gpui::VisualTestContext| view.update(cx, |this, cx| ["a", "a2"].map(|p| this.terms[p].view.read(cx).dimensions()));
    let before = dims(cx);
    cx.simulate_resize(size(px(1400.0), px(900.0)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    // The first tick after a change waits for the window to settle; the second sizes them.
    view.update_in(cx, |this, window, cx| this.fit_hidden_tabs(window, cx));
    assert_eq!(dims(cx), before, "a tick right after a change must leave hidden tabs alone");
    view.update_in(cx, |this, window, cx| this.fit_hidden_tabs(window, cx));
    let fitted = dims(cx);
    eprintln!("hidden tab: {before:?} before the window grew, {fitted:?} once it settled");
    assert_ne!(fitted, before, "a settled window must size the hidden tab's terminals");
    view.update_in(cx, |this, window, cx| {
        let root = &this.model.tab_of("a").unwrap().root;
        let before_click = this.initial_size(root, "a", window).unwrap();
        this.run("layout.show", serde_json::json!({"id":"click-target"}), window, cx);
        let root = &this.model.tab_of("a").unwrap().root;
        assert_eq!(this.initial_size(root, "a", window), Some(before_click));
    });

    let settings = crate::settings::path();
    std::fs::write(&settings, r#"{"layouts":{"test":{"gap":true}}}"#).unwrap();
    view.update_in(cx, |this, window, cx| {
        this.watched.settings = None;
        this.reload_config(window, cx);
        let root = &this.model.tab_of("a").unwrap().root;
        assert!(this.initial_size(root, "a", window).is_none(), "a new style cannot use old context bounds");
        this.fit_hidden_tabs(window, cx);
    });
    assert_eq!(dims(cx), fitted);
    cx.update(|window, cx| window.draw(cx).clear(cx));
    view.update_in(cx, |this, window, cx| this.fit_hidden_tabs(window, cx));
    assert_eq!(dims(cx), fitted, "the first measured tick must wait");
    view.update_in(cx, |this, window, cx| this.fit_hidden_tabs(window, cx));
    let with_gap = dims(cx);
    assert!(with_gap.iter().zip(fitted).all(|(after, before)| after.0 < before.0 && after.1 == before.1));
    // Shown, the panes draw with the size they were given: nothing changes.
    view.update_in(cx, |this, window, cx| {
        this.model.select_tab("ta");
        this.sync(window, cx);
    });
    cx.update(|window, cx| window.draw(cx).clear(cx));
    assert_eq!(dims(cx), with_gap, "hidden tabs must have been sized as their panes draw them");
}

#[test]
fn a_script_reads_where_a_pane_is_and_gives_it_a_share() {
    in_own_process("exact_pane_places");
}

#[gpui::test]
fn exact_pane_places(cx: &mut gpui::TestAppContext) {
    use serde_json::json;
    if !running_alone("exact_pane_places") { return; }
    let plain = json!({"id": "context", "type": "block", "content": {"tab": "active", "pane": {"gap": 10}}});
    let (view, cx) = open_window(cx, "size-probe", "export default () => null;", plain);
    // In the back: a | (b over c). In front: another tab, with d zoomed beside e.
    view.update_in(cx, |this, window, cx| {
        this.folders.retain(|id, _| id == "size-probe");
        this.model = crate::model::Model::default();
        let mut back = super::Tab::new("back", "", "a", "probe-a");
        back.root.split("a", super::Axis::Row, crate::model::pane("b", "probe-b"), "row".into());
        back.root.split("b", super::Axis::Column, crate::model::pane("c", "probe-c"), "column".into());
        this.model.add_space("space", "test", "/", back);
        let mut front = super::Tab::new("front", "", "d", "probe-d");
        front.root.split("d", super::Axis::Row, crate::model::pane("e", "probe-e"), "other".into());
        front.zoomed = Some("d".into());
        this.model.add_tab("space", front);
        this.documents.entry(String::new()).or_default().available = true;
        this.sync(window, cx);
    });
    cx.simulate_resize(gpui::size(gpui::px(1010.0), gpui::px(610.0)));
    cx.update(|window, cx| window.draw(cx).clear(cx));
    let run = |name: &str, args: serde_json::Value, cx: &mut gpui::VisualTestContext| view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
    let info = |pane: &str, cx: &mut gpui::VisualTestContext| run("pane.info", json!({ "pane": pane }), cx);
    let place = |v: &serde_json::Value| ["x", "y", "width", "height"].map(|k| v[k].as_f64().unwrap());
    let sides = |v: &serde_json::Value| ["left", "right", "up", "down"].map(|k| v[k].as_str().map(str::to_owned));

    let c = info("c", cx);
    let (width, height) = (c["tab_width"].as_f64().unwrap(), c["tab_height"].as_f64().unwrap());
    let (half, low) = (((width - 10.0) / 2.0).round(), ((height - 10.0) / 2.0).round());
    let near = |got: [f64; 4], want: [f64; 4]| assert!(got.iter().zip(want).all(|(a, b)| (a - b).abs() <= 1.0), "{got:?}, not {want:?}");
    near(place(&c), [half + 10.0, low + 10.0, half, low]);
    assert_eq!((c["share"].clone(), sides(&c)), (json!({ "width": 0.5, "height": 0.5 }), [Some("a".into()), None, Some("b".into()), None]));
    assert!(c["columns"].as_u64().unwrap() > 20 && c["rows"].as_u64().unwrap() > 5, "{c}");
    // Beside a zoomed one, its place is that of the split.
    assert_eq!(info("e", cx)["left"], "d");
    assert_eq!(info("d", cx)["zoomed"], true);

    // From either side of the border, in a tab that isn't shown, and it stays in the back.
    assert_eq!(run("pane.resize", json!({ "pane": "c", "direction": "left", "share": 0.25 }), cx), json!({ "share": 0.25 }));
    let (a, c) = (info("a", cx), info("c", cx));
    assert_eq!((&a["share"]["width"], &c["share"]["width"], &c["share"]["height"]), (&json!(0.75), &json!(0.25), &json!(0.5)));
    near(place(&c), [((width - 10.0) * 0.75).round() + 10.0, low + 10.0, ((width - 10.0) * 0.25).round(), low]);
    assert_eq!(run("pane.resize", json!({ "pane": "a", "direction": "right", "share": 0.001 }), cx), json!({ "share": 0.05 }));
    view.update(cx, |this, _| assert_eq!(this.model.active_tab().unwrap().id, "front"));
    for (args, why) in [
        (json!({ "pane": "a", "direction": "up", "share": 0.5 }), "above or below"),
        (json!({ "pane": "a", "direction": "right", "share": 2 }), "between 0 and 1"),
        (json!({ "pane": "a", "direction": "right", "share": 0.5, "px": 3 }), "not both"),
        (json!({ "pane": "gone", "direction": "right", "share": 0.5 }), "no pane"),
    ] {
        assert!(run("pane.resize", args, cx)["error"].as_str().unwrap().contains(why));
    }
    assert!(info("gone", cx)["error"].is_string());
}
