//! Pictures of the window as a person sees it: the real window and the shipped mods, drawn by the
//! real renderer into an image, on a stand-in core. Nothing opens on a screen.
//!
//! `scripts/look` runs it for two versions and compares what they draw.
#[cfg(unix)]
mod day;
mod on_core;

use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext};
use std::sync::Mutex;

#[cfg(unix)]
mod machines;

/// Where a stand-in's terminals, layouts and machines are. The pictures change it as they go.
#[derive(Default)]
struct World {
    terminals: Vec<Value>,
    screens: HashMap<String, String>,
    documents: HashMap<String, Value>,
    machines: Value,
    /// A change the event stream has to tell.
    seq: u64,
    events: Option<u32>,
    /// Calls that fail, and with what.
    refused: HashMap<&'static str, Value>,
}

/// How long everything lasts already: "3d", for the next half day.
const AGE: u64 = 7 * 12 * 3_600_000;

fn core(world: Arc<Mutex<World>>) -> Arc<Core> {
    let hello = json!({
        "version": "9.9.9", "generation": 1, "core": { "id": "here", "name": "here" },
        "features": ["size_control", "automatic_input"], "methods": crate::apc::USES,
    });
    let mut channel = 0;
    crate::apc::stand_in(hello, move |method, params, stream| {
        let mut w = world.lock().unwrap();
        let on = params["on"].as_str().unwrap_or_default().to_owned();
        if let Some(error) = w.refused.get(method) { return Err(error.clone()); }
        Ok(match method {
            "events.subscribe" => {
                channel += 1;
                w.events = Some(channel);
                json!({ "channel": channel, "seq": w.seq, "terminals": w.terminals, "machines": w.machines["machines"] })
            }
            "machine.list" => w.machines.clone(),
            "machine.connect" => w.machines["machines"][0].clone(),
            "doc.get" => json!({ "version": 1, "value": w.documents.get(&on).cloned().unwrap_or(Value::Null) }),
            "doc.set" => {
                w.documents.insert(on, params["value"].clone());
                json!({ "version": 1 })
            }
            "terminal.attach" => {
                channel += 1;
                let address = params["terminal"].as_str().unwrap();
                let Some(terminal) = w.terminals.iter().find(|t| t["address"] == address).cloned() else {
                    return Err(json!({ "message": "no such terminal", "data": { "kind": "not_found" } }));
                };
                stream(channel, w.screens.get(address).cloned().unwrap_or_default().into_bytes());
                json!({ "channel": channel, "size_control": false, "automatic_input": true, "terminal": terminal })
            }
            "terminal.run" => {
                let mut started = terminal("t9", "", "/", &["claude"], None, params["labels"].clone());
                started["argv"] = params["argv"].clone();
                w.terminals.push(started.clone());
                started
            }
            "terminal.get" => w.terminals.iter().find(|t| t["address"] == params["terminal"]).cloned().unwrap_or(Value::Null),
            "server.status" => json!({ "version": "9.9.9", "installed_by": null }),
            _ => json!({}),
        })
    })
}

fn terminal(address: &str, title: &str, cwd: &str, argv: &[&str], status: Option<(&str, &str)>, labels: Value) -> Value {
    json!({
        "address": address, "state": "live", "argv": ["/bin/zsh", "-l"], "cwd": cwd, "title": title,
        "foreground": { "argv": argv, "cwd": cwd, "name": argv[0] },
        "status": status.map(|(app, state)| json!({ "app": app, "state": state })),
        // Long ago: the words for it stay the same however long a run takes.
        "status_ms": status.map(|_| 1_700_000_000_000u64), "created_ms": 1_700_000_000_000u64,
        "turn": 1, "labels": labels, "parent": null, "keep": true, "cols": 100, "rows": 30,
    })
}

fn tab(id: &str, name: &str, kind: &str, panes: &[(&str, &str)]) -> Value {
    json!({ "id": id, "name": name, "root": { "id": id, "type": kind,
        "children": panes.iter().map(|(id, terminal)| json!({ "id": id, "type": "block", "content": { "terminal": terminal } })).collect::<Vec<_>>() } })
}

/// The real fonts. macOS makes its platform on the main thread only, and a test has another.
fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    return Arc::new(gpui_apple::AppleTextSystem::new());
    #[cfg(not(target_os = "macos"))]
    gpui_platform::current_platform(true).text_system()
}

struct Look { cx: HeadlessAppContext, window: AnyWindowHandle, view: Entity<AppWindow>, world: Arc<Mutex<World>>, out: PathBuf, kind: String }

impl Look {
    /// Lets everything that waits run: the window's timers on a clock of their own, and the programs
    /// and files of mods, which take real time.
    fn settle(&mut self) {
        let (mut last, mut same) = (Vec::new(), 0);
        for _ in 0..400 {
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(100));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(10));
            let now = self.image().into_raw();
            same = if now == last { same + 1 } else { 0 };
            last = now;
            if same >= 25 { return; }
        }
        for i in 0..4 {
            self.image().save(self.out.join(format!("restless-{i}.png"))).unwrap();
            self.cx.advance_clock(Duration::from_millis(300));
            self.cx.run_until_parked();
        }
        panic!("the window never comes to rest: see restless-*.png");
    }

    fn image(&mut self) -> image::RgbaImage {
        self.cx.update_window(self.window, |_, window, cx| {
            window.draw(cx).clear(cx);
            window.render_to_image().unwrap()
        }).unwrap()
    }

    fn take(&mut self, name: &str) {
        self.settle();
        let path = self.out.join(format!("{name}-{}.png", self.kind));
        self.image().save(&path).unwrap();
        println!("{}", path.display());
    }

    /// For what a program of a mod finds out, such as git: that takes real time.
    fn wait(&mut self) {
        for _ in 0..150 {
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(100));
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    fn edit<R>(&mut self, change: impl FnOnce(&mut AppWindow, &mut Window, &mut Context<AppWindow>) -> R) -> R {
        let view = self.view.clone();
        self.cx.update_window(self.window, |_, window, cx| view.update(cx, |this, cx| change(this, window, cx))).unwrap()
    }

    /// Shows an overlay as a mod opens it, takes it, and closes it.
    fn overlay(&mut self, name: &str, spec: Value) {
        self.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), spec, window, cx));
        self.take(name);
        self.close();
    }

    /// A command that opens something, taken and closed.
    fn opens(&mut self, name: &str, command: &str, args: Value) {
        self.run(command, args);
        self.take(name);
        self.close();
    }

    fn close(&mut self) {
        self.edit(|this, window, cx| {
            for id in this.overlays.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { this.close_overlay(&id, window, cx); }
        });
        self.settle();
    }

    /// The pointer rests there.
    fn hover(&mut self, name: &str, x: f32, y: f32) {
        self.point(x, y);
        // A tooltip comes after a while.
        self.wait();
        self.take(name);
        self.point(700., 500.);
    }

    fn point(&mut self, x: f32, y: f32) {
        self.cx.update_window(self.window, |_, window, cx| window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent {
            position: point(px(x), px(y)), pressed_button: None, modifiers: Default::default(),
        }), cx)).unwrap();
        self.cx.run_until_parked();
    }

    fn click(&mut self, x: f32, y: f32, count: usize) {
        self.point(x, y);
        let (button, position) = (gpui::MouseButton::Left, point(px(x), px(y)));
        self.cx.update_window(self.window, |_, window, cx| {
            window.dispatch_event(gpui::PlatformInput::MouseDown(gpui::MouseDownEvent { button, position, click_count: count, ..Default::default() }), cx);
            window.dispatch_event(gpui::PlatformInput::MouseUp(gpui::MouseUpEvent { button, position, click_count: count, ..Default::default() }), cx);
        }).unwrap();
        self.cx.run_until_parked();
    }

    fn keys(&mut self, text: &'static str) {
        for key in text.split(' ') {
            let key = gpui::Keystroke::parse(key).unwrap();
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
            self.cx.run_until_parked();
        }
    }

    /// The rest of a page that scrolls, one picture per screenful.
    fn scroll(&mut self, name: &str, at: Point<Pixels>) {
        for page in 2..9 {
            let before = self.image().into_raw();
            self.cx.update_window(self.window, |_, window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: at, pressed_button: None, modifiers: Default::default() }), cx);
                window.dispatch_event(gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                    position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(-300.))), ..Default::default()
                }), cx);
            }).unwrap();
            // The scrollbar goes away again after a while, by a clock that is not ours.
            std::thread::sleep(Duration::from_millis(1500));
            self.settle();
            if self.image().into_raw() == before { return; }
            self.take(&format!("{name}-{page}"));
        }
    }

    fn run(&mut self, name: &str, args: Value) {
        let view = self.view.clone();
        let reply = self.cx.update_window(self.window, |_, window, cx| view.update(cx, |this, cx| this.run_as(name, args, false, window, cx))).unwrap();
        assert!(reply.get("error").is_none(), "{name}: {reply}");
    }
}

fn world(code: &str) -> World {
    let at = |folder: &str| format!("{code}/{folder}");
    let label = |space: &str, tab: &str| json!({ "apollo.space": space, "apollo.tab": tab });
    let mut helper = terminal("t5", "Check the totals", &at("storefront"), &["claude"], Some(("claude-code", "working")), json!({}));
    helper["parent"] = "t1".into();
    World {
        terminals: vec![
            terminal("t1", "✳ Fix the cart total", &at("storefront"), &["claude"], Some(("claude-code", "working")), label("shop", "work")),
            terminal("t2", "zsh", &at("storefront"), &["zsh"], None, label("shop", "work")),
            terminal("t3", "Write the release notes", &at("storefront"), &["codex"], Some(("codex", "blocked")), label("shop", "notes")),
            terminal("t7", "bun dev", &at("storefront"), &["bun", "dev"], None, label("shop", "logs")),
            terminal("t8", "zsh", &at("storefront"), &["zsh"], None, label("shop", "logs")),
            terminal("t4", "nvim", &at("api"), &["nvim", "main.rs"], None, label("api", "edit")),
            helper,
            terminal("t6", "Rename the endpoint", &at("api"), &["claude"], Some(("claude-code", "idle")), label("api", "agent")),
        ],
        screens: [
            ("t1", "\x1b[1m Fix the cart total\x1b[0m\r\n\r\n\x1b[38;5;174m●\x1b[0m I'll look at how the total is added up.\r\n\r\n\x1b[32m●\x1b[0m \x1b[1mRead\x1b[0m(src/cart.rs)\r\n  ⎿  Read 84 lines\r\n\r\n│ the discount is taken off twice │\r\n"),
            ("t2", "\x1b[32m~/code/storefront\x1b[0m \x1b[34mmain\x1b[0m\r\n$ cargo test\r\n   Compiling storefront v0.1.0\r\n\x1b[32mtest result: ok\x1b[0m. 12 passed; 0 failed\r\n\x1b[32m~/code/storefront\x1b[0m \x1b[34mmain\x1b[0m\r\n$ "),
            ("t3", "\x1b[33m?\x1b[0m Allow \x1b[1mgit push\x1b[0m\r\n  1. Yes\r\n  2. No\r\n"),
            ("t7", "\x1b[36m$ bun dev\x1b[0m\r\nlistening on http://localhost:3000\r\n\x1b[2mGET /cart 200\x1b[0m\r\n\x1b[41;97m ERROR \x1b[0m GET /total 500\r\n\x1b[7mreversed\x1b[0m \x1b[3mitalic\x1b[0m \x1b[9mgone\x1b[0m \x1b[4:3mwavy\x1b[0m\r\n"),
            ("t8", "┌──────┬─────┐\r\n│ name │ sum │\r\n├──────┼─────┤\r\n│ 日本  │  12 │\r\n└──────┴─────┘\r\n$ "),
            ("t4", "fn main() {\r\n    println!(\"hello\");\r\n}\r\n"),
            ("t6", "Done. The endpoint is \x1b[4m/orders\x1b[0m now.\r\n"),
        ].map(|(t, s)| (t.to_owned(), s.to_owned())).into(),
        documents: [(String::new(), json!({ "spaces": [
            { "id": "shop", "name": "storefront", "folder": at("storefront"), "tabs": [tab("work", "", "row", &[("p1", "t1"), ("p2", "t2")]), tab("notes", "notes", "row", &[("p3", "t3")]), tab("logs", "logs", "column", &[("p7", "t7"), ("p8", "t8")])] },
            { "id": "api", "name": "", "folder": at("api"), "tabs": [tab("edit", "", "row", &[("p4", "t4")]), tab("agent", "", "row", &[("p6", "t6")])] },
        ] }))].into(),
        machines: json!({ "machines": [] }),
        ..Default::default()
    }
}

/// What the other machine has: a space with an agent.
fn devbox(world: &mut World, state: &str) {
    let on = |id: &str| format!("devbox/{id}");
    let labels = json!({ "apollo.space": "infra", "apollo.tab": "deploy" });
    if world.terminals.iter().all(|t| t["address"] != on("t1")) {
        world.terminals.push(terminal(&on("t1"), "Move the database", "/srv/infra", &["claude"], Some(("claude-code", "working")), labels));
        world.screens.insert(on("t1"), "\x1b[32m●\x1b[0m Copying the tables.\r\n".into());
        world.documents.insert("devbox".into(), json!({ "spaces": [{ "id": "infra", "name": "infra", "folder": "/srv/infra", "tabs": [tab("deploy", "", "row", &[("p1", "t1")])] }] }));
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

/// Does nothing without `APOLLO_LOOK`, the folder the pictures go to; `scripts/look` sets it, with a
/// home, a PATH and a clock of its own. One look per process: mods, settings and fonts are process-wide.
#[::std::prelude::v1::test] // gpui has a `test` of its own
fn pictures() {
    let Some(out) = std::env::var_os("APOLLO_LOOK").map(PathBuf::from) else { return };
    let kind = std::env::var("APOLLO_LOOK_KIND").unwrap();
    let code = mods::home().join("code");
    mods::write_workspace().unwrap();
    let mut person = json!({ "appearance": if kind == "light" { "light" } else { "dark" } });
    if kind == "big" {
        for size in ["ui_text_small", "ui_text_normal", "ui_text_big"] { person[size] = json!(1.3); }
        person["font_size"] = json!(18);
    }
    std::fs::write(settings::path(), person.to_string()).unwrap();
    // The sidebar remembers since when an agent does what it does.
    let store = mods::app_dir().join("data/sheet-side/store-lists.json");
    std::fs::create_dir_all(store.parent().unwrap()).unwrap();
    // t5 an hour longer than the one that started it: of two that work, the later one is first.
    let since: serde_json::Map<_, _> = [("t1", "working", 0), ("t5", "working", 3_600_000), ("t3", "blocked", 0), ("t6", "idle", 0), ("devbox/t1", "working", 0)].into_iter()
        .map(|(agent, status, longer)| (agent.to_owned(), json!({ "status": status, "at": model::now_ms() - AGE - longer }))).collect();
    std::fs::write(store, json!({ "agents.changed": Value::Object(since).to_string() }).to_string()).unwrap();
    let world = Arc::new(Mutex::new(world(code.to_str().unwrap())));
    let mut look = open(&kind, out, world, |world| core(world.clone()));
    look.wait();
    look.take("everyday");
    if ["small", "big"].contains(&kind.as_str()) {
        look.opens("palette", "app.palette", json!({}));
        look.opens("settings", "app.settings", json!({}));
        look.run("layout.toggle", json!({ "id": "sidebar" }));
        look.take("no-sidebar");
        return;
    }
    windows(&mut look);
    menus(&mut look);
    panels(&mut look);
    machines(&mut look);
    look.run("layout.switch", json!({ "name": "terminals" }));
    look.take("terminals-layout");
}

/// The window with the shipped mods in the home that is set, on the core `connect` gives.
fn open(kind: &str, out: PathBuf, world: Arc<Mutex<World>>, connect: impl FnOnce(&Arc<Mutex<World>>) -> Arc<Core>) -> Look {
    let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(apollo_shell::AppAssets::new(mods::app_dir())), gpui_platform::current_headless_renderer);
    cx.allow_parking();
    let requests = cx.update(|cx| {
        cx.set_reduce_motion(true);
        let fonts = settings::BUNDLED_FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect();
        cx.text_system().add_fonts(fonts).unwrap();
        settings::note_fonts(cx.text_system().all_font_names());
        mods::init(cx);
        mods::install_policy()
    });
    if ["dark", "light"].contains(&kind) { setup(&mut cx, &out, kind); }
    mods::set_shared("frame.welcomed".into(), json!("test"));
    let mut view = None;
    let extent = if kind == "small" { size(px(420.), px(300.)) } else { size(px(1200.), px(760.)) };
    let core = connect(&world);
    let window = cx.open_window(extent, |window, cx| {
        let v = cx.new(|cx| AppWindow::with_file_events(core, requests, Some(crate::files::FileEvents::for_test(mods::app_dir())), window, cx));
        view = Some(v.clone());
        v
    }).unwrap();
    Look { cx, window: window.into(), view: view.unwrap(), world, out, kind: kind.to_owned() }
}

/// A person gives a helper a tab, and its starter ends: it goes on. Sent back, it ends with it.
#[::std::prelude::v1::test]
fn a_helper_with_a_pane_outlives_its_starter_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let get = |address: &str| core.call("terminal.get", json!({ "terminal": address })).unwrap();
    let run = |parent: Option<&str>, outlive: bool| {
        let params = json!({ "argv": ["/bin/sleep", "600"], "parent": parent, "outlive_parent": outlive, "literal": true });
        core.call("terminal.run", params).unwrap()["address"].as_str().unwrap().to_owned()
    };
    look.wait();
    look.run("space.new", json!({ "name": "first", "argv": ["/bin/sleep", "600"] }));
    look.wait();
    let starter = core.call("terminal.list", json!({})).unwrap()["terminals"][0]["address"].as_str().unwrap().to_owned();
    let (hidden, placed, returned, free) = (run(Some(&starter), false), run(Some(&starter), false), run(Some(&starter), false), run(Some(&starter), true));
    look.wait();
    let ties = |look: &mut Look| { look.wait(); [&placed, &returned, &free].map(|t| get(t)["die_with_parent"] == true) };
    for helper in [&placed, &returned, &free] { look.run("terminal.keep", json!({ "terminal": helper })); look.wait(); }
    assert_eq!(ties(&mut look), [false, false, false]);
    for helper in [&returned, &free] { look.run("terminal.park", json!({ "terminal": helper })); }
    assert_eq!(ties(&mut look), [false, true, false], "one started to outlive its starter still does");
    assert_eq!((get(&placed)["keep"].clone(), get(&returned)["keep"].clone()), (json!(true), json!(false)));
    let pane = look.edit(|this, _, _| this.model.pane_of(&starter).unwrap());
    look.run("pane.close", json!({ "pane": pane }));
    look.wait();
    let live = |t: &str| get(t)["state"] == "live";
    assert_eq!([&starter, &hidden, &returned, &placed, &free].map(|t| live(t)), [false, false, false, true, true]);
    assert!(look.edit(|this, _, _| this.model.pane_of(&placed).is_some()));
}

/// On a real core, in a home and a session of its own: `scripts/on-core <test program>` runs it.
#[::std::prelude::v1::test]
fn a_terminal_runs_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    let bin = crate::core_bin::find(None).unwrap().expect("apollo-core on PATH");
    crate::core_bin::use_core(bin);
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    assert_eq!(crate::apc::check(&core.hello), Ok(()));
    look.wait();
    let script = "printf 'on %s, tmux [%s]\\n' \"$TERM_PROGRAM\" \"$TMUX\"; sleep 600";
    look.run("space.new", json!({ "name": "first", "argv": ["/bin/sh", "-c", script] }));
    look.wait();
    let list = core.call("terminal.list", json!({})).unwrap();
    let terminal = &list["terminals"][0];
    let text = core.call("terminal.read", json!({ "terminal": terminal["address"] })).unwrap();
    assert!(text["text"].as_str().unwrap().contains("on kitty, tmux []"), "{text}");
    assert!(terminal["labels"]["apollo.space"].is_string() && terminal["labels"]["apollo.tab"].is_string(), "{terminal}");
    let document = core.call("doc.get", json!({ "name": "apollo-app" })).unwrap();
    assert_eq!(document["value"]["spaces"][0]["name"], "first", "{document}");
    look.take("first-terminal");
}

/// A script that says it is an agent of a kind, as real ones do, and repeats what is typed. How to run it.
fn stand_in(kind: &str) -> [String; 2] {
    let script = mods::home().join(format!("{kind}.sh"));
    std::fs::write(&script, format!("printf '\\033]7501;state=idle:app={kind}\\033\\\\ready\\n'\ncat\n")).unwrap();
    ["/bin/sh".into(), script.to_str().unwrap().into()]
}

/// Until it is so, on a real core and a clock of its own.
fn until(look: &mut Look, what: &str, mut so: impl FnMut(&mut Look) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !so(look) {
        assert!(Instant::now() < end, "never: {what}");
        look.cx.run_until_parked();
        look.cx.advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[cfg(unix)]
#[::std::prelude::v1::test]
fn a_name_and_a_child_agent_live_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    let bin = crate::core_bin::find(None).unwrap().expect("apollo-core on PATH");
    crate::core_bin::use_core(bin);
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    // Another client of the same core, such as another window.
    let other = |method: &str, params: Value| Core::connect().unwrap().call(method, params).unwrap();
    let apc = |args: &[&str]| assert!(std::process::Command::new("apc").args(args).stdin(std::process::Stdio::null()).output().unwrap().status.success(), "apc {args:?}");
    let shown = |look: &mut Look, terminal: &str| look.edit(|this, _, _| this.agent_name(terminal).map(str::to_owned));
    let agents = |look: &mut Look| look.edit(|_, _, _| mods::published("agents").as_array().unwrap().iter().map(|a| (a["address"].as_str().unwrap().to_owned(), a["focused"] == true)).collect::<Vec<_>>());
    look.wait();
    look.run("space.new", json!({ "name": "storefront", "argv": stand_in("claude-code") }));
    until(&mut look, "the agent is listed", |look| agents(look).len() == 1);
    let starter = agents(&mut look)[0].0.clone();

    // Named here, and every window reads it from the core; its pane has the name every pane has.
    let name = "Fix Login #2 · 修复 🔴";
    look.run("agent.rename", json!({ "terminal": starter, "name": name }));
    until(&mut look, "the name is shown", |look| shown(look, &starter).as_deref() == Some(name));
    let labels = || other("terminal.get", json!({ "terminal": starter }))["labels"].clone();
    until(&mut look, "the pane's name is written", |_| labels()["apollo.pane-name"] == "storefront #1");
    assert_eq!((&labels()["apollo.name"], &labels()["apollo.name-kind"], &labels()["apollo.space-name"]), (&json!(name), &json!("claude"), &json!("storefront")));
    let document = other("doc.get", json!({ "name": "apollo-app" }));
    assert_eq!(document["value"]["spaces"][0]["tabs"][0]["root"]["children"][0]["number"], 1, "{document}");
    // Named by another window: this one shows it.
    other("terminal.label", json!({ "terminal": starter, "labels": { "apollo.name": "Ship It" } }));
    until(&mut look, "the other window's name", |look| shown(look, &starter).as_deref() == Some("Ship It"));

    // Agents it starts are in the list, a program is not.
    let start = |argv: &[String]| other("terminal.run", json!({ "argv": argv, "caller": starter }))["address"].as_str().unwrap().to_owned();
    start(&["sleep".into(), "600".into()]);
    let child = start(&stand_in("codex"));
    until(&mut look, "the child is listed", |look| agents(look).len() == 2);
    look.take("two-agents");
    // It opens over the tab, is the current one, and takes what is typed.
    look.run("agent.next", json!({}));
    until(&mut look, "the child is shown", |look| agents(look) == [(starter.clone(), false), (child.clone(), true)]);
    look.take("child-shown");
    look.keys("h e l l o enter");
    let screen = || other("terminal.read", json!({ "terminal": child }))["text"].as_str().unwrap().to_owned();
    until(&mut look, "typed into the child", |_| screen().matches("hello").count() == 2);
    look.run("agent.rename", json!({ "name": "Second Look" }));
    until(&mut look, "the child's name", |look| shown(look, &child).as_deref() == Some("Second Look"));
    assert_eq!(shown(&mut look, &starter).as_deref(), Some("Ship It"));
    // Closing the view never ends it.
    look.close();
    look.wait();
    assert_eq!(other("terminal.get", json!({ "terminal": child }))["state"], "live");
    assert_eq!(agents(&mut look), [(starter.clone(), true), (child.clone(), false)]);

    // The core restarts: both are there, with their names.
    apc(&["server", "restart"]);
    until(&mut look, "the window is connected again", |look| look.edit(|this, _, _| this.core.call_timeout("terminal.list", json!({}), Duration::from_secs(1)).is_ok()));
    look.wait();
    assert_eq!((shown(&mut look, &starter).as_deref(), shown(&mut look, &child).as_deref()), (Some("Ship It"), Some("Second Look")));
    // Its holder dies, and the programs with it. The core brings the terminal back; no agent runs there until it is started again.
    let holder = other("server.status", json!({}))["holder"]["pid"].as_i64().unwrap();
    let pid = other("terminal.get", json!({ "terminal": starter }))["pid"].clone();
    assert!(std::process::Command::new("kill").args(["-9", &holder.to_string()]).status().unwrap().success());
    until(&mut look, "the terminal is back", |_| Core::connect().and_then(|c| c.call("terminal.get", json!({ "terminal": starter }))).is_ok_and(|r| r["pid"].is_number() && r["pid"] != pid));
    until(&mut look, "the agent is gone", |look| agents(look).iter().all(|(a, _)| *a != starter) && shown(look, &starter).is_none());
    other("terminal.send", json!({ "terminal": starter, "text": stand_in("claude-code").join(" ") }));
    until(&mut look, "the agent is back, and its name", |look| shown(look, &starter).as_deref() == Some("Ship It"));

    // One that ends while it is shown: its starter is there again.
    let last = start(&stand_in("codex"));
    until(&mut look, "the last child is listed", |look| agents(look).iter().any(|(a, _)| *a == last));
    look.run("agent.focus", json!({ "terminal": last }));
    until(&mut look, "it is shown", |look| agents(look).contains(&(last.clone(), true)));
    look.wait();
    look.keys("ctrl-d");
    until(&mut look, "its starter is there again", |look| agents(look).contains(&(starter.clone(), true)) && look.edit(|this, _, _| this.overlays.is_empty()));
    look.take("back-at-starter");

    // Nothing is left for the next test on this core.
    look.run("space.close", json!({ "id": look.view.read_with(&look.cx, |this, _| this.model.active.clone()), "confirmed": true }));
    let list = || other("terminal.list", json!({}))["terminals"].as_array().unwrap().clone();
    until(&mut look, "all ended", |_| list().iter().all(|t| t["state"] != "live" || t["argv"][0] == "sleep"));
    for t in list() {
        if t["state"] == "live" { other("terminal.kill", json!({ "terminal": t["address"] })); }
        other("terminal.rm", json!({ "terminal": t["address"] }));
    }
    until(&mut look, "the layout is saved", |_| other("doc.get", json!({ "name": "apollo-app" }))["value"]["spaces"] == json!([]));
}

/// Its own copy of the core is updated from a folder: terminals live on, and the window is back on it.
#[cfg(unix)]
#[::std::prelude::v1::test]
fn an_update_keeps_terminals_and_the_window_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    // Never the one on PATH: an update replaces the program it is asked of.
    let (bin, site) = (mods::home().join(".local/bin"), mods::home().join("site"));
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::create_dir_all(site.join("core")).unwrap();
    std::fs::copy(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"), bin.join("apollo-core")).unwrap();
    std::os::unix::fs::symlink("apollo-core", bin.join("apc")).unwrap();
    crate::core_bin::use_core(bin.join("apollo-core"));
    let archive = site.join("core.tar.gz");
    assert!(std::process::Command::new("tar").arg("-czf").arg(&archive).arg("-C").arg(&bin).arg("apollo-core").status().unwrap().success());
    // SAFETY: this process runs this test only, and nothing reads the environment yet.
    unsafe { std::env::set_var("APC_RELEASES_URL", format!("file://{}", site.display())) };
    let release = |sha: &str| {
        let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let list = json!({ "version": "99.0.0", "generation": 1, "notes": "v99.0.0", "targets": { target: { "url": format!("file://{}", archive.display()), "sha256": sha } } });
        std::fs::write(site.join("core/latest.json"), serde_json::to_string_pretty(&list).unwrap()).unwrap();
    };
    mods::write_workspace().unwrap();
    let mut look = open("update", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let address = core.run(vec!["/bin/sh".into(), "-c".into(), "echo here; sleep 600".into()], None, json!({}), None, None, Value::Null).unwrap();
    let pid = |core: &Core| core.call("terminal.get", json!({ "terminal": address })).unwrap()["pid"].clone();
    let before = pid(&core);

    release("0");
    let error = crate::core_bin::update().unwrap_err();
    assert!(error.contains("checksum"), "{error}");
    look.wait();
    assert!(Arc::ptr_eq(&core, &look.edit(|this, _, _| this.core.clone())), "a failed update leaves everything as it was");

    release(&crate::update::sha256(&std::fs::read(&archive).unwrap()));
    assert_eq!(Ok(core.hello["version"].as_str().unwrap().to_owned()), crate::core_bin::update());
    for _ in 0..20 {
        look.wait();
        if !Arc::ptr_eq(&core, &look.edit(|this, _, _| this.core.clone())) { break; }
    }
    let fresh = look.edit(|this, _, _| this.core.clone());
    assert!(!Arc::ptr_eq(&core, &fresh), "the window is on the new core");
    assert_eq!(pid(&fresh), before, "the program never stopped");
    fresh.call("terminal.kill", json!({ "terminal": address })).unwrap();

    // One that can't serve the app takes its place: the window says so, and takes no part in it.
    let told = |look: &mut Look| look.edit(|this, _, _| this.overlays.iter().filter_map(|o| Some(o.instance.as_ref()?.props.to_string())).find(|p| p.contains("newer apollo-core")));
    let real = crate::core_bin::path();
    crate::core_bin::use_core(crate::core_bin::tests::fixtures().join("apollo-core"));
    let stop = || std::process::Command::new(&real).args(["server", "stop"]).status().unwrap();
    assert!(stop().success());
    let mut said = None;
    for _ in 0..10 {
        look.wait();
        said = said.or(told(&mut look));
        if said.is_some() { break; }
    }
    let said = said.expect("a notice about the core");
    assert!(said.contains("terminal.attach") && said.contains("apc update"), "{said}");
    assert!(Arc::ptr_eq(&fresh, &look.edit(|this, _, _| this.core.clone())));
    crate::core_bin::use_core(real);
    look.wait();
    assert!(!Arc::ptr_eq(&fresh, &look.edit(|this, _, _| this.core.clone())), "back on one that can");
    assert_eq!(told(&mut look), None);
}

/// The screens shown instead of the window until a core runs.
fn setup(cx: &mut HeadlessAppContext, out: &std::path::Path, kind: &str) {
    use crate::{apc::Mismatch, setup::Need};
    for (name, need) in [
        ("install", Need::Install),
        ("connect", Need::Connect("the core pipe cannot be accessed\n\ntry again without elevation".into())),
        ("old", Need::Fix(Mismatch::TooOld { have: "0.0.1".into(), need: "9.9.9".into() })),
        ("newer", Need::Fix(Mismatch::Newer { generation: 2 })),
        ("missing", Need::Fix(Mismatch::Missing(vec!["terminal.keep".into()]))),
    ] {
        let window = cx.update(|cx| {
            crate::setup::open(need, async_channel::unbounded().1, cx);
            *cx.windows().last().unwrap()
        });
        cx.run_until_parked();
        let image = cx.update_window(window, |_, window, cx| {
            window.draw(cx).clear(cx);
            let image = window.render_to_image().unwrap();
            window.remove_window();
            image
        }).unwrap();
        image.save(out.join(format!("setup-{name}-{kind}.png"))).unwrap();
    }
}

/// The tabs, and what opens over them.
fn windows(look: &mut Look) {
    for (name, x, y) in [
        ("tab", 540., 21.), ("tab-close", 464., 21.), ("tab-new", 716., 21.), ("files", 1064., 21.), ("header-agent", 400., 52.), ("header-plain", 900., 52.),
        ("search", 120., 49.), ("space", 120., 200.), ("space-new", 235., 117.), ("agent", 120., 278.), ("helper", 120., 362.), ("machine", 120., 89.), ("divider", 729., 400.),
    ] {
        look.hover(&format!("hover-{name}"), x, y);
    }
    // The keyboard in the sidebar, and in the pane without an agent.
    look.run("pane.focus", json!({ "pane": "p2" }));
    look.take("focus-plain-pane");
    look.run("pane.focus", json!({ "pane": "p1" }));
    look.run("tab.select", json!({ "index": 2 }));
    look.take("tab-needs-you");
    look.run("tab.select", json!({ "index": 3 }));
    look.take("split-down");
    look.run("pane.zoom", json!({ "pane": "p8" }));
    look.take("zoomed");
    look.run("pane.zoom", json!({ "pane": "p8" }));
    look.run("tab.select", json!({ "index": 1 }));
    look.run("terminal.search", json!({}));
    look.keys("c a r t");
    look.take("search");
    look.keys("escape");
    look.run("pane.focus", json!({ "pane": "p2" }));
    look.run("terminal.select", json!({ "at": { "row": 1, "col": 2 }, "mode": "word" }));
    look.take("selection");
    look.run("terminal.clear_selection", json!({}));
    look.run("pane.focus", json!({ "pane": "p1" }));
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
    look.click(22., 21., 1);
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
        look.run("app.settings", json!({ "section": section }));
        look.wait();
        let name = format!("settings-{section}");
        look.take(&name);
        look.scroll(&name, point(px(700.), px(420.)));
        look.close();
    }
    look.opens("welcome", "app.welcome", json!({}));
    for (what, id) in [("pane", "p1"), ("tab", "work"), ("space", "shop")] {
        let key = if what == "pane" { "pane" } else { "id" };
        // No name: the person is asked.
        look.edit(|this, window, cx| this.run(&format!("{what}.rename"), json!({ key: id }), window, cx));
        look.take(&format!("rename-{what}"));
        look.close();
    }
    look.edit(|this, window, cx| this.run("agent.rename", json!({ "terminal": "t1" }), window, cx));
    look.take("rename-agent");
    look.close();
    look.edit(|this, window, cx| this.run("space.close", json!({ "id": "shop" }), window, cx));
    look.take("confirm");
    look.close();
    for level in ["info", "success", "warning", "error"] {
        look.overlay(&format!("toast-{level}"), json!({ "kind": "toast", "notification": { "title": "Build finished", "body": "storefront took 12 seconds", "level": level } }));
    }
    for action in ["new", "open"] {
        look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "worktree", "kind": "dialog", "width": 560, "height": 480, "props": { "space": "shop", "action": action } }), window, cx));
        look.wait();
        look.take(&format!("worktree-{action}"));
        look.close();
    }
}

fn menus(look: &mut Look) {
    for (tab, target) in [
        ("pane", json!({ "pane": "p1", "terminal": "t1" })),
        ("tab", json!({ "id": "work", "space": "shop" })),
        ("space", json!({ "id": "shop" })),
        ("agent", json!({ "terminal": "t1" })),
        ("helper", json!({ "terminal": "t5" })),
        ("global", json!({})),
    ] {
        look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "menu", "kind": "popup", "at": { "x": 300, "y": 200 }, "width": 216, "height": 320, "props": { "tab": tab, "target": target } }), window, cx));
        look.wait();
        look.take(&format!("menu-{tab}"));
        look.close();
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
        look.run("space.select", json!({ "id": "devbox/infra" }));
        look.take(&format!("machine-{state}-shown"));
        look.edit(|this, window, cx| this.open_overlay(mods::new_overlay_id(), json!({ "mod": "menu", "kind": "popup", "at": { "x": 100, "y": 300 }, "width": 216, "height": 320, "props": { "tab": "machine", "target": { "machine": "devbox" } } }), window, cx));
        look.take(&format!("menu-machine-{state}"));
        look.close();
        look.run("space.select", json!({ "id": "shop" }));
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

/// Compares two folders of pictures (`APOLLO_LOOK_COMPARE=<before>:<after>`), pixel by pixel. What may
/// differ is in tests/look-differences.txt: `<picture>: <x>,<y>,<width>,<height> ... | <why>`, or
/// `<picture>: gone | <why>`, or `<picture>: new | <why>`. Without `-dark` or the like at its end, the
/// name is for every kind of that picture.
#[::std::prelude::v1::test]
fn compare() {
    let Ok(folders) = std::env::var("APOLLO_LOOK_COMPARE") else { return };
    let (before, after) = folders.split_once(':').unwrap();
    let allowed = std::fs::read_to_string(std::env::var_os("APOLLO_LOOK_DIFFERENCES").unwrap()).unwrap();
    let (compared, wrong) = differences(before.as_ref(), after.as_ref(), &allowed);
    println!("compared {compared} screens, {} wrong", wrong.len());
    assert!(compared > 0, "no pictures");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn differences(before: &std::path::Path, after: &std::path::Path, allowed: &str) -> (usize, Vec<String>) {
    let names = |dir: &std::path::Path| std::fs::read_dir(dir).unwrap().filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".png").map(str::to_owned)).collect::<BTreeSet<_>>();
    let mut rules = HashMap::new();
    let mut wrong = Vec::new();
    for line in allowed.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        match line.split_once(": ").and_then(|(name, rest)| Some((name, rest.split_once(" | ")?))) {
            Some((name, (what, why))) if !why.trim().is_empty() => drop(rules.insert(name, what.trim())),
            _ => wrong.push(format!("not a rule: {line}")),
        }
    }
    let (old, new) = (names(before), names(after));
    let mut used = HashSet::new();
    let all: Vec<_> = old.union(&new).cloned().collect();
    for name in &all {
        let rule = [name.as_str(), name.rsplit_once('-').unwrap().0].into_iter().find(|n| rules.contains_key(n));
        let what = rule.map_or("", |n| rules[n]);
        let ok = match (old.contains(name), new.contains(name)) {
            (true, false) => { used.extend(rule); what == "gone" }
            (false, true) => { used.extend(rule); what == "new" }
            _ => {
                let open = |dir: &std::path::Path| image::open(dir.join(format!("{name}.png"))).unwrap().into_rgba8();
                let (a, b) = (open(before), open(after));
                if a == b { continue; }
                used.extend(rule);
                let areas: Vec<Vec<u32>> = what.split_whitespace().map(|r| r.split(',').filter_map(|n| n.parse().ok()).collect()).filter(|r: &Vec<u32>| r.len() == 4).collect();
                let free = |x: u32, y: u32| areas.iter().any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]);
                if a.dimensions() != b.dimensions() {
                    wrong.push(format!("{name}: {:?} became {:?}", a.dimensions(), b.dimensions()));
                    continue;
                }
                let off: Vec<_> = a.enumerate_pixels().filter(|(x, y, p)| *p != b.get_pixel(*x, *y) && !free(*x, *y)).map(|(x, y, _)| (x, y)).collect();
                if !off.is_empty() {
                    let (left, top) = (off.iter().map(|p| p.0).min().unwrap(), off.iter().map(|p| p.1).min().unwrap());
                    let (right, bottom) = (off.iter().map(|p| p.0).max().unwrap(), off.iter().map(|p| p.1).max().unwrap());
                    wrong.push(format!("{name}: {} pixels differ in {left},{top},{},{}", off.len(), right - left + 1, bottom - top + 1));
                    continue;
                }
                true
            }
        };
        if !ok { wrong.push(format!("{name}: {}", if old.contains(name) { "gone" } else { "new" })); }
    }
    // A rule nothing needs would excuse the next mistake.
    wrong.extend(rules.keys().filter(|n| !used.contains(*n)).map(|n| format!("{n}: a rule for it, but nothing differs")));
    (all.len(), wrong)
}

#[::std::prelude::v1::test]
fn a_difference_is_allowed_only_in_its_rectangle() {
    let root = crate::test_tmp().join(format!("apollo-look-test-{}", std::process::id()));
    let (before, after) = (root.join("before"), root.join("after"));
    for dir in [&before, &after] { std::fs::create_dir_all(dir).unwrap(); }
    let mut picture = image::RgbaImage::new(10, 10);
    picture.save(before.join("tab-dark.png")).unwrap();
    picture.save(before.join("same-dark.png")).unwrap();
    picture.save(after.join("same-dark.png")).unwrap();
    picture.save(before.join("old-dark.png")).unwrap();
    picture.put_pixel(4, 5, image::Rgba([255; 4]));
    picture.save(after.join("tab-dark.png")).unwrap();
    let check = |rules: &str| differences(&before, &after, rules);
    assert_eq!(check("old: gone | U2"), (3, vec!["tab-dark: 1 pixels differ in 4,5,1,1".into()]));
    assert_eq!(check("old-dark: gone | U2\ntab: 0,0,4,10 5,0,5,10 | U2").1, ["tab-dark: 1 pixels differ in 4,5,1,1"]);
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1 | U2").1, [""; 0]);
    assert_eq!(check("tab: 4,5,1,1 | U2").1, ["old-dark: gone"]);
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1 | U2\nsame: 0,0,9,9 | U2").1, ["same: a rule for it, but nothing differs"]);
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1").1[0], "not a rule: tab: 4,5,1,1");
    std::fs::remove_dir_all(root).unwrap();
}
