//! Changes and Files are about the current agent's work: agents side by side in one tab, each in a
//! repository of its own, though their terminals began in the same folder.
use super::*;
use super::on_core::{Machine, start};

fn git(folder: &std::path::Path, args: &[&str]) {
    let done = std::process::Command::new("git").current_dir(folder).args(["-c", "user.name=Test", "-c", "user.email=test@example.com"]).args(args).output().unwrap();
    assert!(done.status.success(), "{args:?}: {done:?}");
}

/// What a mod draws now, its text and all.
fn drawn(look: &mut Look, name: &str) -> String {
    look.edit(|this, _, cx| this.copies.values().find(|c| c.inst.name == name).and_then(|c| c.root.as_ref()?.read(cx).drawn(cx)).unwrap_or_default())
}

/// Whose changed files it draws, and the header says whose it is.
fn whose(look: &mut Look, panel: &str) -> String {
    look.wait();
    look.wait();
    let text = drawn(look, panel);
    ["core", "app", "tui"].into_iter().filter(|name| text.contains(&format!("{name}-work.txt")) && text.contains(&format!("text \"{name}\""))).collect::<Vec<_>>().join(" and ")
}

/// Where the button of this name is in the bar on top, which each system has at another place. No press on the way is a click.
fn button(look: &mut Look, id: &str) -> (f32, f32) {
    let (button, y) = (gpui::MouseButton::Left, 21.);
    let found = (400..1200).rev().step_by(6).find(|x| {
        let position = point(px(*x as f32), px(y));
        look.point(*x as f32, y);
        let under = look.cx.update_window(look.window, |_, window, cx| {
            apollo_shell::watch_press(cx);
            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position: point(px(700.), px(600.)), click_count: 1, ..Default::default() }), cx);
            apollo_shell::under_press(position)
        }).unwrap();
        under.iter().any(|name| name.as_ref() == id)
    });
    (found.unwrap_or_else(|| panic!("no {id}")) as f32 - 6., y)
}

#[::std::prelude::v1::test]
fn changes_and_files_follow_the_current_agent_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let code = mods::home().join("code");
    let repos = ["core", "app", "tui"];
    for name in repos {
        let folder = code.join(name);
        std::fs::create_dir_all(&folder).unwrap();
        git(&folder, &["init", "-q", "--initial-branch=main"]);
        git(&folder, &["commit", "-q", "--allow-empty", "-m", "first"]);
        std::fs::write(folder.join(format!("{name}-work.txt")), format!("{name}\n")).unwrap();
    }
    // An agent whose program goes to its repository; its terminal began in the first one.
    let agent = |name: &str| script_file(&mods::home().join(format!("{name}.sh")), &format!("printf '\\033]7501;state=idle:app=codex\\033\\\\ready\\n'\ncd ../{name}\nexec cat\n"));
    look.run("space.new", json!({ "name": "Suite", "folder": code.join("core"), "argv": agent("core") }));
    look.wait();
    let first = look.edit(|this, _, _| this.model.focused_pane().unwrap());
    for name in &repos[1..] {
        look.run("pane.focus", json!({ "pane": first }));
        look.run("pane.split", json!({ "direction": "right", "argv": agent(name) }));
        look.wait();
    }
    let of = |look: &mut Look| {
        let list = core.call("terminal.list", json!({})).unwrap()["terminals"].as_array().unwrap().clone();
        repos.map(|name| {
            let t = list.iter().find(|t| t["argv"].to_string().contains(&format!("{name}.sh"))).unwrap_or_else(|| panic!("{list:?}"));
            assert!(t["cwd"].as_str().unwrap().ends_with("core"), "it began in core: {t}");
            let address = t["address"].as_str().unwrap().to_owned();
            look.edit(|this, _, _| (this.model.pane_of(&address).unwrap(), address.clone()))
        })
    };
    let agents = of(&mut look);
    until(&mut look, "each is in its repository", |look| look.edit(|this, _, _| repos.iter().zip(&agents).all(|(name, (_, t))| this.cwds.get(t).is_some_and(|c| c.ends_with(name)))));
    look.edit(|this, _, _| assert_eq!(this.model.active_tab().unwrap().root.panes().len(), 3));
    // By where they are: the tab has them side by side.
    let panes = [(380., "core"), (615., "tui"), (900., "app")];
    let (files, changes) = (button(&mut look, "panel-files"), button(&mut look, "panel-changes"));
    let mut wrong = Vec::new();
    let mut check = |what: String, is: String, want: &str| if is != want { wrong.push(format!("{what}: {is}, not {want}")); };
    for (x, name) in panes {
        look.click(x, 400., 1);
        look.click(changes.0, changes.1, 1);
        let is = whose(&mut look, "changes");
        check(format!("Changes after a click in the pane of {name}"), is, name);
        look.click(changes.0, changes.1, 1);
        look.wait();
    }
    // Any other way to the page: it is about the current agent as well.
    for (at, name) in [(0, "core"), (1, "app")] {
        look.edit(|this, window, cx| this.run("agent.focus", json!({ "terminal": agents[at].1 }), window, cx));
        look.wait();
        look.run("layout.select", json!({ "stack": "center", "child": "changes" }));
        let is = whose(&mut look, "changes");
        check(format!("Changes shown again after {name} was chosen in the list"), is, name);
    }
    // Chosen while the page is open, the page gives way.
    look.edit(|this, window, cx| this.run("agent.focus", json!({ "terminal": agents[2].1 }), window, cx));
    look.wait();
    look.click(changes.0, changes.1, 1);
    let is = whose(&mut look, "changes");
    check("Changes after tui was chosen with the page open".into(), is, "tui");
    // Comments are for the agent that works there, though its terminal began somewhere else.
    look.keys("n c f i x enter");
    look.wait();
    let text = drawn(&mut look, "changes");
    let to = text.split("Give 1 comment to ").nth(1).and_then(|rest| rest.split('"').next()).unwrap_or(&text).to_owned();
    check("A comment in tui is for".into(), to, "tui #3");
    look.click(changes.0, changes.1, 1);
    look.wait();
    look.click(files.0, files.1, 1);
    let is = whose(&mut look, "files");
    check("Files as it opens".into(), is, "tui");
    look.take("scopes-files");
    // The panes are narrower beside it.
    for (x, name) in [(350., "core"), (700., "app"), (520., "tui")] {
        look.click(x, 400., 1);
        let is = whose(&mut look, "files");
        check(format!("Files beside the terminals after a click in the pane of {name}"), is, name);
    }
    assert!(wrong.is_empty(), "{wrong:#?}");
}

/// The folders in the open list of worktrees, in its order, and where the keys are in it.
fn rows(look: &mut Look, panel: &str) -> Vec<String> {
    drawn(look, panel).lines().filter_map(|line| line.trim().strip_prefix("h_flex :id[Str(\"worktree-")?.split("\")]").next().map(str::to_owned))
        .filter(|id| id != "open" && id != "rows" && id != "list").collect()
}

/// Every worktree that Git lists is in the list of both panels, wherever it is, and opens there. `machine` is "" for this computer.
fn every_worktree(look: &mut Look, home: &std::path::Path, machine: &str) {
    let slashes = |path: &str| path.replace('\\', "/").trim_start_matches("//?/").to_lowercase();
    std::fs::create_dir_all(home.join("code/shop")).unwrap();
    std::fs::create_dir_all(home.join("elsewhere")).unwrap();
    let home = home.canonicalize().unwrap();
    let home = if cfg!(windows) { PathBuf::from(home.to_str().unwrap().trim_start_matches(r"\\?\")) } else { home };
    let shop = home.join("code/shop");
    git(&shop, &["init", "-q", "--initial-branch=main"]);
    git(&shop, &["commit", "-q", "--allow-empty", "-m", "first"]);
    let add = |name: &str, folder: PathBuf, detached: bool| {
        let path = folder.to_str().unwrap();
        git(&shop, &if detached { vec!["worktree", "add", "-q", "--detach", path] } else { vec!["worktree", "add", "-q", "-b", name, path] });
        std::fs::write(folder.join(format!("{name}-work.txt")), name).unwrap();
        folder
    };
    let far = add("far", home.join("elsewhere/far"), false);
    let beside = add("beside", home.join("code/beside"), false);
    let inside = add("inside", shop.join(".trees/inside"), false);
    let detached = add("detached", home.join("code/detached"), true);
    let locked = add("locked", home.join("code/locked"), false);
    git(&shop, &["worktree", "lock", "--reason", "on a disk", locked.to_str().unwrap()]);
    let quiet = home.join("code/quiet");
    git(&shop, &["worktree", "add", "-q", "-b", "quiet", quiet.to_str().unwrap()]);

    // The window is in front, as a person has it: it looks again by itself then.
    look.cx.update_window(look.window, |_, window, _| window.activate_window()).unwrap();
    look.run("space.new", json!({ "name": "shop", "folder": shop, "machine": machine, "argv": sleeper() }));
    look.wait();
    look.run("layout.show", json!({ "id": "panel" }));
    look.run("layout.select", json!({ "stack": "center", "child": "changes" }));
    look.run("changes.open", json!({}));
    let listed = |look: &mut Look, panel: &str, want: &str| {
        let end = Instant::now() + Duration::from_secs(30);
        while !drawn(look, panel).contains(want) { assert!(Instant::now() < end, "{panel} has no {want}: {}", drawn(look, panel)); look.wait(); }
    };
    let all = [("far", &far), ("beside", &beside), ("inside", &inside), ("detached", &detached), ("locked", &locked)];
    for panel in ["changes", "files"] {
        // The one that is shown isn't counted.
        listed(look, panel, if panel == "changes" { "5 more" } else { "4 more" });
        for (name, folder) in all {
            look.run(&format!("{panel}.{}", if panel == "files" { "open" } else { "focus" }), json!({}));
            look.wait();
            look.keys("b");
            look.wait();
            // Everything that Git has; the one without work is the only one that is folded away, and comes with a click.
            let now = rows(look, panel);
            assert_eq!(now.last().map(String::as_str), Some("older"), "{panel}, {name}: {}", drawn(look, panel));
            let here: std::collections::BTreeSet<_> = now.iter().map(|path| slashes(path)).filter(|path| path != "older").collect();
            let want: std::collections::BTreeSet<_> = [&shop].into_iter().chain(all.map(|(_, folder)| folder)).map(|path| slashes(path.to_str().unwrap())).collect();
            assert_eq!(here, want, "{panel} on {machine:?}");
            for _ in &now { look.keys("up"); }
            for _ in 0..now.iter().position(|path| slashes(path) == slashes(folder.to_str().unwrap())).unwrap() { look.keys("down"); }
            look.keys("enter");
            // One choice counts for both. Changes is too narrow here for its list of files: its row says which one it is, and
            // that there is one line.
            listed(look, "files", &format!("{name}-work.txt"));
            let parts: Vec<_> = folder.iter().rev().take(2).map(|part| part.to_str().unwrap()).collect();
            let end = Instant::now() + Duration::from_secs(30);
            loop {
                let text = drawn(look, "changes");
                if slashes(&text).contains(&format!("{}/{}\"", parts[1], parts[0])) && text.contains("text \"+1\"") { break; }
                assert!(Instant::now() < end, "changes never shows {name}: {text}");
                look.wait();
            }
        }
    }
    look.run("changes.focus", json!({}));
    look.wait();
    look.keys("b");
    for _ in 0..8 { look.keys("down"); }
    look.keys("enter");
    look.wait();
    let now = rows(look, "changes");
    assert!(now.iter().any(|path| slashes(path) == slashes(quiet.to_str().unwrap())), "under the older ones: {now:?}");
    look.take(&format!("scopes-worktrees{machine}"));
    look.keys("escape");

    // An agent adds one and removes the one on screen, while nobody does anything here.
    add("late", home.join("code/late"), false);
    git(&shop, &["worktree", "remove", "--force", "--force", locked.to_str().unwrap()]);
    for panel in ["changes", "files"] { listed(look, panel, "locked was removed."); listed(look, panel, "5 more"); }
    look.keys("b");
    look.wait();
    let now: Vec<_> = rows(look, "changes").iter().map(|path| slashes(path)).collect();
    assert!(now.contains(&slashes(home.join("code/late").to_str().unwrap())) && !now.contains(&slashes(locked.to_str().unwrap())), "{now:?}");
}

#[::std::prelude::v1::test]
fn every_worktree_is_listed_and_opens_on_a_real_core() {
    let Some((mut look, _)) = start() else { return };
    every_worktree(&mut look, &PathBuf::from(std::env::var_os("HOME").unwrap()), "");
}

#[::std::prelude::v1::test]
fn every_worktree_of_another_machine_is_listed_and_opens_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.via(), "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    every_worktree(&mut look, &PathBuf::from(std::env::var_os("HOME").unwrap()).join("box"), "box");
}
