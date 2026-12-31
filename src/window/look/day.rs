//! What a day with the window leaves in app.log: a few lines, and nothing a person typed, a program
//! printed or a server said. Every such text here has SECRET in it.
use super::*;
use super::readme::{tab, terminal};
use ::std::prelude::v1::test; // gpui has a `test` of its own

const NAME: &str = "window::look::day::a_day";
/// It fails a hundred times while it is made, and prints.
const FAILING: &str = r#"import { View, div } from "gpui-kit";
    export default class extends View {
        init(_, cx) {
            console.log("SECRET-printed");
            console.error("SECRET-reported");
            for (let i = 0; i < 100; i++) cx.spawn(async () => { throw new Error("SECRET-thrown"); });
        }
        render() { return div(); }
    }"#;

/// The day in a process of its own: its lines without time, level and process, after a look at each.
fn lines(level: &str) -> Vec<String> {
    let home = crate::test_tmp().join(format!("apollo-day-{level}-{}", std::process::id()));
    std::fs::create_dir_all(&home).unwrap();
    let out = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", NAME, "--nocapture", "--test-threads=1"])
        .env("APOLLO_APP_HOME", home.join("app")).env("HOME", &home).env("APOLLO_TEST_DAY", level).env("APOLLO_APP_LOG", if level == "debug" { level } else { "" })
        .output().unwrap();
    let said = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success() && said.contains("1 passed"), "{said}");
    let log = std::fs::read_to_string(home.join("app/app.log")).unwrap();
    std::fs::remove_dir_all(home).unwrap();
    assert!(!log.contains("SECRET"), "{log}");
    let form = regex::Regex::new(r"^\d{4}-\d\d-\d\dT\d\d:\d\d:\d\d\.\d{3}Z (?:error|info |debug) app\[\d+\]: ([^\x00-\x1f]+)$").unwrap();
    log.lines().map(|line| form.captures(line).unwrap_or_else(|| panic!("{line}"))[1].to_owned()).collect()
}

#[test]
fn a_day_is_a_few_lines_without_what_others_say() {
    let mut info = lines("info");
    info[1..4].sort(); // mods are loaded one after the other, in any order
    assert_eq!(info, [
        "connected to apollo-core 9.9.9",
        r#"mod "broken" could not be loaded: `apollo-app check` says why"#,
        r#"mod "failing" failed: console.error"#,
        r#"mod "failing" failed: unhandled rejection in gpui.spawn"#,
        "cannot start a terminal on this machine: core says spawn_failed",
        "cannot save the name of the agent in t1 (agent \"Fix login\", pane \"server\", space \"storefront\"): core says unavailable",
        r#"machine "devbox": connected"#,
        r#"machine "devbox": unreachable"#,
        r#"machine "devbox": connected"#,
        r#"machine.connect failed for machine "devbox": unreachable"#,
        "settings.json is wrong and does not count: settings.error says why",
        "settings.json counts again",
        "lost apollo-core, connecting again",
        "connected to apollo-core 9.9.9",
        "this apollo-core starts no agent again after it was restarted: it runs as administrator",
        r#"machine "devbox": unreachable"#,
    ]);
    let debug = lines("debug");
    assert!(debug.iter().any(|line| line.starts_with("space.new started t9")), "{debug:#?}");
    assert!(debug.iter().any(|line| line == r#"ended t1 (agent "Fix login", pane "server", space "storefront")"#), "{debug:#?}");
    assert!(debug.iter().any(|line| line.starts_with("cannot connect to apollo-core: ")), "{debug:#?}");
}

#[test]
fn the_level_changes_while_the_window_runs() {
    let lines: Vec<_> = lines("setting").into_iter().filter(|line| line.contains(" at ")).collect();
    assert_eq!(lines, ["an error at debug", "an info at debug", "a debug at debug", "an error at wrong", "an info at wrong", "a debug at wrong", "an error at error", "an error at info", "an info at info"]);
}

#[gpui::test]
fn a_day(cx: &mut gpui::TestAppContext) {
    if std::env::var_os("APOLLO_TEST_DAY").is_none() { return; }
    crate::logs::start();
    let home = mods::app_dir();
    // An apc that is there but doesn't work, and says why.
    std::fs::create_dir_all(home.join("bin")).unwrap();
    let apc = home.join("bin/apc");
    std::fs::write(&apc, "#!/bin/sh\necho SECRET-stderr >&2\nexit 1\n").unwrap();
    std::fs::set_permissions(&apc, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    crate::core_bin::use_core(apc);
    mods::write_workspace().unwrap();
    for (name, code) in [("failing", FAILING), ("broken", "SECRET-code(")] {
        std::fs::create_dir_all(home.join("mods").join(name)).unwrap();
        std::fs::write(home.join("mods").join(name).join("main.js"), code).unwrap();
    }
    std::fs::create_dir_all(home.join("layouts")).unwrap();
    std::fs::write(home.join("layouts/test.json"), json!({ "id": "test", "type": "row", "children": [{ "id": "main", "type": "block", "content": { "tab": "active" } }] }).to_string()).unwrap();
    cx.update(mods::init);
    let requests = mods::install_policy();
    mods::set_shared("layout".into(), json!("test"));
    mods::set_shared("frame.welcomed".into(), json!("test"));

    let labels = json!({ "apollo.name": "Fix login", "apollo.name-kind": "claude", "apollo.given-pane": "server", "apollo.given-space": "storefront" });
    let mut first = terminal("t1", "SECRET-title", "/srv/SECRET-folder", &["claude", "SECRET-prompt"], Some(("claude-code", "working")), labels);
    first["names"] = json!({ "agent": "SECRET-title", "short": "SECRET-title", "given": false, "tab": "SECRET-title", "workspace": "SECRET-folder", "folder": "SECRET-folder", "cwd": "/srv/SECRET-folder" });
    let world = Arc::new(Mutex::new(World {
        terminals: vec![first],
        screens: [("t1".to_owned(), "SECRET-output\r\n".to_owned())].into(),
        documents: [(String::new(), json!({ "SECRET-key": 1, "spaces": [{ "id": "w1", "name": "storefront", "folder": "/srv/SECRET-folder", "tabs": [tab("w1:t1", "", "row", &[("w1:p1", "t1", "")])] }] }))].into(),
        machines: json!({ "machines": [] }),
        ..Default::default()
    }));
    let connected = core(world.clone());
    let (view, cx) = cx.add_window_view(|window, cx| AppWindow::with_file_events(connected.clone(), requests, Some(crate::files::FileEvents::for_test(home.clone())), window, cx));
    // The core answers on a thread of its own, in real time.
    let wait = |cx: &mut gpui::VisualTestContext, what: &str, done: &dyn Fn(&AppWindow) -> bool| {
        let end = Instant::now() + Duration::from_secs(60);
        for round in 0.. {
            cx.executor().advance_clock(Duration::from_millis(500));
            cx.run_until_parked();
            if round >= 20 && view.update_in(cx, |this, _, _| done(this)) { return; }
            assert!(Instant::now() < end, "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    let logged = |cx: &mut gpui::VisualTestContext, text: &str, times: usize| {
        wait(cx, text, &|_| std::fs::read_to_string(home.join("app.log")).unwrap_or_default().matches(text).count() >= times);
    };
    let run = |cx: &mut gpui::VisualTestContext, name: &str, args: Value| {
        view.update_in(cx, |this, window, cx| this.run_as(name, args, false, window, cx));
    };
    wait(cx, "its terminal", &|this| this.terms.values().any(|t| t.address == "t1") && this.live.contains_key("t1"));

    // Mods that fail.
    for (name, line) in [("failing", "rejection in gpui.spawn"), ("broken", "could not be loaded")] {
        view.update_in(cx, |this, window, cx| this.open_overlay(name.into(), json!({ "mod": name, "kind": "popup", "at": { "x": 0, "y": 0 }, "width": 50, "height": 50 }), window, cx));
        logged(cx, line, 1);
        view.update_in(cx, |this, window, cx| this.close_overlay(name, window, cx));
    }

    // Typed and pasted into a program.
    cx.write_to_clipboard(ClipboardItem::new_string("SECRET-clipboard".into()));
    view.update_in(cx, |this, window, cx| {
        let term = this.terms.values().find(|t| t.address == "t1").unwrap();
        term.focus.focus(window, cx);
        term.view.update(cx, |view, cx| view.paste(cx));
    });
    cx.simulate_input("SECRET-typed");

    // A program that starts, one that doesn't, and a name that isn't saved.
    let program = json!({ "name": "SECRET-asked", "argv": ["claude", "SECRET-prompt"], "folder": "/srv/SECRET-folder" });
    run(cx, "space.new", program.clone());
    wait(cx, "the program", &|this| this.documents[""].shared.layout().pending.is_empty());
    let secret = |kind: &str| json!({ "message": "SECRET-token", "data": { "kind": kind, "hint": "SECRET-hint" } });
    world.lock().unwrap().refused.insert("terminal.run", secret("spawn_failed"));
    run(cx, "space.new", program);
    logged(cx, "cannot start a terminal", 1);
    world.lock().unwrap().refused.insert("doc.set", secret("unavailable"));
    run(cx, "agent.rename", json!({ "terminal": "t1", "name": "SECRET-name" }));
    logged(cx, "cannot save the name", 1);
    world.lock().unwrap().refused.clear();

    // A machine that comes, goes and comes back.
    for state in ["connected", "connecting", "unreachable", "connecting", "unreachable", "connected"] {
        let listing = json!({ "machines": [{ "id": "c1", "name": "devbox", "target": "sam@SECRET-host", "state": state, "why": "SECRET-ssh", "since_ms": 1 }] });
        view.update_in(cx, |this, window, cx| { this.documents_updated(Some(listing), Vec::new(), window, cx); });
    }

    // One that ssh can't reach when it is asked for.
    let gone = json!({ "name": "devbox", "state": "unreachable", "why": "SECRET-ssh: Permission denied" });
    world.lock().unwrap().machines = json!({ "machines": [gone] });
    run(cx, "machine.connect", json!({ "machine": "devbox" }));
    logged(cx, "machine.connect failed", 1);

    // Settings with a mistake, and without.
    let good = std::fs::read_to_string(settings::path()).unwrap();
    for text in [r#"{ "zoom": "SECRET-setting" }"#, r#"{ "log": "SECRET-level" }"#, &good] {
        std::fs::write(settings::path(), text).unwrap();
        view.update_in(cx, |this, window, cx| { this.watched.settings = None; this.reload_config(window, cx); });
    }

    // The level counts at once, and stays when the next one is wrong.
    if std::env::var("APOLLO_TEST_DAY").as_deref() == Ok("setting") {
        for (text, what) in [(r#"{ "log": "debug" }"#, "debug"), (r#"{ "log": "loud" }"#, "wrong"), (r#"{ "log": "error" }"#, "error"), ("{}", "info")] {
            std::fs::write(settings::path(), text).unwrap();
            view.update_in(cx, |this, window, cx| { this.watched.settings = None; this.reload_config(window, cx); });
            logs::error!("an error at {what}");
            logs::info!("an info at {what}");
            logs::debug!("a debug at {what}");
        }
    }

    // A program that is ended, and a core that goes and is there again.
    run(cx, "tab.close", json!({ "id": "w1:t1", "confirmed": true }));
    wait(cx, "the end of t1", &|this| this.model.pane_of("t1").is_none() && this.documents[""].shared.layout().closing.is_empty() && this.documents[""].shared.is_saved());
    connected.lose();
    logged(cx, "lost apollo-core", 1);
    let mut again = core(world.clone());
    Arc::get_mut(&mut again).unwrap().hello["resume_commands"] = false.into();
    view.update_in(cx, |this, _, cx| this.reconnected(again, cx));
    logged(cx, r#""devbox": unreachable"#, 3);
}

