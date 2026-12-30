/// Two spaces here and one on `box`: `w1` has a tab with two panes and a tab with one. What core is
/// asked goes to the receiver.
fn with_spaces<'a>(cx: &'a mut gpui::TestAppContext) -> (gpui::Entity<super::AppWindow>, &'a mut gpui::VisualTestContext, std::sync::mpsc::Receiver<(String, serde_json::Value)>) {
    use crate::model::Tab;
    use serde_json::json;
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"column","children":[{"id":"main","type":"block","content":{"tab":"active"}}]}));
    let mut model = crate::model::Model::default();
    model.add_space("w1", "storefront", "/code/storefront", Tab::new("w1:t1", "", "w1:p1", "t1"));
    model.split("w1:p1", crate::layout::Axis::Row, "w1:p2", "t2");
    model.add_tab_unselected("w1", Tab::new("w1:t2", "", "w1:p3", "t3"));
    model.add_space("w2", "docs", "/code/docs", Tab::new("w2:t1", "", "w2:p1", "t4"));
    model.add_space("box/w1", "there", "/srv", Tab::new("box/w1:t1", "", "box/w1:p1", "box/t1"));
    model.space_mut("box/w1").unwrap().machine = Some("box".into());
    // The layouts that both cores have, and what is written there.
    let mut documents: std::collections::HashMap<_, _> = [None, Some("box")].map(|on| (on.unwrap_or_default().to_owned(), (1, json!(crate::shared::Shared::of(&model, on, 1).layout())))).into();
    let terminal = |address: &str| json!({"address":address,"state":"live","title":address,"labels":{},"created_ms":1,"cwd":"/code/storefront","status":{"state":"working","app":"claude-code"},"foreground":{"argv":["claude"],"cwd":"/code/storefront"}});
    let list: Vec<_> = ["t1", "t2", "t3", "t4", "box/t1"].map(terminal).into();
    let (send, requests) = std::sync::mpsc::channel();
    let mut live = list.clone();
    let core = crate::apc::with_test_rpc(move |request| {
        let (method, params) = (request["method"].as_str().unwrap().to_owned(), request["params"].clone());
        let _ = send.send((method.clone(), params.clone()));
        let of = params["on"].as_str().unwrap_or_default();
        Some(Ok(match method.as_str() {
            "doc.get" | "doc.set" if params["name"] == apollo_layout::DOCUMENT => {
                let (version, value) = documents.get_mut(of).unwrap();
                if method == "doc.set" { (*version, *value) = (*version + 1, params["value"].clone()); }
                json!({"version":*version,"value":value.clone()})
            }
            "terminal.run" => {
                live.push(terminal(&format!("t{}", 15 + live.len())));
                live.last().unwrap().clone()
            }
            "terminal.list" => json!({"terminals":live.iter().filter(|t| t["address"].as_str().unwrap().starts_with("box/") == (of == "box")).collect::<Vec<_>>()}),
            "terminal.clear" => json!({"cleared": params["terminal"] != "t2"}),
            "terminal.read" => json!({"text":"one\ntwo\n","complete":true,"how":"history"}),
            _ => json!({}),
        }))
    });
    view.update_in(cx, |this, window, cx| {
        this.core = core;
        for machine in ["", "box"] { this.documents.entry(machine.into()).or_default().available = true; }
        this.model = model;
        this.terminals_listed(json!({"terminals":list}), window, cx);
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
    for (args, why) in [
        (json!({"to":"box/w1"}), "stays on its machine"),
        (json!({"pane":"box/w1:p1","to":"w1:t1"}), "stays on its machine"),
        (json!({"pane":"w9:p1","to":"tab"}), "no pane"),
        (json!({"to":"w9:t1"}), "no tab, space or pane"),
        (json!({"to":7}), "pane.move to"),
        (json!({"to":"w1:t1","place":"left"}), "place"),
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
