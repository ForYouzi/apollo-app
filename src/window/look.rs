//! Pictures of the window as a person sees it: the real window and the shipped mods, drawn by the
//! real renderer into an image, on a stand-in core. Nothing opens on a screen.
//!
//! The pictures in README.md are drawn this way (readme.rs, `scripts/look`), and the tests on a real
//! core use the same window.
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
mod scopes;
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
#[cfg(unix)]
mod mixed;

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
                let mut started = readme::terminal("t9", "", "/", &["claude"], None, params["labels"].clone());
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
        model.spaces.push(model::Space { id: text("id"), name: text("name"), folder: text("folder"), machine: None, group: None, elsewhere: false, tabs, active: None });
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

    fn close(&mut self) {
        self.edit(|this, window, cx| {
            for id in this.overlays.iter().map(|o| o.id.clone()).collect::<Vec<_>>() { this.close_overlay(&id, window, cx); }
        });
        self.settle();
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

    fn run(&mut self, name: &str, args: Value) {
        let view = self.view.clone();
        let reply = self.cx.update_window(self.window, |_, window, cx| view.update(cx, |this, cx| this.run_as(name, args, false, window, cx))).unwrap();
        assert!(reply.get("error").is_none(), "{name}: {reply}");
    }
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
    mods::set_shared("frame.welcomed".into(), json!("test"));
    let mut view = None;
    let extent = if kind == "readme" { readme::WINDOW } else { size(px(1200.), px(760.)) };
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
    until(&mut look, "the name of its space is written", |_| labels()["apollo.given-space"] == "storefront");
    assert_eq!((&labels()["apollo.name"], &labels()["apollo.name-kind"], &labels()["apollo.pane-number"]), (&json!(name), &json!("claude"), &json!("1")));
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
    // Tab: the keys go to the program. It is listed before it reads, and a Ctrl+D from before that may get lost on Windows.
    look.keys("tab h i enter");
    until(&mut look, "the last child reads", |_| other("terminal.read", json!({ "terminal": last }))["text"].as_str().unwrap().matches("hi").count() == 2);
    look.keys("ctrl-d");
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
