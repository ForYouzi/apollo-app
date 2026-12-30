//! Pictures of the window as a person sees it: the real window and the shipped mods, drawn by the
//! real renderer into an image, on a stand-in core. Nothing opens on a screen.
//!
//! `scripts/look` runs it for two versions and compares what they draw.
mod scenes;

use super::*;
use gpui::{AnyWindowHandle, HeadlessAppContext};
use std::sync::Mutex;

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
}

/// What labels of this version start with.
const LABELS: &str = "herdr";

/// How long everything lasts already: "3d", for the next half day.
const AGE: u64 = 7 * 12 * 3_600_000;

fn core(world: Arc<Mutex<World>>) -> Arc<Core> {
    let hello = json!({
        "version": "9.9.9", "generation": 1, "core": { "id": "here", "name": "here" },
        "features": ["size_control", "automatic_input"], "methods": crate::hc::USES,
    });
    let mut channel = 0;
    crate::hc::stand_in(hello, move |method, params, stream| {
        let mut w = world.lock().unwrap();
        let on = params["on"].as_str().unwrap_or_default().to_owned();
        Ok(match method {
            "events.subscribe" => {
                channel += 1;
                w.events = Some(channel);
                json!({ "channel": channel, "seq": w.seq, "terminals": w.terminals })
            }
            "machine.list" => w.machines.clone(),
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
            "terminal.get" => w.terminals.iter().find(|t| t["address"] == params["terminal"]).cloned().unwrap_or(Value::Null),
            "server.status" => json!({ "version": "9.9.9", "installed_by": null }),
            _ => json!({}),
        })
    })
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

    fn edit(&mut self, change: impl FnOnce(&mut AppWindow, &mut Window, &mut Context<AppWindow>)) {
        let view = self.view.clone();
        self.cx.update_window(self.window, |_, window, cx| view.update(cx, |this, cx| change(this, window, cx))).unwrap();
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
        .map(|(agent, status, longer)| (agent.to_owned(), json!({ "status": status, "at": model::now_ms() - AGE - longer }))).collect();
    std::fs::write(store, json!({ "agents.changed": Value::Object(since).to_string() }).to_string()).unwrap();
    let world = Arc::new(Mutex::new(scenes::world(code.to_str().unwrap(), news)));
    let mut cx = HeadlessAppContext::with_platform(text_system(), Arc::new(herdr_shell::AppAssets::new(mods::app_dir())), gpui_platform::current_headless_renderer);
    cx.allow_parking();
    let requests = cx.update(|cx| {
        cx.set_reduce_motion(true);
        let fonts = settings::BUNDLED_FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect();
        cx.text_system().add_fonts(fonts).unwrap();
        settings::note_fonts(cx.text_system().all_font_names());
        mods::init(cx);
        mods::install_policy()
    });
    if !news && ["dark", "light"].contains(&kind.as_str()) { setup(&mut cx, &out, &kind); }
    mods::set_shared("frame.welcomed".into(), json!("test"));
    let mut view = None;
    let extent = if kind == "small" { size(px(420.), px(300.)) } else { size(px(1200.), px(760.)) };
    let window = cx.open_window(extent, |window, cx| {
        let v = cx.new(|cx| AppWindow::with_file_events(core(world.clone()), requests, Some(crate::files::FileEvents::for_test(mods::app_dir())), window, cx));
        view = Some(v.clone());
        v
    }).unwrap();
    let mut look = Look { cx, window: window.into(), view: view.unwrap(), world, out, kind: kind.clone() };
    scenes::draw(&mut look, news);
}

/// The screens shown instead of the window until a core runs.
fn setup(cx: &mut HeadlessAppContext, out: &std::path::Path, kind: &str) {
    use crate::{hc::Mismatch, setup::Need};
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
            (true, false) => what == "gone",
            (false, true) => what == "new",
            _ => {
                let open = |dir: &std::path::Path| image::open(dir.join(format!("{name}.png"))).unwrap().into_rgba8();
                let (a, b) = (open(before), open(after));
                if a == b { continue; }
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
        used.extend(rule);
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
