//! `worktree.*` as a script runs them, here and on another machine.
use super::*;
use super::on_core::{Machine, start};

impl Look {
    fn answers(&mut self, name: &str, args: Value) -> Value {
        let (tx, rx) = std::sync::mpsc::channel();
        let now = self.edit(|this, window, cx| this.run_command(name, args, false, &mut Some(tx), window, cx));
        for _ in 0..1000 {
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(50));
            match rx.try_recv() {
                Ok(answer) => return answer,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return now,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        panic!("{name}: no answer")
    }
}

fn git(folder: &std::path::Path, args: &[&str]) {
    let done = std::process::Command::new("git").current_dir(folder).args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
}

/// Made, listed, opened and removed; `machine` is "" for this computer.
fn whole_life(look: &mut Look, home: &std::path::Path, machine: &str) {
    let code = home.join("code");
    std::fs::create_dir_all(&code).unwrap();
    git(&code, &["init", "-q", "--initial-branch=main", "shop"]);
    // Git says it with slashes, and a folder of a Mac by where its links lead.
    let shop = code.join("shop").canonicalize().unwrap();
    let shop = if cfg!(windows) { PathBuf::from(shop.to_str().unwrap().trim_start_matches(r"\\?\").replace('\\', "/")) } else { shop };
    git(&shop, &["commit", "-q", "--allow-empty", "-m", "first"]);
    git(&shop, &["checkout", "-q", "-b", "develop"]);
    git(&shop, &["commit", "-q", "--allow-empty", "-m", "second"]);
    let about = |more: Value| {
        let mut args = json!({ "folder": shop, "machine": machine });
        args.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        args
    };
    let shell = json!(sleeper());
    let made = look.answers("worktree.new", about(json!({ "from": "main", "name": "try it", "argv": shell, "focus": false })));
    let (path, space) = (made["path"].as_str().unwrap_or_else(|| panic!("{made}")).to_owned(), made["space"].clone());
    assert!(made["branch"].as_str().unwrap().starts_with("worktree/") && path.contains("/.apollo/worktrees/shop/worktree-"), "{made}");
    assert_eq!(made["terminal"].as_str().unwrap().contains('/'), !machine.is_empty(), "{made}");
    look.wait();
    look.edit(|this, _, _| {
        let made = this.model.space(space.as_str().unwrap()).unwrap();
        assert_eq!((made.name.as_str(), made.machine.as_deref().unwrap_or_default()), ("try it", machine));
    });

    let list = look.answers("worktree.list", about(json!({})));
    assert_eq!((&list["repo"], &list["linked"], list["worktrees"].as_array().unwrap().len()), (&json!("shop"), &json!(false), 2), "{list}");
    assert_eq!((&list["worktrees"][0]["main"], &list["worktrees"][1]["space"], &list["worktrees"][1]["branch"]), (&json!(true), &space, &made["branch"]), "{list}");
    // By its space alone, and one that has no space gets one.
    assert_eq!(look.answers("worktree.list", json!({ "space": space }))["linked"], true);
    assert_eq!(look.answers("worktree.open", about(json!({ "branch": made["branch"] })))["space"], space);
    let opened = look.answers("worktree.open", about(json!({ "branch": "develop" })));
    assert_eq!(opened["path"].as_str(), shop.to_str(), "{opened}");
    assert_ne!(opened["space"], space);

    let refused = |look: &mut Look, args: Value, why: &str| {
        let said = look.answers("worktree.remove", args);
        assert!(said["error"].as_str().is_some_and(|said| said.contains(why)), "{said}");
        assert!(std::path::Path::new(&path).is_dir());
        assert!(look.edit(|this, _, _| this.model.space(space.as_str().unwrap()).is_some()), "its space stays");
    };
    refused(look, json!({}), "needs space, path or branch");
    refused(look, about(json!({ "branch": "develop", "confirmed": true })), "main checkout");
    refused(look, about(json!({ "path": path })), "confirmed: true");
    std::fs::write(std::path::Path::new(&path).join("new.txt"), "work").unwrap();
    refused(look, json!({ "space": space, "confirmed": true }), "uncommitted changes");
    refused(look, about(json!({ "path": format!("{path}/.."), "confirmed": true })), "not in a git repository");
    let check = look.answers("worktree.remove", json!({ "space": space, "check": true }));
    assert_eq!((&check["loses"]["uncommitted"], &check["error"]), (&json!(true), &Value::Null), "{check}");
    let gone = look.answers("worktree.remove", json!({ "space": space, "confirmed": true, "force": true }));
    assert!(gone["error"].is_null() && !std::path::Path::new(&path).exists(), "{gone}");
    look.wait();
    look.edit(|this, _, _| {
        assert!(this.model.space(space.as_str().unwrap()).is_none());
        assert!(!this.live.contains_key(made["terminal"].as_str().unwrap()), "its terminal ended");
    });
    let branch = made["branch"].as_str().unwrap();
    git(&shop, &["show-ref", "--verify", &format!("refs/heads/{branch}")]);
}

#[::std::prelude::v1::test]
fn worktrees_come_and_go_by_command_on_a_real_core() {
    let Some((mut look, _)) = start() else { return };
    whole_life(&mut look, &PathBuf::from(std::env::var_os("HOME").unwrap()), "");
}

#[::std::prelude::v1::test]
fn worktrees_of_another_machine_come_and_go_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    whole_life(&mut look, &home.join("box"), "box");
    assert!(!home.join(".apollo").exists(), "nothing was made here");
}

/// The dialog, on the same commands.
#[::std::prelude::v1::test]
fn the_worktree_dialog_makes_and_removes_one_on_a_real_core() {
    let Some((mut look, _)) = start() else { return };
    let home = PathBuf::from(std::env::var_os("HOME").unwrap());
    git(&home, &["init", "-q", "--initial-branch=main", "shop"]);
    git(&home.join("shop"), &["commit", "-q", "--allow-empty", "-m", "first"]);
    let person = |look: &mut Look, name: &str, args: Value| { look.edit(|this, window, cx| this.run(name, args, window, cx)); look.wait(); };
    person(&mut look, "space.new", json!({ "name": "shop", "folder": home.join("shop") }));
    person(&mut look, "worktree.new", json!({}));
    look.take("worktree-dialog-new");
    look.keys("t o p i c enter");
    look.wait();
    let made = home.join(".apollo/worktrees/shop/topic");
    assert!(made.is_dir());
    look.edit(|this, _, _| {
        assert!(this.overlays.is_empty(), "the dialog is gone");
        assert!(this.model.active_space().unwrap().folder.ends_with("/shop/topic"));
    });
    // One that a key names, from another space: that one goes, and the shown one stays.
    git(&home.join("shop"), &["worktree", "add", "-q", "-b", "other", "../other"]);
    person(&mut look, "worktree.remove", json!({ "branch": "other" }));
    assert!(home.join("other").is_dir(), "it asks first");
    look.keys("enter");
    look.wait();
    assert!(!home.join("other").exists() && made.is_dir());
    look.edit(|this, _, _| assert_eq!((this.overlays.len(), this.model.spaces.len()), (0, 2)));
    std::fs::write(made.join("new.txt"), "work").unwrap();
    person(&mut look, "worktree.remove", json!({}));
    look.take("worktree-dialog-remove");
    assert!(made.is_dir(), "it asks first");
    look.keys("enter");
    look.wait();
    assert!(!made.exists());
    look.edit(|this, _, _| assert_eq!((this.overlays.len(), this.model.spaces.len()), (0, 1)));
}
