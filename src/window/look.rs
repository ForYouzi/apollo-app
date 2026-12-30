//! Pictures of the window as a person sees it: the real window and the shipped mods, drawn by the
//! real renderer into an image, on a stand-in core. Nothing opens on a screen.
//!
//! `scripts/look` runs it for two versions and compares what they draw. The pictures in README.md
//! are drawn the same way (readme.rs).
mod background;
mod agents;
mod commands;
#[cfg(unix)]
mod day;
mod early_keys;
mod hooks;
#[cfg(unix)]
mod joint;
mod on_core;
mod own_commands;
mod readme;
mod restore;
mod scenes;
mod shared;
#[cfg(unix)]
mod ssh;
mod worktrees;
#[cfg(windows)]
mod wsl;

use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext};
use std::sync::Mutex;
use crate::on_core::{apc, copy_core, install_there, kill, script, script_file, script_program, screens, sh, sleeper, there, typed};

mod machines;

/// Where a stand-in's terminals, layouts and machines are. The pictures change it as they go.
#[derive(Default)]
struct World {
    terminals: Vec<Value>,
    screens: HashMap<String, String>,
    documents: HashMap<String, Value>,
    names: HashMap<String, Value>,
    machines: Value,
    /// A change the event stream has to tell.
    seq: u64,
    events: Option<u32>,
    /// Calls that fail, and with what.
    refused: HashMap<&'static str, Value>,
    /// The files another machine has.
    files: Vec<String>,
}

/// What labels of this version start with.
const LABELS: &str = "apollo";

/// How long everything lasts already: "3d", for the next half day.
const AGE: u64 = 7 * 12 * 3_600_000;

fn core(world: Arc<Mutex<World>>) -> Arc<Core> {
    let hello = json!({
        "version": "9.9.9", "generation": 2, "core": { "id": "here", "name": "here" },
        "methods": crate::apc::USES,
    });
    let mut channel = 0;
    crate::apc::stand_in(hello, move |method, params, stream| {
        let mut w = world.lock().unwrap();
        let on = params["on"].as_str().unwrap_or_default();
        // By its id or its name, as in core.
        let known = w.machines["machines"].as_array().into_iter().flatten().find(|m| m["id"] == on);
        let on = known.map_or(on, |m| m["name"].as_str().unwrap()).to_owned();
        if let Some(error) = w.refused.get(method) { return Err(error.clone()); }
        Ok(match method {
            "events.subscribe" => {
                channel += 1;
                w.events = Some(channel);
                json!({ "channel": channel, "seq": w.seq, "terminals": w.terminals, "machines": w.machines["machines"] })
            }
            "machine.list" => w.machines.clone(),
            "terminal.list" => json!({ "terminals": w.terminals }),
            "machine.connect" => w.machines["machines"][0].clone(),
            // The names of agents. Of other documents only that they are there.
            "doc.get" if params["name"] == apollo_agents::names::DOCUMENT => json!({ "version": 1, "value": w.names.get(&on) }),
            "doc.set" if params["name"] == apollo_agents::names::DOCUMENT => {
                w.names.insert(on, params["value"].clone());
                json!({ "version": 1 })
            }
            "doc.get" | "doc.set" if params["name"] != apollo_layout::DOCUMENT => json!({ "version": 1 }),
            "doc.get" => json!({ "version": 1, "value": w.documents.get(&on).map_or(Value::Null, layout) }),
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
                json!({ "channel": channel, "size_control": false, "terminal": terminal })
            }
            "terminal.run" => {
                let mut started = scenes::terminal("t9", "", "/", &["claude"], None, params["labels"].clone());
                started["argv"] = params["argv"].clone();
                w.terminals.push(started.clone());
                started
            }
            "terminal.get" => w.terminals.iter().find(|t| t["address"] == params["terminal"]).cloned().unwrap_or(Value::Null),
            "server.status" => json!({ "version": "9.9.9", "installed_by": null }),
            "file.stat" => json!({ "path": params["path"], "kind": "file", "exists": w.files.iter().any(|file| params["path"] == **file) }),
            _ => json!({}),
        })
    })
}

/// The layout with the spaces that a picture describes as the window has them.
fn layout(described: &Value) -> Value {
    let Some(spaces) = described["spaces"].as_array() else { return described.clone() };
    let mut model = Model::default();
    for space in spaces {
        let tabs = space["tabs"].as_array().into_iter().flatten().map(|tab| {
            let mut made = Tab::with_pane(tab["id"].as_str().unwrap(), tab["name"].as_str().unwrap(), Node::block(String::new(), Content::Terminal { terminal: String::new() }));
            made.root = serde_json::from_value(tab["root"].clone()).unwrap();
            made
        }).collect();
        let text = |key: &str| space[key].as_str().unwrap_or_default().to_owned();
        model.spaces.push(model::Space { id: text("id"), name: text("name"), folder: text("folder"), machine: None, tabs, active: None });
    }
    json!(crate::shared::Shared::of(&model, None, 1).layout())
}

/// The real fonts. macOS makes its platform on the main thread only, and a test has another.
fn text_system() -> Arc<dyn gpui::PlatformTextSystem> {
    #[cfg(target_os = "macos")]
    return Arc::new(gpui_apple::AppleTextSystem::new());
    #[cfg(not(target_os = "macos"))]
    gpui_platform::current_platform(true).text_system()
}

/// What draws without a window. On Windows ours does: the platform has none.
fn renderer() -> anyhow::Result<Option<Box<dyn gpui::PlatformHeadlessRenderer>>> {
    #[cfg(windows)]
    return Ok(Some(Box::new(gpui_windows::DirectXHeadlessRenderer::new()?)));
    #[cfg(not(windows))]
    gpui_platform::current_headless_renderer()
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

    /// The rest of a page that scrolls, from its end up, two screenfuls: what is above that is in the
    /// first picture. From the end, a row less at the top moves nothing.
    fn scroll(&mut self, name: &str, at: Point<Pixels>) {
        for (page, by) in [("end", -30_000.), ("end-1", 300.), ("end-2", 300.)] {
            let before = self.image().into_raw();
            self.cx.update_window(self.window, |_, window, cx| {
                window.dispatch_event(gpui::PlatformInput::MouseMove(gpui::MouseMoveEvent { position: at, pressed_button: None, modifiers: Default::default() }), cx);
                window.dispatch_event(gpui::PlatformInput::Scroll(gpui::ScrollEvent {
                    position: at, delta: gpui::ScrollDelta::Pixels(point(px(0.), px(by))), ..Default::default()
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

/// Does nothing without `APOLLO_LOOK`, the folder the pictures go to; `scripts/look` sets it, with a
/// home, a PATH and a clock of its own. One look per process: mods, settings and fonts are process-wide.
#[::std::prelude::v1::test] // gpui has a `test` of its own
fn pictures() {
    let Some(out) = std::env::var_os("APOLLO_LOOK").map(PathBuf::from) else { return };
    // `new-dark` and `new-light`: what only v1.0.0 has.
    let run = std::env::var("APOLLO_LOOK_KIND").unwrap();
    let (news, kind) = run.strip_prefix("new-").map_or((false, run.clone()), |kind| (true, kind.to_owned()));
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
    // t5 an hour longer than the other idle one: of two alike, the later one is first.
    let since: serde_json::Map<_, _> = [("t1", "working", 0), ("t5", "idle", 3_600_000), ("t3", "blocked", 0), ("t6", "idle", 0), ("devbox/t1", "working", 0)].into_iter()
        .map(|(agent, status, longer)| (agent.to_owned(), json!({ "s": status, "at": model::now_ms() - AGE - longer }))).collect();
    std::fs::write(store, json!({ "agents.changed": Value::Object(since).to_string() }).to_string()).unwrap();
    let world = Arc::new(Mutex::new(scenes::world(code.to_str().unwrap(), news)));
    let mut look = open(&run, out, world, |world| core(world.clone()));
    look.kind = kind;
    scenes::draw(&mut look, news);
}

/// The window with the shipped mods in the home that is set, on the core `connect` gives.
fn open(kind: &str, out: PathBuf, world: Arc<Mutex<World>>, connect: impl FnOnce(&Arc<Mutex<World>>) -> Arc<Core>) -> Look {
    let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(apollo_shell::AppAssets::new(mods::app_dir())), renderer);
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
    let extent = match kind { "small" => size(px(420.), px(300.)), "readme" => readme::WINDOW, _ => size(px(1200.), px(760.)) };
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
        let params = json!({ "argv": sleeper(), "parent": parent, "outlive_parent": outlive, "literal": true });
        core.call("terminal.run", params).unwrap()["address"].as_str().unwrap().to_owned()
    };
    look.wait();
    look.run("space.new", json!({ "name": "first", "argv": sleeper() }));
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
    let line = "printf 'on %s, tmux [%s]\\n' \"$TERM_PROGRAM\" \"$TMUX\"; sleep 600";
    look.run("space.new", json!({ "name": "first", "argv": script(line) }));
    look.wait();
    let list = core.call("terminal.list", json!({})).unwrap();
    let terminal = &list["terminals"][0];
    let text = core.call("terminal.read", json!({ "terminal": terminal["address"] })).unwrap();
    assert!(text["text"].as_str().unwrap().contains("on kitty, tmux []"), "{text}");
    assert_eq!((&terminal["labels"]["apollo.pane"], &terminal["labels"]["apollo.by"]), (&json!("w1:p1"), &json!("app")), "{terminal}");
    let document = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap();
    assert_eq!(document["value"]["workspaces"][0]["name"], "first", "{document}");
    look.take("first-terminal");
}

/// A script that says it is an agent of a kind, as real ones do, and repeats what is typed. How to run it.
fn stand_in(kind: &str) -> Vec<String> {
    script_file(&mods::home().join(format!("{kind}.sh")), &format!("printf '\\033]7501;state=idle:app={kind}\\033\\\\ready\\n'\ncat\n"))
}

/// Until it is so, on a real core and a clock of its own.
fn until(look: &mut Look, what: &str, mut so: impl FnMut(&mut Look) -> bool) {
    let end = Instant::now() + Duration::from_secs(60);
    while !so(look) {
        if Instant::now() > end {
            let says = look.edit(|this, _, _| this.overlays.iter().filter_map(|o| Some(o.instance.as_ref()?.props.to_string())).collect::<Vec<_>>());
            panic!("never: {what}; the window says {says:?}{}", screens());
        }
        look.cx.run_until_parked();
        look.cx.advance_clock(Duration::from_millis(100));
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// Apollo TUI gives its own size to terminals that nobody looks at, so it has to know this window.
#[::std::prelude::v1::test]
fn other_clients_know_what_this_window_shows_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let windows = || {
        let list = core.call("doc.list", json!({ "prefix": "apollo.window." })).unwrap();
        list["docs"].as_array().unwrap().iter().map(|d| core.call("doc.get", json!({ "name": d["name"] })).unwrap()["value"].clone()).collect::<Vec<_>>()
    };
    let shows = |look: &mut Look, what: &str, terminals: &[&str]| until(look, what, |_| matches!(&windows()[..], [one] if one["shows"] == json!(terminals)));
    look.wait();
    look.run("space.new", json!({ "name": "storefront", "argv": sleeper() }));
    shows(&mut look, "the first terminal", &["t1"]);
    let left = windows()[0]["expires_ms"].as_u64().unwrap().saturating_sub(model::now_ms());
    assert!((30_000..=60_000).contains(&left), "{left}");
    look.run("tab.new", json!({ "argv": sleeper() }));
    shows(&mut look, "the new tab in its place", &["t2"]);
    look.run("pane.split", json!({ "direction": "right", "argv": sleeper() }));
    shows(&mut look, "both panes of the tab", &["t2", "t3"]);
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    assert!(windows().is_empty(), "the window is closed");
}

/// Its conversation starts in the folder that a person names, and it waits on when that isn't there.
#[::std::prelude::v1::test]
fn a_waiting_terminal_starts_in_another_folder_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    mods::write_workspace().unwrap();
    let (gone, new) = (mods::home().join("gone"), mods::home().join("new"));
    for folder in [&gone, &new] { std::fs::create_dir(folder).unwrap(); }
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let ask = |method: &str, params: Value| core.call(method, params).unwrap();
    look.wait();
    look.run("space.new", json!({ "name": "first", "folder": gone, "argv": script("sleep 600") }));
    look.wait();
    let terminal = ask("terminal.list", json!({}))["terminals"][0]["address"].as_str().unwrap().to_owned();
    ask("terminal.keep", json!({ "terminal": terminal, "recovery": "manual" }));
    ask("terminal.resume", json!({ "terminal": terminal, "argv": script("echo talk goes on in $(pwd); sleep 600"), "cwd": gone, "how": "direct" }));
    ask("terminal.park", json!({ "terminals": [terminal] }));
    std::fs::remove_dir(&gone).unwrap();
    until(&mut look, "it waits", |look| look.edit(|this, _, _| this.live[&terminal]["waiting"] == true));

    look.run("terminal.start_again", json!({ "terminal": terminal, "folder": gone }));
    look.wait();
    assert_eq!(ask("terminal.get", json!({ "terminal": terminal }))["waiting"], true);
    look.run("terminal.start_again", json!({ "terminal": terminal, "folder": new }));
    until(&mut look, "it goes on in the new folder", |_| ask("terminal.read", json!({ "terminal": terminal }))["text"].as_str().is_some_and(|text| text.contains("talk goes on in") && text.contains("/new")));
    until(&mut look, "its pane shows it", |look| look.edit(|this, _, cx| this.terms.values().any(|t| t.address == terminal && t.view.read(cx).is_attached())));
}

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
    let document = other("doc.get", json!({ "name": apollo_layout::DOCUMENT }));
    assert_eq!(document["value"]["workspaces"][0]["tabs"][0]["panes"]["w1:p1"]["number"], 1, "{document}");
    // Named by another window: this one shows it.
    other("terminal.label", json!({ "terminal": starter, "labels": { "apollo.name": "Ship It" } }));
    until(&mut look, "the other window's name", |look| shown(look, &starter).as_deref() == Some("Ship It"));

    // Agents it starts are in the list, a program is not.
    let start = |argv: &[String]| other("terminal.run", json!({ "argv": argv, "caller": starter }))["address"].as_str().unwrap().to_owned();
    start(&sleeper());
    let child = start(&stand_in("codex"));
    until(&mut look, "the child is listed", |look| agents(look).len() == 2);
    look.take("two-agents");
    // It opens over the tab, is the current one, and gets what is typed into its field.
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
    let holder = other("server.status", json!({}))["holder"]["pid"].as_u64().unwrap();
    let pid = other("terminal.get", json!({ "terminal": starter }))["pid"].clone();
    kill(holder);
    until(&mut look, "the terminal is back", |_| Core::connect().and_then(|c| c.call("terminal.get", json!({ "terminal": starter }))).is_ok_and(|r| r["pid"].is_number() && r["pid"] != pid));
    until(&mut look, "the agent is gone", |look| agents(look).iter().all(|(a, _)| *a != starter) && shown(look, &starter).is_none());
    other("terminal.send", json!({ "terminal": starter, "text": typed(&stand_in("claude-code")) }));
    until(&mut look, "the agent is back, and its name", |look| shown(look, &starter).as_deref() == Some("Ship It"));

    // One that ends while it is shown: its starter is there again.
    let last = start(&stand_in("codex"));
    until(&mut look, "the last child is listed", |look| agents(look).iter().any(|(a, _)| *a == last));
    look.run("agent.focus", json!({ "terminal": last }));
    until(&mut look, "it is shown", |look| agents(look).contains(&(last.clone(), true)));
    look.wait();
    // Tab: the keys go to the program.
    look.keys("tab ctrl-d");
    until(&mut look, "its starter is there again", |look| agents(look).contains(&(starter.clone(), true)) && look.edit(|this, _, _| this.overlays.is_empty()));
    look.take("back-at-starter");

    // Nothing is left for the next test on this core.
    look.run("space.close", json!({ "id": look.view.read_with(&look.cx, |this, _| this.model.active.clone()), "confirmed": true }));
    let list = || other("terminal.list", json!({}))["terminals"].as_array().unwrap().clone();
    until(&mut look, "all ended", |_| list().iter().all(|t| t["state"] != "live" || t["argv"] == json!(sleeper())));
    for t in list() {
        if t["state"] == "live" { other("terminal.kill", json!({ "terminal": t["address"] })); }
        other("terminal.rm", json!({ "terminal": t["address"] }));
    }
    until(&mut look, "the layout is saved", |_| other("doc.get", json!({ "name": apollo_layout::DOCUMENT }))["value"]["workspaces"] == json!([]));
}

/// Its own copy of the core is updated from a folder: terminals live on, and the window is back on it.
#[::std::prelude::v1::test]
fn an_update_keeps_terminals_and_the_window_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    // Never the one on PATH: an update replaces the program it is asked of.
    let (bin, site) = (mods::home().join(".local/bin"), mods::home().join("site"));
    std::fs::create_dir_all(site.join("core")).unwrap();
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    crate::core_bin::use_core(copy_core(&bin));
    let (archive, tar, files): (_, _, &[&str]) = if cfg!(windows) {
        (site.join("core.zip"), r"C:\Windows\System32\tar.exe", &["-acf", "apollo-core.exe", "apc.exe", "conpty"])
    } else {
        (site.join("core.tar.gz"), "tar", &["-czf", "apollo-core"])
    };
    assert!(std::process::Command::new(tar).arg(files[0]).arg(&archive).arg("-C").arg(&bin).args(&files[1..]).status().unwrap().success());
    let url = |path: &std::path::Path| if cfg!(windows) { format!("file:///{}", path.display()).replace('\\', "/") } else { format!("file://{}", path.display()) };
    // SAFETY: this process runs this test only, and nothing reads the environment yet.
    unsafe { std::env::set_var("APC_RELEASES_URL", url(&site)) };
    let release = |sha: &str| {
        let target = format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH);
        let list = json!({ "version": "99.0.0", "generation": 2, "notes": "v99.0.0", "targets": { target: { "url": url(&archive), "sha256": sha } } });
        std::fs::write(site.join("core/latest.json"), serde_json::to_string_pretty(&list).unwrap()).unwrap();
    };
    mods::write_workspace().unwrap();
    let mut look = open("update", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let address = core.run(script("echo here; sleep 600"), None, json!({}), None, None, Value::Null).unwrap();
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
    let other = std::fs::read_to_string(crate::core_bin::tests::fixtures().join("apollo-core")).unwrap();
    crate::core_bin::use_core(script_program(&mods::home().join("other"), &other));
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

/// Compares two folders of pictures (`APOLLO_LOOK_COMPARE=<before>:<after>`), pixel by pixel. What may
/// differ is in tests/look-differences.txt: `<picture>: <x>,<y>,<width>,<height> ... | <why>`, or
/// `<picture>: gone | <why>`, or `<picture>: new | <why>`. Without `-dark` or the like at its end, the
/// name is for every kind of that picture; `settings-*` is for all that start so. With `macos: ` or
/// `linux: ` before it, a rule counts there only.
#[::std::prelude::v1::test]
fn compare() {
    let Ok(folders) = std::env::var("APOLLO_LOOK_COMPARE") else { return };
    let (before, after) = folders.split_once(':').unwrap();
    let allowed = std::fs::read_to_string(std::env::var_os("APOLLO_LOOK_DIFFERENCES").unwrap()).unwrap();
    let (compared, wrong) = differences(before.as_ref(), after.as_ref(), &allowed);
    let listed = allowed.lines().filter(|l| l.contains(" | ") && !l.starts_with('#')).count();
    println!("compared {compared} screens, {} wrong, {listed} rules for what may differ", wrong.len());
    assert!(compared > 0, "no pictures");
    assert!(wrong.is_empty(), "\n{}", wrong.join("\n"));
}

fn differences(before: &std::path::Path, after: &std::path::Path, allowed: &str) -> (usize, Vec<String>) {
    // `new-*` shows what only this version has: a person looks at those.
    let names = |dir: &std::path::Path| std::fs::read_dir(dir).unwrap().filter_map(|f| f.unwrap().file_name().to_str()?.strip_suffix(".png").filter(|n| !n.starts_with("new-")).map(str::to_owned)).collect::<BTreeSet<_>>();
    // (picture, what may differ, whether something did)
    let mut rules = Vec::new();
    let mut wrong = Vec::new();
    for line in allowed.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
        let rule = match line.split_once(": ") {
            Some((system @ ("macos" | "linux"), rule)) if system == std::env::consts::OS => rule,
            Some(("macos" | "linux", _)) => continue,
            _ => line,
        };
        match rule.split_once(": ").and_then(|(name, rest)| Some((name, rest.split_once(" | ")?))) {
            Some((name, (what, why))) if !why.trim().is_empty() => rules.push((name, what.trim(), false)),
            _ => wrong.push(format!("not a rule: {line}")),
        }
    }
    let fits = |rule: &str, name: &str| {
        let screen = name.rsplit_once('-').unwrap().0;
        rule.strip_suffix('*').map_or(rule == name || rule == screen, |start| screen.starts_with(start))
    };
    let (old, new) = (names(before), names(after));
    let all: Vec<_> = old.union(&new).cloned().collect();
    for name in &all {
        let mut its: Vec<_> = rules.iter_mut().filter(|(rule, ..)| fits(rule, name)).collect();
        let mut says = |what: &str| its.iter_mut().filter(|(_, rule, _)| *rule == what).map(|rule| rule.2 = true).count() > 0;
        let ok = match (old.contains(name), new.contains(name)) {
            (true, false) => says("gone"),
            (false, true) => says("new"),
            _ => {
                let open = |dir: &std::path::Path| image::open(dir.join(format!("{name}.png"))).unwrap().into_rgba8();
                let (a, b) = (open(before), open(after));
                if a == b { continue; }
                let areas: Vec<Vec<Vec<u32>>> = its.iter().map(|(_, what, _)| what.split_whitespace().map(|r| r.split(',').filter_map(|n| n.parse().ok()).collect()).filter(|r: &Vec<u32>| r.len() == 4).collect()).collect();
                if a.dimensions() != b.dimensions() {
                    wrong.push(format!("{name}: {:?} became {:?}", a.dimensions(), b.dimensions()));
                    continue;
                }
                let mut off = Vec::new();
                for (x, y, _) in a.enumerate_pixels().filter(|(x, y, p)| *p != b.get_pixel(*x, *y)) {
                    let mut free = false;
                    for (rule, areas) in its.iter_mut().zip(&areas) {
                        if areas.iter().any(|r| x >= r[0] && y >= r[1] && x < r[0] + r[2] && y < r[1] + r[3]) { (rule.2, free) = (true, true); }
                    }
                    if !free { off.push((x, y)); }
                }
                if !off.is_empty() {
                    // Something differs: which of its rules are needed shows when the picture is right.
                    for rule in &mut its { rule.2 = true; }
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
    wrong.extend(rules.iter().filter(|(.., used)| !used).map(|(name, what, _)| format!("{name}: {what}: a rule for it, but nothing differs")));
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
    picture.save(after.join("new-names-dark.png")).unwrap();
    let check = |rules: &str| differences(&before, &after, rules);
    assert_eq!(check("old: gone | U2"), (3, vec!["tab-dark: 1 pixels differ in 4,5,1,1".into()]));
    assert_eq!(check("old-dark: gone | U2\ntab: 0,0,4,10 5,0,5,10 | U2").1, ["tab-dark: 1 pixels differ in 4,5,1,1"]);
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1 | U2").1, [""; 0]);
    assert_eq!(check("tab: 4,5,1,1 | U2").1, ["old-dark: gone"]);
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1 | U2\nsame: 0,0,9,9 | U2").1, ["same: 0,0,9,9: a rule for it, but nothing differs"]);
    // Several rules for one picture count together, and each has to be needed.
    assert_eq!(check("old: gone | U2\nt*: 4,5,1,1 | U2").1, [""; 0]);
    assert_eq!(check("old: gone | U2\nt*: 4,5,1,1 | U2\ntab: 0,0,1,1 | U2").1, ["tab: 0,0,1,1: a rule for it, but nothing differs"]);
    let (here, there) = if cfg!(target_os = "macos") { ("macos", "linux") } else { ("linux", "macos") };
    if cfg!(any(target_os = "macos", target_os = "linux")) {
        assert_eq!(check(&format!("old: gone | U2\n{here}: tab: 4,5,1,1 | U2\n{there}: tab: 0,0,1,1 | U2")).1, [""; 0]);
        assert_eq!(check(&format!("old: gone | U2\n{there}: tab: 4,5,1,1 | U2")).1, ["tab-dark: 1 pixels differ in 4,5,1,1"]);
    }
    assert_eq!(check("old: gone | U2\ntab: 4,5,1,1").1[0], "not a rule: tab: 4,5,1,1");
    std::fs::remove_dir_all(root).unwrap();
}
