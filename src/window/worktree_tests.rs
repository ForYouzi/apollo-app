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
        // One that a key names is the one it asks about, not the one that is shown.
        this.run("worktree.remove", json!({"branch":"topic","machine":"box"}), window, cx);
        let props = this.overlays.iter().map(|o| this.copies[&o.slot].inst.props.clone()).next().unwrap();
        assert_eq!((&props["branch"], &props["path"], &props["machine"]), (&json!("topic"), &Value::Null, &json!("box")), "{props}");
        this.run("overlay.close", json!({}), window, cx);
        // A no is like no word at all: a person is asked, and a script refused.
        for command in crate::commands::COMMANDS {
            for key in command.args.iter().map(|a| a.name).filter(|name| matches!(*name, "confirmed" | "check")) {
                let args = match command.name {
                    "space.close" => json!({"id":"s1"}), "tab.close" => json!({"id":"a"}), "worktree.remove" => json!({"space":"s1"}), "machine.remove" => json!({"machine":"box"}),
                    "pane.close" => json!({"pane":"pa"}), "terminal.kill" => json!({"terminal":"ta"}),
                    other => panic!("{other}: say here what it closes"),
                };
                let mut no = args.clone();
                no[key] = json!(false);
                let mut answers = [args, no].map(|args| {
                    let said = this.run_as(command.name, args.clone(), true, window, cx);
                    let dialogs: Vec<_> = this.overlays.iter().map(|o| { let mut props = this.copies[&o.slot].inst.props.clone(); props["overlay"].take(); props["command"]["args"]["plan"].take(); props }).collect();
                    assert!(said["error"].is_string() || dialogs.len() == 1, "{} {args}: {said} {dialogs:?}", command.name);
                    if !dialogs.is_empty() { this.run("overlay.close", json!({}), window, cx); }
                    assert!(this.model.tab("a").is_some());
                    (said, dialogs, this.run_as(command.name, args, false, window, cx))
                }).into_iter();
                assert_eq!(answers.next(), answers.next(), "{} {key}", command.name);
                assert!(this.model.tab("a").is_some());
            }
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

/// Only what was asked for goes: a text is no yes, and a space that nobody named stays.
#[test]
fn a_worktree_goes_only_as_it_was_confirmed() {
    in_own_process("worktree_confirmed");
}

#[gpui::test]
fn worktree_confirmed(cx: &mut gpui::TestAppContext) {
    use serde_json::{Value, json};
    if !running_alone("worktree_confirmed") { return; }
    let root = crate::test_tmp().join(format!("apollo-worktree-confirmed-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("shop")).unwrap();
    #[cfg(not(windows))]
    let root = root.canonicalize().unwrap();
    let git = |args: &[&str]| {
        let done = std::process::Command::new("git").current_dir(root.join("shop")).args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).output().unwrap();
        assert!(done.status.success(), "{args:?}: {done:?}");
    };
    git(&["init", "-q", "--initial-branch=main"]);
    git(&["commit", "-q", "--allow-empty", "-m", "first"]);
    let tree = |name: &str| root.join(name).to_str().unwrap().replace('\\', "/");
    for name in ["one", "two"] { git(&["worktree", "add", "-q", "-b", name, &tree(name)]); }

    let (view, cx) = open_window(cx, "unused", "", json!({"id":"test","type":"row","children":[]}));
    view.update_in(cx, |this, _, _| {
        this.documents.entry(String::new()).or_default().available = true;
        for (id, folder) in [("main", tree("shop")), ("a", tree("shop")), ("b", tree("one"))] {
            this.model.add_space(id, id, &folder, crate::model::Tab::new(&format!("t-{id}"), "", &format!("p-{id}"), &format!("x-{id}")));
        }
    });
    let mut asked = |args: Value| {
        let (reply, answer) = async_channel::bounded(1);
        view.update_in(cx, |this, window, cx| this.handle(super::Request::Ask { name: "worktree.remove".into(), args, reply }, window, cx));
        for _ in 0..5 { cx.run_until_parked(); cx.executor().advance_clock(std::time::Duration::from_millis(50)); }
        let said = answer.try_recv().unwrap();
        (said, view.read_with(cx, |this, _| this.model.spaces.iter().map(|s| s.id.clone()).collect::<Vec<_>>()))
    };
    let stays = |(said, spaces): (Value, Vec<String>), why: &str| {
        assert!(said["error"].as_str().is_some_and(|said| said.contains(why)), "{said}");
        assert!(root.join("one").is_dir() && spaces == ["main", "a", "b"], "{spaces:?}");
    };
    let about = |space: &str| json!({ "space": space, "folder": tree("one"), "path": tree("one"), "confirmed": true });
    for key in ["check", "confirmed"] {
        for wrong in [json!("true"), json!("false"), json!(1)] {
            let mut args = about("b");
            args[key] = wrong;
            stays(asked(args), "is true or false");
        }
    }
    // It was asked for a space that is elsewhere by now, or gone: the one that is there stays.
    stays(asked(about("a")), "Nothing was removed");
    stays(asked(about("gone")), "Nothing was removed");
    // The dialog says so when no space was there: one that came since stays.
    stays(asked(about("")), "Nothing was removed: b is in");
    // Without a folder a space says which repository, and the worktree's own space closes.
    let (gone, spaces) = asked(json!({ "space": "main", "branch": "one", "confirmed": true }));
    assert!(gone["error"].is_null() && !root.join("one").exists() && spaces == ["main", "a"], "{gone} {spaces:?}");
    // No space is there: nothing else has to close.
    let (gone, spaces) = asked(json!({ "space": "gone", "folder": tree("two"), "path": tree("two"), "confirmed": true }));
    assert!(gone["error"].is_null() && !root.join("two").exists() && spaces == ["main", "a"], "{gone} {spaces:?}");
    std::fs::remove_dir_all(&root).unwrap();
}
