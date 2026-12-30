//! The screens, for both versions: `scripts/look` puts this file into v0.2.5 too, so that nothing but
//! the programs can make a difference.
use super::*;

/// Every picture of one run.
pub(super) fn draw(look: &mut Look, news: bool) {
    look.wait();
    if news { return new_things(look); }
    look.take("everyday");
    if ["small", "big"].contains(&look.kind.as_str()) {
        look.opens("palette", "app.palette", json!({}));
        look.opens("settings", "app.settings", json!({}));
        look.run("layout.toggle", json!({ "id": "sidebar" }));
        look.take("no-sidebar");
        return;
    }
    windows(look);
    menus(look);
    panels(look);
    machines(look);
    look.run("layout.switch", json!({ "name": "terminals" }));
    look.take("terminals-layout");
}

/// Few, for a person to look at: these differ from v0.2.5 on purpose.
fn new_things(look: &mut Look) {
    // It opens where v0.2.5 opened one, but there it was no agent to go to.
    let show = if LABELS == "apollo" { "agent.focus" } else { "terminal.peek" };
    look.take("new-default-names");
    look.click(247., 21., 1);
    look.point(700., 500.);
    look.take("new-sidebar-folded");
    unfold_sidebar(look);
    look.point(700., 500.);
    look.settle();
    for (name, x) in [("agent", 330.), ("plain", 780.)] {
        look.click(x, 52., 1);
        look.click(x, 52., 2);
        look.point(700., 500.);
        look.take(&format!("new-field-{name}"));
        look.close();
        look.keys("escape");
    }
    look.run("pane.focus", json!({ "pane": "w1:p1" }));
    menu(look, "new-menu-child", "helper", json!({ "terminal": "t5" }));
    look.run(show, json!({ "terminal": "t5" }));
    look.take("new-child-shown");
    if LABELS == "apollo" { peek_field(look); }
    look.close();
    // Names a person gave: one agent has it in place of its own, and so has the one it started.
    name(look, "t1", "Cart fix");
    name(look, "t5", "Check the totals");
    look.take("new-names-given");
    look.run(show, json!({ "terminal": "t5" }));
    look.take("new-named-child-shown");
    look.close();
    // Two of one name: the picker lists both, with their addresses.
    name(look, "t5", "Cart fix");
    look.run("mod.open", json!({ "name": "picker" }));
    look.keys("c a r t");
    look.take("new-picker-same-name");
    look.close();
}

/// The field of the peek: with a text of three lines, while its agent asks something, and with the keys in the program.
fn peek_field(look: &mut Look) {
    look.keys("c h e c k space i t shift-enter a n d space t e l l space m e shift-enter w h a t space y o u space f i n d");
    look.take("new-peek-text");
    let status = |look: &mut Look, state: &str| {
        look.world.lock().unwrap().terminals.iter_mut().find(|t| t["address"] == "t5").unwrap()["status"]["state"] = json!(state);
        look.edit(|this, _, _| this.core_generation += 1);
        look.wait();
    };
    // As core lists it: the process in front, which the message is for.
    look.edit(|this, _, _| this.live.get_mut("t5").unwrap()["foreground"]["pid"] = json!(5));
    look.keys("enter");
    status(look, "blocked");
    look.take("new-peek-asks");
    look.keys("tab");
    look.take("new-peek-keys");
    look.keys("tab");
    status(look, "idle");
}

/// By the button in its strip, which is beside the window's own buttons on a Mac.
fn unfold_sidebar(look: &mut Look) {
    look.click(if cfg!(target_os = "macos") { 91. } else { 31. }, 24., 1);
}

fn name(look: &mut Look, terminal: &str, name: &str) {
    {
        let mut world = look.world.lock().unwrap();
        let labels = &mut world.terminals.iter_mut().find(|t| t["address"] == terminal).unwrap()["labels"];
        labels[format!("{LABELS}.name")] = json!(name);
        labels[format!("{LABELS}.name-kind")] = json!("claude");
    }
    look.edit(|this, _, _| this.core_generation += 1);
    look.wait();
}

fn menu(look: &mut Look, picture: &str, tab: &str, target: Value) {
    look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "menu", "kind": "popup", "at": { "x": 300, "y": 200 }, "width": 216, "height": 320, "props": { "tab": tab, "target": target } }), window, cx));
    look.wait();
    look.take(picture);
    look.close();
}

pub(super) fn terminal(address: &str, title: &str, cwd: &str, argv: &[&str], status: Option<(&str, &str)>, labels: Value) -> Value {
    json!({
        "address": address, "state": "live", "argv": ["/bin/zsh", "-l"], "cwd": cwd, "title": title,
        "foreground": { "argv": argv, "cwd": cwd, "name": argv[0] },
        "status": status.map(|(app, state)| json!({ "app": app, "state": state })),
        // Long ago: the words for it stay the same however long a run takes.
        "status_ms": status.map(|_| 1_700_000_000_000u64), "created_ms": 1_700_000_000_000u64,
        "turn": 1, "labels": labels, "parent": null, "keep": true, "cols": 100, "rows": 30,
    })
}

/// Panes are (id, terminal, the name a person gave it).
pub(super) fn tab(id: &str, name: &str, kind: &str, panes: &[(&str, &str, &str)]) -> Value {
    let pane = |(id, terminal, name): &(&str, &str, &str)| {
        let mut pane = json!({ "id": id, "type": "block", "content": { "terminal": terminal } });
        if !name.is_empty() { pane["title"] = json!(name); }
        pane
    };
    json!({ "id": id, "name": name, "root": { "id": id, "type": kind, "children": panes.iter().map(pane).collect::<Vec<_>>() } })
}

/// `news`: what only v1.0.0 has shows, default names and an agent that another one started. Without it
/// every pane has a name a person gave it, and both versions must draw the same.
pub(super) fn world(code: &str, news: bool) -> World {
    let named = |name: &'static str| if news { "" } else { name };
    let at = |folder: &str| format!("{code}/{folder}");
    let label = |space: &str, tab: &str| json!({ (format!("{LABELS}.space")): space, (format!("{LABELS}.tab")): tab });
    // Idle: a working one's sign turns for ever where its header is shown.
    let mut helper = terminal("t5", "Check the totals", &at("storefront"), &["claude"], Some(("claude-code", "idle")), json!({}));
    helper["parent"] = "t1".into();
    let mut terminals = vec![
        terminal("t1", "✳ Fix the cart total", &at("storefront"), &["claude"], Some(("claude-code", "working")), label("w1", "w1:t1")),
        terminal("t2", "zsh", &at("storefront"), &["zsh"], None, label("w1", "w1:t1")),
        terminal("t3", "Write the release notes", &at("storefront"), &["codex"], Some(("codex", "blocked")), label("w1", "w1:t2")),
        terminal("t7", "bun dev", &at("storefront"), &["bun", "dev"], None, label("w1", "w1:t3")),
        terminal("t8", "zsh", &at("storefront"), &["zsh"], None, label("w1", "w1:t3")),
        terminal("t4", "nvim", &at("api"), &["nvim", "main.rs"], None, label("w2", "w2:t1")),
        terminal("t6", "Rename the endpoint", &at("api"), &["claude"], Some(("claude-code", "idle")), label("w2", "w2:t2")),
    ];
    if news { terminals.push(helper); }
    World {
        terminals,
        screens: [
            ("t1", "\x1b[1m Fix the cart total\x1b[0m\r\n\r\n\x1b[38;5;174m●\x1b[0m I'll look at how the total is added up.\r\n\r\n\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(src/cart.rs)\r\n  ⎿  Read 84 lines\r\n\r\n│ the discount is taken off twice │\r\n"),
            ("t2", "\x1b[32m~/code/storefront\x1b[0m \x1b[34mmain\x1b[0m\r\n$ cargo test\r\n   Compiling storefront v0.1.0\r\n\x1b[32mtest result: ok\x1b[0m. 12 passed; 0 failed\r\n\x1b[32m~/code/storefront\x1b[0m \x1b[34mmain\x1b[0m\r\n$ "),
            ("t3", "\x1b[33m?\x1b[0m Allow \x1b[1mgit push\x1b[0m\r\n  1. Yes\r\n  2. No\r\n"),
            ("t7", "\x1b[36m$ bun dev\x1b[0m\r\nlistening on http://localhost:3000\r\n\x1b[2mGET /cart 200\x1b[0m\r\n\x1b[41;97m ERROR \x1b[0m GET /total 500\r\n\x1b[7mreversed\x1b[0m \x1b[3mitalic\x1b[0m \x1b[9mgone\x1b[0m \x1b[4:3mwavy\x1b[0m\r\n"),
            ("t8", "┌──────┬─────┐\r\n│ name │ sum │\r\n├──────┼─────┤\r\n│ 日本  │  12 │\r\n└──────┴─────┘\r\n$ "),
            ("t4", "fn main() {\r\n    println!(\"hello\");\r\n}\r\n"),
            ("t5", "\x1b[32m●\x1b[0m The totals add up now.\r\n"),
            ("t6", "Done. The endpoint is \x1b[4m/orders\x1b[0m now.\r\n"),
        ].map(|(t, s)| (t.to_owned(), s.to_owned())).into(),
        documents: [(String::new(), json!({ "spaces": [
            { "id": "w1", "name": "storefront", "folder": at("storefront"), "tabs": [tab("w1:t1", "", "row", &[("w1:p1", "t1", named("Fix the cart total")), ("w1:p2", "t2", named("tests"))]), tab("w1:t2", "notes", "row", &[("w1:p3", "t3", named("notes"))]), tab("w1:t3", "logs", "column", &[("w1:p7", "t7", named("server")), ("w1:p8", "t8", named("table"))])] },
            { "id": "w2", "name": "", "folder": at("api"), "tabs": [tab("w2:t1", "", "row", &[("w2:p4", "t4", named("editor"))]), tab("w2:t2", "", "row", &[("w2:p6", "t6", named("Rename the endpoint"))])] },
        ] }))].into(),
        machines: json!({ "machines": [] }),
        ..Default::default()
    }
}

/// What the other machine has: a space with an agent.
fn devbox(world: &mut World, state: &str) {
    let on = |id: &str| format!("devbox/{id}");
    let labels = json!({ (format!("{LABELS}.space")): "w1", (format!("{LABELS}.tab")): "w1:t1" });
    if world.terminals.iter().all(|t| t["address"] != on("t1")) {
        world.terminals.push(terminal(&on("t1"), "Move the database", "/srv/infra", &["claude"], Some(("claude-code", "working")), labels));
        world.screens.insert(on("t1"), "\x1b[32m●\x1b[0m Copying the tables.\r\n".into());
        world.documents.insert("devbox".into(), json!({ "spaces": [{ "id": "w1", "name": "infra", "folder": "/srv/infra", "tabs": [tab("w1:t1", "", "row", &[("w1:p1", "t1", "Move the database")])] }] }));
    }
    let why = match state {
        "unreachable" => json!("connect to devbox: timed out"),
        "needs_login" => json!("devbox needs login"),
        _ => Value::Null,
    };
    world.machines = json!({ "machines": [{ "id": "c1", "name": "devbox", "target": "sam@devbox", "state": state, "why": why, "version": "9.9.9",
        "since_ms": model::now_ms() - AGE }] });
    // The command the mods ask answers the same.
    std::fs::write(mods::home().parent().unwrap().join("bin/machines.json"), world.machines.to_string()).unwrap();
}

/// The tabs, and what opens over them.
fn windows(look: &mut Look) {
    for (name, x, y) in [
        ("tab", 540., 21.), ("tab-close", 464., 21.), ("tab-new", 716., 21.), ("files", 1064., 21.), ("header-agent", 400., 52.), ("header-plain", 900., 52.),
        ("search", 120., 49.), ("space", 120., 200.), ("space-new", 235., 117.), ("agent", 120., 278.), ("machine", 120., 89.), ("divider", 729., 400.),
    ] {
        look.hover(&format!("hover-{name}"), x, y);
    }
    // The keyboard in the sidebar, and in the pane without an agent.
    look.run("pane.focus", json!({ "pane": "w1:p2" }));
    look.take("focus-plain-pane");
    look.run("pane.focus", json!({ "pane": "w1:p1" }));
    look.run("tab.select", json!({ "index": 2 }));
    look.take("tab-needs-you");
    look.run("tab.select", json!({ "index": 3 }));
    look.take("split-down");
    look.run("pane.zoom", json!({ "pane": "w1:p8" }));
    look.take("zoomed");
    look.run("pane.zoom", json!({ "pane": "w1:p8" }));
    look.run("tab.select", json!({ "index": 1 }));
    look.run("terminal.search", json!({}));
    look.keys("c a r t");
    look.take("search");
    look.keys("escape");
    look.run("pane.focus", json!({ "pane": "w1:p2" }));
    look.run("terminal.select", json!({ "at": { "row": 1, "col": 2 }, "mode": "word" }));
    look.take("selection");
    look.run("terminal.clear_selection", json!({}));
    look.run("pane.focus", json!({ "pane": "w1:p1" }));
    look.run("space.select", json!({ "index": 2 }));
    look.take("other-space");
    look.run("space.select", json!({ "index": 1 }));
    look.run("layout.toggle", json!({ "id": "sidebar" }));
    look.take("sidebar-away");
    look.run("layout.toggle", json!({ "id": "sidebar" }));
    // The button in its corner folds the sidebar to a strip, and brings it back.
    look.settle();
    look.click(247., 21., 1);
    look.point(700., 500.);
    look.take("sidebar-folded");
    unfold_sidebar(look);
    look.point(700., 500.);
    look.take("sidebar-back");
    // Two clicks on a name: the field to change it.
    for (name, x, y) in [("header", 330., 52.), ("tab", 360., 21.)] {
        look.click(x, y, 1);
        look.click(x, y, 2);
        look.point(700., 500.);
        look.take(&format!("double-click-{name}"));
        look.close();
        look.keys("escape");
    }

    look.run("app.palette", json!({}));
    look.take("palette");
    look.keys("r e n a m e");
    look.take("palette-rename");
    look.close();
    look.run("mod.open", json!({ "name": "picker" }));
    look.take("picker");
    look.keys("c a r t");
    look.take("picker-typed");
    look.close();
    // An idle one: a working one's sign turns by a timer of its own.
    look.opens("peek", "terminal.peek", json!({ "terminal": "t6" }));
    look.opens("help", "app.help", json!({}));
    for section in ["look", "machines", "agents", "alerts", "updates", "keyboard"] {
        // Only a Mac has that page.
        if section == "keyboard" && !cfg!(target_os = "macos") { continue; }
        look.run("app.settings", json!({ "section": section }));
        look.wait();
        let name = format!("settings-{section}");
        look.take(&name);
        look.scroll(&name, point(px(700.), px(420.)));
        look.close();
    }
    look.opens("welcome", "app.welcome", json!({}));
    for (what, id) in [("pane", "w1:p1"), ("tab", "w1:t1"), ("space", "w1")] {
        let key = if what == "pane" { "pane" } else { "id" };
        // No name: the person is asked.
        look.edit(|this, window, cx| this.run(&format!("{what}.rename"), json!({ key: id }), window, cx));
        look.take(&format!("rename-{what}"));
        look.close();
    }
    look.edit(|this, window, cx| this.run("agent.rename", json!({ "terminal": "t1" }), window, cx));
    look.take("rename-agent");
    look.close();
    look.edit(|this, window, cx| this.run("space.close", json!({ "id": "w1" }), window, cx));
    look.take("confirm");
    look.close();
    for level in ["info", "success", "warning", "error"] {
        look.overlay(&format!("toast-{level}"), json!({ "kind": "toast", "notification": { "title": "Build finished", "body": "storefront took 12 seconds", "level": level } }));
    }
    for action in ["new", "open"] {
        look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "worktree", "kind": "dialog", "width": 560, "height": 480, "props": { "space": "w1", "action": action } }), window, cx));
        look.wait();
        look.take(&format!("worktree-{action}"));
        look.close();
    }
}

fn menus(look: &mut Look) {
    for (tab, target) in [
        ("pane", json!({ "pane": "w1:p1", "terminal": "t1" })),
        ("tab", json!({ "id": "w1:t1", "space": "w1" })),
        ("space", json!({ "id": "w1" })),
        ("agent", json!({ "terminal": "t1" })),
        ("global", json!({})),
    ] {
        menu(look, &format!("menu-{tab}"), tab, target);
    }
    look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "new-menu", "kind": "popup", "at": { "x": 600, "y": 40 }, "width": 250, "height": 512 }), window, cx));
    look.wait();
    look.take("menu-new");
    look.close();
    look.overlay("menu-sort", json!({ "mod": "agents", "kind": "popup", "at": { "x": 200, "y": 260 }, "width": 200, "height": 140, "props": { "sortMenu": true } }));
    look.overlay("menu-machines", json!({ "mod": "sheet-side", "kind": "popup", "at": { "x": 20, "y": 400 }, "width": 220, "height": 320, "props": { "menu": "machines" } }));
}

/// Files beside the terminals, and the Changes page in their place.
fn panels(look: &mut Look) {
    look.run("layout.show", json!({ "id": "panel" }));
    look.wait();
    look.take("files");
    look.run("layout.hide", json!({ "id": "panel" }));
    look.run("layout.select", json!({ "stack": "center", "child": "changes" }));
    look.wait();
    look.take("changes");
    look.run("layout.select", json!({ "stack": "center", "child": "main" }));
}

fn machines(look: &mut Look) {
    for state in ["connected", "unreachable", "needs_login"] {
        devbox(&mut look.world.lock().unwrap(), state);
        // What the event stream would say.
        look.edit(|this, _, _| this.core_generation += 1);
        look.wait();
        look.take(&format!("machine-{state}"));
        if state == "needs_login" { continue; }
        look.run("space.select", json!({ "id": "devbox/w1" }));
        look.take(&format!("machine-{state}-shown"));
        look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "menu", "kind": "popup", "at": { "x": 100, "y": 300 }, "width": 216, "height": 320, "props": { "tab": "machine", "target": { "machine": "devbox" } } }), window, cx));
        look.take(&format!("menu-machine-{state}"));
        look.close();
        look.run("space.select", json!({ "id": "w1" }));
    }
    look.run("app.settings", json!({ "section": "machines" }));
    look.wait();
    look.take("settings-machines-devbox");
    look.close();
    look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "machine-add", "kind": "dialog", "width": 620, "modal": true, "props": { "tab": "ssh" } }), window, cx));
    look.wait();
    look.take("machine-add");
    look.close();
}
