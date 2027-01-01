//! Changes and Files are about the current agent's work: agents side by side in one tab, each in a
//! repository of its own, though their terminals began in the same folder.
use super::*;
use super::on_core::start;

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
