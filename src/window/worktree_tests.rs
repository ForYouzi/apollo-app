/// A key opens the dialog; a script gets a reason, and a mod gets what a command answers.
#[test]
fn a_key_asks_for_a_worktree_and_a_script_never_does() {
    in_own_process("worktree_commands");
}

#[gpui::test]
fn worktree_commands(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("worktree_commands") { return; }
    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    let shown = |this: &super::AppWindow| this.overlays.iter().map(|o| { let copy = &this.copies[&o.slot].inst; (copy.name.clone(), copy.props["action"].clone(), copy.props["space"].clone()) }).collect::<Vec<_>>();
    view.update_in(cx, |this, window, cx| {
        this.documents.entry(String::new()).or_default().available = true;
        this.model.add_space("s1", "one", "/repo", crate::model::Tab::new("a", "", "pa", "ta"));
        for action in ["new", "open", "remove"] {
            this.run(&format!("worktree.{action}"), json!({}), window, cx);
            assert_eq!(shown(this), [("worktree".to_owned(), json!(action), json!("s1"))]);
            this.run("overlay.close", json!({}), window, cx);
        }
        for (name, args, why) in [
            ("worktree.open", json!({}), "needs branch or path"), ("worktree.remove", json!({}), "needs space, path or branch"),
            ("worktree.new", json!({"space":"gone"}), "no space"), ("worktree.new", json!({"from":3}), "from is a text"),
            ("worktree.new", json!({"machine":"box"}), "no machine called box"),
        ] {
            let said = this.run_as(name, args, false, window, cx);
            assert!(said["error"].as_str().is_some_and(|said| said.contains(why)), "{name}: {said}");
        }
        assert!(shown(this).is_empty());
    });
    // What a mod asks: at once, and after the program there answered.
    let mut asked = |name: &str, args: Value| {
        let (reply, answer) = async_channel::bounded(1);
        view.update_in(cx, |this, window, cx| this.handle(super::Request::Ask { name: name.into(), args, reply }, window, cx));
        for _ in 0..5 { cx.run_until_parked(); cx.executor().advance_clock(std::time::Duration::from_millis(50)); }
        answer.try_recv().unwrap()
    };
    assert_eq!(asked("space.select", json!({"id":"s1"})), json!({"ok":true}));
    assert!(asked("no.such", Value::Null)["error"].is_string());
    let outside = asked("worktree.list", json!({"folder":"/"}));
    assert_eq!((&outside["repo"], &outside["worktrees"], &outside["error"]), (&Value::Null, &json!([]), &Value::Null), "{outside}");
}
