//! Draws the shipped Changes panel with real fonts and real git, without a window, and measures a
//! frame of a long diff. `CHANGES_LOOK=<folder>` keeps the pictures. macOS only: the other
//! platforms have no headless renderer on a build machine.
#[cfg(not(target_os = "macos"))]
fn main() {}

#[cfg(target_os = "macos")]
fn main() { look::main() }

#[cfg(target_os = "macos")]
mod look {
    use gpui::{prelude::*, *};
    use apollo_shell::{HostModule, HostObject, HostValue, ShellRuntime, policy::Policy};
    use serde_json::{Value, json};
    use std::{cell::RefCell, collections::BTreeMap, path::{Path, PathBuf}, process::Command, rc::Rc, sync::Arc, time::{Duration, Instant}};

    struct Rooted(Entity<apollo_shell::ShellRoot>, bool);
    impl Render for Rooted {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement { div().size_full().bg(rgb(if self.1 { 0xffffff } else { 0x141617 })).child(self.0.clone()) }
    }

    fn to_host(v: &Value) -> HostValue {
        match v {
            Value::Null => HostValue::Null,
            Value::Bool(b) => HostValue::Bool(*b),
            Value::Number(n) => HostValue::Number(n.as_f64().unwrap()),
            Value::String(s) => HostValue::Str(s.clone()),
            Value::Array(a) => HostValue::Array(a.iter().map(to_host).collect()),
            Value::Object(o) => HostValue::Object(o.iter().map(|(k, v)| (k.clone(), to_host(v))).collect()),
        }
    }
    fn from_host(v: &HostValue) -> Value {
        match v {
            HostValue::Null => Value::Null,
            HostValue::Bool(b) => json!(b),
            HostValue::Number(n) => json!(n),
            HostValue::Str(s) => json!(s),
            HostValue::Array(a) => Value::Array(a.iter().map(from_host).collect()),
            HostValue::Object(o) => Value::Object(o.iter().map(|(k, v)| (k.clone(), from_host(v))).collect()),
        }
    }

    fn theme(light: bool) -> Value {
        let mut colors = if light {
            json!({"background":"#ffffff","surface":"#f6f8fa","popover":"#ffffff","raised":"#f1f3f5","hover":"#e8eaed","selected":"#dfe3e8","border":"#d0d7de","input":"#d0d7de","foreground":"#1f2328","muted":"#59636e","dim":"#818b98","accent":"#0969da","accent_foreground":"#ffffff","solid":"#1f2328","solid_foreground":"#ffffff","blocked":"#9a6700","selection":"#b6d7ff"})
        } else {
            json!({"background":"#141617","surface":"#1d2021","popover":"#1d2021","raised":"#1c1f20","hover":"#32302f","selected":"#3c3836","border":"#3c3836","input":"#504945","foreground":"#cfbc97","muted":"#d5c4a1","dim":"#928374","accent":"#fabd2f","accent_foreground":"#141617","solid":"#fabd2f","solid_foreground":"#141617","blocked":"#fb4934","selection":"#3c3836"})
        };
        let ansi: [&str; 8] = if light { ["#24292f","#cf222e","#116329","#4d2d00","#0969da","#8250df","#1b7c83","#6e7781"] } else { ["#1d2021","#fb4934","#b8bb26","#fabd2f","#83a598","#d3869b","#8ec07c","#d5c4a1"] };
        for (i, color) in ansi.iter().enumerate() { colors[format!("ansi{i}")] = json!(color); }
        colors
    }

    type Shared = Rc<RefCell<BTreeMap<String, Value>>>;
    pub struct Host { commands: async_channel::Sender<String>, opened: Rc<RefCell<Vec<Value>>>, props: Rc<RefCell<Value>>, on: Rc<RefCell<bool>>, shared: Shared, runs: Rc<RefCell<Vec<Value>>>, pasted: Rc<RefCell<Vec<String>>>, edited: async_channel::Sender<()>, cwd: Rc<RefCell<String>> }

    /// The host functions the panel uses, answered by the real git and files of `repo`.
    fn apollo(repo: &Path, light: bool, props: Value) -> (HostModule, Host) {
        let (edited, edits) = async_channel::unbounded::<()>();
        let (commands, told) = async_channel::unbounded::<String>();
        let host = Host { commands, opened: Rc::default(), props: Rc::new(RefCell::new(props)), on: Rc::new(RefCell::new(true)), shared: Shared::default(), runs: Rc::default(), pasted: Rc::default(), edited, cwd: Rc::default() };
        let folder = repo.to_str().unwrap().to_owned();
        let agent = json!({"address":"t1","status":"idle","focused":true,"seq":1,"title":"Fix the totals","names":{"agent":"shop · Fix the totals","short":"Fix the totals"},"space_name":"shop","app":"claude-code","program":{"name":"Claude"}});
        let values = [
            ("theme", theme(light)),
            ("settings", json!({"font_size":13,"font_family":"JetBrains Mono","ui_font_family":"Geist","zoom":1})),
            ("window", json!({"active":true,"platform":"macos"})),
            ("spaces", json!([{"id":"s1","active":true,"folder":folder,"machine":null}])),
            ("agents", json!([agent])),
            ("terminals", json!([{"address":"t1","cwd":folder}])), ("terminalRows", json!({"total":1,"rows":[]})),
        ];
        let mut module = HostModule::new("apollo");
        for (name, value) in values { module = module.function(name, move |_| Ok(to_host(&value))); }
        let (props, on, opened) = (host.props.clone(), host.on.clone(), host.opened.clone());
        // The page over the terminals, as in layouts/main.json.
        module = module.function("props", move |_| Ok(to_host(&props.borrow())))
            .function("layout", move |_| Ok(to_host(&json!({"id":"center","type":"stack","active":if *on.borrow() { "changes" } else { "main" },"children":[{"id":"main","type":"block","content":{"tab":"active"}},{"id":"changes","type":"block","content":{"mod":"changes"}}]}))))
            .function("openOverlay", move |a| { opened.borrow_mut().push(from_host(a.value(0)?)); Ok(HostValue::Str("o1".into())) })
            .function("closeOverlay", |_| Ok(HostValue::Null))
            .function("home", |_| Ok(HostValue::Str(std::env::temp_dir().canonicalize().unwrap().to_str().unwrap().into())));
        let at = host.cwd.clone();
        *at.borrow_mut() = folder.clone();
        let place = move || { let cwd = at.borrow().clone(); json!({"pane":"p1","terminal":"t1","cwd":cwd}) };
        let pane = place.clone();
        module = module.function("focused", move |_| Ok(to_host(&place()))).function("panes", move |_| Ok(to_host(&json!([pane()]))));
        let (read, write) = (host.shared.clone(), host.shared.clone());
        let (runs, pasted) = (host.runs.clone(), host.pasted.clone());
        let module = module
            .function("shared", move |a| Ok(read.borrow().get(a.string(0)?).map(to_host).unwrap_or(HostValue::Null)))
            .function("setShared", move |a| { write.borrow_mut().insert(a.string(0)?.into(), from_host(a.value(1)?)); Ok(HostValue::Null) })
            .function("run", move |a| { runs.borrow_mut().push(json!([a.string(0)?, a.get(1).map(from_host)])); Ok(HostValue::Null) })
            .async_function("pasteText", move |a| { pasted.borrow_mut().push(a.string(1)?.into()); Ok(std::future::ready(Ok(HostValue::Null))) })
            .async_function("nextCommand", move |_| { let told = told.clone(); Ok(async move { match told.recv().await { Ok(c) => Ok(HostValue::Str(c)), Err(_) => std::future::pending().await } }) })
            .async_function("apc", |_| Ok(std::future::ready(Ok(HostValue::Null))))
            .async_function("writeTextFile", |a| { std::fs::write(a.string(0)?, a.string(1)?).unwrap(); Ok(std::future::ready(Ok(HostValue::Null))) })
            .cancellable_async_function("watchFolder", HostValue::Array(vec![]), move |_| {
                let edits = edits.clone();
                Ok(async move { let _ = edits.recv().await; Ok(HostValue::Array(vec!["edited".into()])) })
            })
            .async_function("exec", |a| {
                let strings = |v: &HostValue| v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect::<Vec<_>>();
                let out = Command::new(a.string(0)?).args(strings(a.value(1)?)).current_dir(a.get(2).and_then(|o| o.get("cwd")).and_then(HostValue::as_str).unwrap_or("/")).output().unwrap();
                let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
                Ok(std::future::ready(Ok(HostObject::new().field("code", f64::from(out.status.code().unwrap())).field("stdout", text(&out.stdout)).field("stderr", text(&out.stderr)).into())))
            })
            .async_function("readTextFile", |a| Ok(std::future::ready(Ok(std::fs::read_to_string(a.string(0)?).map(HostValue::from).unwrap_or(HostValue::Null)))))
            .async_function("highlightCode", |a| {
                let texts = a.value(1)?.as_array().unwrap().iter().map(|text| {
                    HostValue::Array(apollo_shell::highlight(a.string(0).unwrap(), text.as_str().unwrap()).into_iter().map(|(s, e, name)| to_host(&json!([s, e, name]))).collect())
                }).collect();
                Ok(std::future::ready(Ok(HostValue::Array(texts))))
            });
        (module, host)
    }

    fn git(repo: &Path, args: &[&str]) {
        let out = Command::new("git").current_dir(repo).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"]).args(args).output().unwrap();
        assert!(out.status.success(), "{args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn write(repo: &Path, path: &str, text: &str) {
        let path = repo.join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    }

    fn reviewed(dir: &Path) -> PathBuf {
        let repo = dir.join("shop");
        let filler = |from: usize, to: usize| (from..to).map(|i| format!("    log::trace!(\"step {i}\");\n")).collect::<String>();
        let before = format!("use crate::money::Amount;\n\n/// Adds up an order.\npub fn total(order: &Order) -> Amount {{\n    let price = order.lines.iter().map(|line| line.price * line.count).sum::<Amount>();\n    let tax = price * order.region.tax_rate();\n    price + tax\n}}\n\nfn steps() {{\n{}    done(\"ok\");\n}}\n", filler(1, 41));
        write(&repo, "src/orders/total.rs", &before);
        write(&repo, "web/cart.ts", "export function label(count: number) {\n  return `${count} items in your cart`;\n}\n");
        write(&repo, "tests/total.rs", "#[test]\nfn adds_tax() {\n    assert_eq!(total(&order()), 120);\n}\n");
        write(&repo, "Cargo.lock", "[[package]]\nname = \"shop\"\nversion = \"1.0.0\"\n");
        write(&repo, "logo.png", "\u{0}png");
        git(&repo, &["init", "-q"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "start"]);
        write(&repo, "src/orders/total.rs", &before.replace("sum::<Amount>();\n", "sum::<Amount>();\n    // Discounts come off before tax, the way the 2027 rules ask for, and never bring the price below zero: 折扣在计税之前扣除。\n    let price = (price - order.discount.unwrap_or_default()).max(Amount::ZERO);\n").replace("order.region.tax_rate()", "order.region.tax_rate_on(order.date)").replace("done(\"ok\")", "done(\"finished\")"));
        write(&repo, "web/cart.ts", "export function label(count: number) {\n  return count === 1 ? \"1 item in your cart\" : `${count} items in your cart`;\n}\n");
        write(&repo, "tests/total.rs", "#[test]\nfn adds_tax() {\n    assert_eq!(total(&order()), 121);\n}\n\n#[test]\nfn discount_never_goes_below_zero() {\n    assert_eq!(total(&order().discount(1_000)), 0);\n}\n");
        write(&repo, "Cargo.lock", "[[package]]\nname = \"shop\"\nversion = \"1.1.0\"\n");
        write(&repo, "logo.png", "\u{0}png2");
        write(&repo, "docs/notes.md", "# Discounts\n\nTaken off **before** tax. See `total`.\n");
        repo
    }

    struct Panel { cx: HeadlessAppContext, window: AnyWindowHandle, host: Host, runtime: Rc<ShellRuntime>, root: Entity<apollo_shell::ShellRoot>, menu: Vec<String>, menu_id: f64 }
    impl Panel {
        fn open(repo: &Path, light: bool, props: Value, width: f32, height: f32) -> Self { Self::of("changes", repo, light, props, width, height) }
        fn of(name: &str, repo: &Path, light: bool, props: Value, width: f32, height: f32) -> Self {
            let mods = repo.parent().unwrap().join("app");
            let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_platform(true).text_system(), Arc::new(apollo_shell::AppAssets::new(mods.clone())), || {
                // Only pictures need the GPU, which a build machine can lack.
                if std::env::var_os("CHANGES_LOOK").is_some() { gpui_platform::current_headless_renderer() } else { Ok(None) }
            });
            cx.update(apollo_shell::init);
            // As the app does (`mods::apply_theme`), for what the panel does not color itself.
            cx.update(|cx| {
                let colors = theme(light);
                let color = |name: &str| Hsla::from(Rgba::try_from(colors[name].as_str().unwrap()).unwrap());
                let theme = gpui_base::Theme::global_mut(cx);
                theme.appearance = if light { gpui_base::ThemeAppearance::Light } else { gpui_base::ThemeAppearance::Dark };
                let tokens = &mut theme.tokens.colors;
                (tokens.background, tokens.foreground, tokens.muted_foreground) = (color("background"), color("foreground"), color("muted"));
                (tokens.border, tokens.selection, tokens.muted) = (color("border"), color("selection"), color("raised"));
            });
            cx.update(|cx| cx.text_system().add_fonts(["Geist.ttf", "JetBrainsMono-Variable.ttf"].map(|name| std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("assets/fonts").join(name)).unwrap().into()).to_vec())).unwrap();
            let (module, host) = apollo(repo, light, props);
            apollo_shell::policy::set_default(Policy::new().with_capabilities(apollo_shell::Capabilities::new().clipboard_write(true)).with_host_module(module).unwrap());
            let runtime = ShellRuntime::new_isolated().unwrap();
            let mut shown = None;
            let window = cx.open_window(size(px(width), px(height)), |window, cx| {
                let root = runtime.try_load(mods.join("mods").join(name), window, cx).unwrap();
                shown = Some(root.clone());
                cx.new(|_| Rooted(root, light))
            }).unwrap().into();
            let mut panel = Self { cx, window, host, runtime, root: shown.unwrap(), menu: Vec::new(), menu_id: 0. };
            panel.settle();
            panel
        }
        fn draw(&mut self) -> Duration {
            let at = Instant::now();
            self.cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
            at.elapsed()
        }
        fn settle(&mut self) {
            for _ in 0..60 {
                self.cx.advance_clock(Duration::from_millis(25));
                self.cx.run_until_parked();
                self.cx.update_window(self.window, |_, window, cx| window.simulate_next_frame(cx)).unwrap();
                self.draw();
            }
        }
        fn send(&mut self, event: impl InputEvent) {
            let input = event.to_platform_input();
            self.cx.update_window(self.window, |_, window, cx| { window.dispatch_event(input, cx); }).unwrap();
            self.cx.run_until_parked();
            self.draw();
        }
        fn press(&mut self, x: f32, y: f32, to: Option<(f32, f32)>) {
            let (position, end) = (point(px(x), px(y)), to.map_or(point(px(x), px(y)), |(x, y)| point(px(x), px(y))));
            self.send(MouseMoveEvent { position, ..Default::default() });
            self.send(MouseDownEvent { position, button: MouseButton::Left, click_count: 1, ..Default::default() });
            if to.is_some() { self.send(MouseMoveEvent { position: end, pressed_button: Some(MouseButton::Left), ..Default::default() }); }
            self.send(MouseUpEvent { position: end, button: MouseButton::Left, click_count: 1, ..Default::default() });
            self.settle();
        }
        /// Another folder is in front: the app has the panels that read it draw again.
        fn go(&mut self, folder: &Path) {
            *self.host.cwd.borrow_mut() = folder.to_str().unwrap().into();
            let (runtime, root) = (self.runtime.clone(), self.root.clone());
            self.cx.update(|cx| runtime.refresh(&root, cx)).unwrap();
            self.settle();
        }
        fn keys(&mut self, keys: &'static str) {
            for key in keys.split(' ') {
                let key = Keystroke::parse(key).unwrap().with_simulated_ime();
                self.cx.update_window(self.window, |_, window, cx| { window.dispatch_keystroke(key, cx); }).unwrap();
                self.cx.run_until_parked();
                self.draw();
            }
            self.settle();
        }
        /// Scrolls, and says how long that took to show.
        fn wheel(&mut self, y: f32) -> Duration {
            let input = ScrollWheelEvent { position: point(px(350.), px(300.)), delta: ScrollDelta::Pixels(point(px(0.), px(y))), ..Default::default() }.to_platform_input();
            // The scroll may already be drawn when the event returns, so time both.
            let at = Instant::now();
            self.cx.update_window(self.window, |_, window, cx| { window.dispatch_event(input, cx); }).unwrap();
            self.draw();
            at.elapsed()
        }
        fn picture(&mut self, name: &str) {
            let Ok(dir) = std::env::var("CHANGES_LOOK") else { return };
            self.draw();
            let image = self.cx.update_window(self.window, |_, window, _| window.render_to_image().unwrap()).unwrap();
            image.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
        fn tell(&mut self, command: &str) { self.host.commands.try_send(command.into()).unwrap(); self.settle(); }
        fn pick(&mut self, label: &str) { let i = self.menu.iter().position(|l| l == label).unwrap_or_else(|| panic!("{label} is not in {:?}", self.menu)); self.tell(&format!("pick-{}-{i}", self.menu_id)); }
        /// Right-click a row, and draw the menu it opens.
        fn right(&mut self, x: f32, y: f32, name: &str) {
            let position = point(px(x), px(y));
            self.send(MouseMoveEvent { position, ..Default::default() });
            self.send(MouseDownEvent { position, button: MouseButton::Right, click_count: 1, ..Default::default() });
            self.settle();
            let spec = self.host.opened.borrow_mut().pop().expect("a menu opens");
            self.menu = spec["props"]["menu"].as_array().unwrap().iter().map(|l| l.as_str().unwrap().to_owned()).collect();
            self.menu_id = spec["props"]["id"].as_f64().unwrap();
            let before = self.host.props.replace(spec["props"].clone());
            let mods = std::env::temp_dir().canonicalize().unwrap().join(format!("apollo-changes-look-{}/app/mods/changes", std::process::id()));
            let (runtime, height) = (self.runtime.clone(), spec["height"].as_f64().unwrap() as f32);
            let menu: AnyWindowHandle = self.cx.open_window(size(px(270.), px(height)), |window, cx| { let root = runtime.try_load(mods, window, cx).unwrap(); cx.new(|_| Rooted(root, false)) }).unwrap().into();
            self.host.props.replace(before);
            self.cx.run_until_parked();
            self.cx.update_window(menu, |_, window, cx| window.draw(cx).clear(cx)).unwrap();
            if let Ok(dir) = std::env::var("CHANGES_LOOK") {
                let image = self.cx.update_window(menu, |_, window, _| window.render_to_image().unwrap()).unwrap();
                image.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
            }
            self.cx.update_window(menu, |_, window, _| window.remove_window()).unwrap();
        }
        /// Clicks a worktree in the open list, by the keys: they go through it from the one that is shown.
        fn pick_tree(&mut self, name: &str) {
            let tree = self.tree();
            assert!(tree.contains("worktree-list") && tree.contains(name), "{name}: {tree}");
            for step in ["up", "up", "up", "up", "up"] { self.keys(step); }
            let at = self.rows().iter().position(|row| row == name).unwrap_or_else(|| panic!("{name} is not in {:?}", self.rows()));
            for _ in 0..at { self.keys("down"); }
            self.keys("enter");
        }
        /// The branches in the open list, in its order.
        fn rows(&mut self) -> Vec<String> {
            let tree = self.tree();
            let list = &tree[tree.find("worktree-list").unwrap()..];
            let mut found: Vec<_> = ["main", "cart-discount", "login-redirect"].iter().filter_map(|name| Some((list.find(&format!("\"{name}\""))?, (*name).to_owned()))).collect();
            found.sort();
            found.into_iter().map(|(_, name)| name).collect()
        }
        /// What the page says outside its scroll.
        fn says(&mut self, texts: &[&str]) {
            let tree = self.tree();
            for text in texts { assert!(tree.contains(text), "{text}: {tree}"); }
        }
        fn tree(&mut self) -> String {
            let root = self.root.clone();
            self.cx.update(|cx| { let view: Entity<apollo_shell::ScriptView> = root.read(cx).content().clone().downcast().unwrap(); view.read(cx).snapshot().unwrap().debug_tree() })
        }
        /// The left/right bar has its place under the code.
        fn has_bar(&mut self) -> bool { self.tree().contains(".pb[Number(14.0)]") }
        /// The code between two points of a row: what a drag there selects.
        fn code(&mut self, y: f32, from: f32, to: f32) -> String {
            self.press(from, y, Some((to, y)));
            self.cx.update_window(self.window, |_, window, cx| gpui_base::TextSelection::selected_text(window, cx)).unwrap()
        }
        /// The start of one row's code in each half.
        fn halves(&mut self, y: f32) -> [String; 2] { [283., 814.].map(|x| self.code(y, x, x + 110.)) }
        fn review(&self) -> Value { self.host.shared.borrow().iter().find(|(key, _)| key.starts_with("changes.review")).map(|(_, v)| v.clone()).unwrap_or(Value::Null) }
    }

    /// A clean checkout, two worktrees where somebody works, and an old one.
    fn with_worktrees(dir: &Path) -> PathBuf {
        let repo = dir.join("storefront");
        write(&repo, "src/lib/price.ts", "export type Item = { price: number; qty: number };\nexport const total = (items: Item[]) => items.reduce((s, i) => s + i.price * i.qty, 0);\n");
        write(&repo, "src/routes/cart.ts", "export const cart = () => [];\n");
        write(&repo, "tests/cart.test.ts", "test(\"cart\", () => {});\n");
        git(&repo, &["init", "-q", "-b", "main"]);
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "start"]);
        let tree = |name: &str| { let path = dir.join("worktrees").join(name); git(&repo, &["worktree", "add", "-q", "-b", name, path.to_str().unwrap()]); path };
        let cart = tree("cart-discount");
        write(&cart, "src/lib/price.ts", "export type Item = { price: number; qty: number };\n\n/** Total in cents, with an optional discount between 0 and 1. */\nexport const total = (items: Item[], discount = 0) => {\n  const sum = items.reduce((s, i) => s + i.price * i.qty, 0);\n  return Math.round(sum * (1 - discount));\n};\n");
        write(&cart, "tests/discount.test.ts", "test(\"discount\", () => {});\n");
        let login = tree("login-redirect");
        write(&login, "src/routes/login.ts", "export const login = () => \"/\";\n");
        git(&login, &["add", "-A"]);
        git(&login, &["commit", "-qm", "login"]);
        let old = tree("search-spike");
        write(&old, "spike.ts", "x\n");
        git(&old, &["add", "-A"]);
        git(&old, &["-c", "core.hooksPath=/dev/null", "commit", "-qm", "spike", "--date", "2025-01-01T00:00:00Z"]);
        // Its time is the one of the commit, not of the author.
        let out = Command::new("git").current_dir(&old).args(["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", "commit", "-q", "--amend", "--no-edit"]).env("GIT_COMMITTER_DATE", "2025-01-01T00:00:00Z").output().unwrap();
        assert!(out.status.success());
        repo
    }

    /// The row that says which worktree is shown, in both panels.
    fn worktrees(dir: &Path) {
        let repo = with_worktrees(dir);
        for (name, width, light) in [("worktrees-wide", 900., false), ("worktrees-narrow", 300., false), ("worktrees-light", 420., true)] {
            let mut panel = Panel::open(&repo, light, json!({"bare":true}), width, 620.);
            // Two have work, so none is guessed.
            panel.says(&["main", if width >= 420. { "2 more with work" } else { "2 more" }, "No changes", "There is work in cart-discount and login-redirect."]);
            panel.picture(&format!("{name}-first"));
            panel.press(50., 53., None);
            panel.says(&["2 files", "1 commit", "Older, without work"]);
            panel.picture(&format!("{name}-open"));
            // Main, then the one with the newest commit, then the other: each line is 45 high.
            panel.pick_tree("cart-discount");
            assert!(!panel.tree().contains("worktree-list"));
            panel.says(if width >= 720. { &["cart-discount", "price.ts", "discount.test.ts"] } else { &["cart-discount", "changes-diff"] });
            assert_eq!(panel.tree().contains("Commit all to cart-discount"), width >= 520.);
            // A press on the list is none on the code below it.
            panel.press(50., 53., None);
            panel.picture(&format!("{name}-cart"));
            panel.keys("escape");
            assert!(!panel.tree().contains("comment-words"));
            // The agent is in the main checkout: it hears which folder is meant.
            panel.keys("n c w h y ? enter cmd-enter");
            let told = panel.host.pasted.borrow().last().cloned().unwrap_or_default();
            assert!(told.starts_with(&format!("Please address this review comment on the changes in the worktree {} (branch cart-discount). The files are in that folder:", dir.join("worktrees/cart-discount").display())), "{told:?}");
        }
        // What is written for one stays with it, and goes to no other.
        let mut panel = Panel::open(&repo, false, json!({"bare":true}), 900., 620.);
        panel.press(50., 53., None);
        panel.pick_tree("cart-discount");
        panel.press(300., 565., None);
        panel.keys("h a l f");
        panel.press(50., 53., None);
        panel.pick_tree("login-redirect");
        panel.says(&["login-redirect", "login.ts"]);
        panel.press(50., 53., None);
        panel.pick_tree("cart-discount");
        panel.press(300., 565., None);
        panel.keys("enter");
        let said = |of: &str| String::from_utf8(Command::new("git").current_dir(&repo).args(["log", "-1", "--format=%s", of]).output().unwrap().stdout).unwrap();
        assert_eq!(["cart-discount", "main", "login-redirect"].map(|of| said(of).trim().to_owned()), ["half", "start", "login"]);
        write(&dir.join("worktrees/cart-discount"), "src/more.ts", "x\n");
        write(&dir.join("worktrees/cart-discount"), "src/again.ts", "x\n");
        drop(panel);
        // Taken away while it is shown.
        let mut panel = Panel::open(&repo, false, json!({"bare":true}), 420., 620.);
        panel.press(50., 53., None);
        panel.pick_tree("login-redirect");
        panel.says(&["login-redirect", "changes-diff"]);
        git(&repo, &["worktree", "remove", "--force", dir.join("worktrees/login-redirect").to_str().unwrap()]);
        panel.press(50., 53., None);
        panel.settle();
        panel.says(&["login-redirect was removed. This is main."]);
        panel.keys("escape");
        panel.picture("worktrees-removed");
        drop(panel);
        // One inside the repository's folder is no change of that.
        git(&repo, &["worktree", "add", "-q", "-b", "inside", repo.join("trees/inside").to_str().unwrap()]);
        let mut panel = Panel::open(&repo, false, json!({"bare":true}), 420., 620.);
        panel.press(50., 53., None);
        panel.press(60., 97., None);
        panel.says(&["main", "No changes", "There is work in cart-discount."]);
        drop(panel);
        git(&repo, &["worktree", "remove", "--force", repo.join("trees/inside").to_str().unwrap()]);
        // Files: the only one with work by now.
        for (name, width) in [("worktrees-files", 300.), ("worktrees-files-narrow", 200.)] {
            let mut panel = Panel::of("files", &repo, false, json!({"bare":true}), width, 620.);
            panel.says(&["cart-discount", "src", "tests"]);
            panel.picture(name);
            panel.press(50., 49., None);
            panel.picture(&format!("{name}-open"));
            // The keyboard stays in the terminal here, so with the mouse: main is the first.
            panel.press(60., 93., None);
            panel.says(&["main", "1 more"]);
            assert!(!panel.tree().contains("worktree-list"));
        }
    }

    pub fn main() {
        let dir = std::env::temp_dir().join(format!("apollo-changes-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        // A copy: loading a mod writes its type files beside it.
        for name in ["changes", "files", "workspace-chrome"] {
            let (from, to) = (Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/mods").join(name), dir.join("app/mods").join(name));
            std::fs::create_dir_all(&to).unwrap();
            for file in std::fs::read_dir(from).unwrap().flatten() { std::fs::copy(file.path(), to.join(file.file_name())).unwrap(); }
        }
        worktrees(&dir);
        let repo = reviewed(&dir);

        for (name, light, width) in [("side-dark", false, 360.), ("side-light", true, 360.), ("narrow", false, 184.), ("narrow-light", true, 184.)] {
            let mut panel = Panel::open(&repo, light, json!({"bare":true}), width, 760.);
            panel.picture(name);
        }

        // Click a line, write, add; drag to select without opening the box; give to the agent.
        let mut panel = Panel::open(&repo, false, json!({"bare":true}), 360., 760.);
        panel.press(160., 190., None);
        panel.keys("w h y ?");
        panel.picture("writing");
        panel.keys("shift-enter o k enter");
        let comments = panel.review()["comments"].clone();
        assert_eq!(comments.as_array().map(Vec::len), Some(1), "one comment is saved: {comments}");
        assert_eq!(comments[0]["body"], "why?\nok");
        // Copied code keeps its indentation. (The clipboard here is the test's own.)
        panel.press(43., 340., Some((130., 340.)));
        panel.cx.update_window(panel.window, |_, window, cx| { let copy = cx.build_action("shell_root::Copy", None).unwrap(); window.dispatch_action(copy, cx); }).unwrap();
        panel.settle();
        let copied = panel.cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap_or_default();
        let selected = panel.cx.update_window(panel.window, |_, window, cx| gpui_base::TextSelection::selected_text(window, cx)).unwrap();
        assert!(copied.starts_with("    let"), "{copied:?} {selected:?}");
        panel.press(75., 334., Some((250., 410.)));
        let selected = panel.cx.update_window(panel.window, |_, window, cx| gpui_base::TextSelection::selected_text(window, cx)).unwrap();
        assert!(selected.contains("region.tax_rate();\n    // Discounts"), "a drag selects code across lines, without numbers or signs: {selected:?}");
        assert_eq!(panel.review()["comments"].as_array().unwrap().len(), 1);
        panel.picture("commented");
        // The menu copies all that is selected, in reading order.
        panel.right(150., 372., "menu-selection");
        panel.pick("Copy");
        let copied = panel.cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).unwrap_or_default();
        assert_eq!(copied, selected);
        panel.keys("cmd-enter");
        assert_eq!(panel.host.pasted.borrow().len(), 1, "given once: {:?}", panel.host.runs.borrow());
        assert!(panel.host.pasted.borrow()[0].contains("> ") && panel.host.pasted.borrow()[0].ends_with("why?\nok"));
        assert_eq!(panel.review()["comments"][0]["given"]["to"], "Fix the totals");
        panel.picture("given");
        panel.keys("v");
        assert_eq!(panel.review()["viewed"].as_object().unwrap().len(), 1);
        panel.picture("viewed");
        panel.keys("w");
        panel.picture("unwrapped");
        panel.send(ScrollWheelEvent { position: point(px(150.), px(300.)), delta: ScrollDelta::Pixels(point(px(-120.), px(0.))), ..Default::default() });
        panel.settle();
        panel.picture("sideways");
        // The tick box of a file works there too, scrolled sideways or not.
        panel.press(316., 112., None);
        assert_eq!(panel.review()["viewed"].as_object().unwrap().len(), 2, "{}", panel.review());
        drop(panel);

        // The agent edits the file being read: the line at the top stays there, and the file is not viewed any more.
        let mut panel = Panel::open(&repo, false, json!({"bare":true}), 360., 400.);
        panel.press(160., 125., None); // Line 3; the panel has the keyboard now.
        panel.keys("escape");
        panel.wheel(-120.);
        let top = |panel: &mut Panel| { panel.keys("c"); panel.keys("x enter"); panel.review()["comments"].as_array().unwrap().last().unwrap().clone() };
        let before = top(&mut panel);
        let total = std::fs::read_to_string(repo.join("src/orders/total.rs")).unwrap();
        write(&repo, "src/orders/total.rs", &total.replace("use crate::money::Amount;\n", "use crate::money::Amount;\nuse crate::rules;\nuse crate::dates;\n"));
        panel.host.edited.try_send(()).unwrap();
        panel.settle();
        panel.keys("c");
        panel.keys("y enter");
        let comments = panel.review()["comments"].clone();
        assert_eq!(comments[1]["text"], before["text"], "the same line has the cursor: {comments}");
        assert_eq!(comments[1]["line"].as_f64().unwrap(), before["line"].as_f64().unwrap() + 2., "two lines further down the file: {comments}");
        panel.picture("edited");
        write(&repo, "src/orders/total.rs", &total);
        // Half a comment is still there after a look at another folder, and at another repository.
        panel.keys("c h a l f");
        for folder in [repo.join("src"), dir.join("other")] {
            std::fs::create_dir_all(&folder).unwrap();
            if !folder.starts_with(&repo) { git(&folder, &["init", "-q"]); write(&folder, "src/orders/total.rs", "fn other() {}\n"); }
            panel.go(&folder);
        }
        panel.picture("other");
        panel.go(&repo);
        panel.wheel(-120.);
        panel.picture("draft");
        panel.press(160., 90., None); // The same line: its draft opens.
        panel.keys("enter");
        let comments = panel.review()["comments"].clone();
        assert!(comments.as_array().unwrap().iter().any(|c| c["body"] == "half"), "{comments}");
        assert_eq!(panel.host.shared.borrow().keys().filter(|key| key.starts_with("changes.review")).count(), 1, "nothing was written about the other repository");

        // Clicking the line being written on again keeps the words.
        panel.press(160., 90., None);
        panel.keys("k e e p");
        panel.press(160., 90., None);
        panel.picture("again");
        panel.keys("! enter");
        assert!(panel.review()["comments"].as_array().unwrap().iter().any(|c| c["body"] == "keep!"), "{}", panel.review());

        // Files, changes and rows by key: the cursor is on the line a comment then lands on.
        let last = |panel: &mut Panel| { panel.keys("c z enter"); let all = panel.review()["comments"].clone(); let c = all.as_array().unwrap().last().unwrap().clone(); (c["path"].as_str().unwrap().to_owned(), c["line"].as_f64().unwrap()) };
        panel.keys("shift-n n");
        assert_eq!(last(&mut panel), ("web/cart.ts".into(), 2.));
        panel.keys("n down down");
        assert_eq!(last(&mut panel), ("tests/total.rs".into(), 4.));
        panel.keys("p p up");
        assert_eq!(last(&mut panel), ("web/cart.ts".into(), 1.));
        panel.keys("ctrl-enter");
        assert_eq!(panel.host.pasted.borrow().len(), 1, "Ctrl+Enter gives them all");

        // Marks and given comments go when the files are committed as they were given.
        panel.keys("shift-p v");
        assert!(!panel.review()["viewed"].as_object().unwrap().is_empty());
        git(&repo, &["add", "-A"]);
        git(&repo, &["commit", "-qm", "all"]);
        panel.host.edited.try_send(()).unwrap();
        panel.settle();
        assert_eq!((&panel.review()["viewed"], &panel.review()["comments"]), (&json!({}), &json!([])), "{}", panel.review());
        git(&repo, &["reset", "-q", "HEAD~1"]);
        panel.host.edited.try_send(()).unwrap();
        panel.settle();
        // Esc goes back to the terminal.
        panel.keys("escape");
        assert_eq!(*panel.host.runs.borrow().last().unwrap(), json!(["pane.focus", {"terminal": "t1"}]));
        drop(panel);

        for (name, light) in [("wide-dark", false), ("wide-light", true)] {
            let mut panel = Panel::open(&repo, light, json!({"wide": true}), 1300., 800.);
            panel.picture(name);
        }

        // The README's picture (assets/screenshots/changes.png).
        let mut panel = Panel::open(&repo, false, json!({"wide": true}), 800., 442.);
        panel.press(400., 212., None);
        panel.keys("R o u n d space t o space c e n t s space h e r e , space n o t space i n space t h e space c a r t . enter");
        assert_eq!(panel.review()["comments"][0]["text"], "let tax = price * order.region.tax_rate();");
        panel.picture("readme");

        // The page: its menu, undo, find, both sides, what is new, and the way back.
        let mut panel = Panel::open(&repo, false, json!({"wide": true}), 1300., 800.);
        panel.right(700., 268., "menu-line");
        panel.pick("Comment");
        panel.keys("w h y enter");
        assert_eq!(panel.review()["comments"][0]["line"], 9., "{}", panel.review());
        // Undo one change from the menu of its line, and put it back.
        let total = repo.join("src/orders/total.rs");
        let text = std::fs::read_to_string(&total).unwrap();
        panel.right(700., 231., "menu-change");
        panel.pick("Undo this change…");
        panel.picture("asking");
        panel.press(48., 768., None);
        assert!(!std::fs::read_to_string(&total).unwrap().contains("Discounts come off"), "the change is undone");
        panel.picture("undone");
        panel.press(1197., 740., None);
        assert_eq!(std::fs::read_to_string(&total).unwrap(), text, "and put back as it was");
        panel.right(700., 84., "menu-file");
        // Find, in files that are folded too, and both sides beside each other.
        panel.keys("/ c a r t");
        panel.picture("find");
        panel.keys("enter escape c x enter");
        let found = panel.review()["comments"].as_array().unwrap().last().unwrap().clone();
        assert_eq!((&found["path"], &found["line"], &found["side"]), (&json!("web/cart.ts"), &json!(2.), &json!("n")), "Find leaves the cursor on what it found");
        panel.keys("s");
        assert_eq!(panel.host.shared.borrow().get("changes.split"), Some(&json!(true)));
        panel.picture("split");
        // Unwrapped, both sides move sideways together, and its button is there too.
        assert!(!panel.has_bar(), "wrapped lines need none");
        panel.keys("w");
        panel.says(&["\"Wrap\""]);
        assert!(panel.has_bar(), "a line is wider than its half");
        panel.picture("split-unwrapped");
        let still = panel.halves(202.); // An unchanged line, the same on both sides.
        assert_eq!(still, ["export functio"; 2].map(String::from));
        panel.send(ScrollWheelEvent { position: point(px(700.), px(300.)), delta: ScrollDelta::Pixels(point(px(-160.), px(0.))), ..Default::default() });
        panel.settle();
        panel.picture("split-sideways");
        let moved = panel.halves(202.);
        assert!(moved[0].len() > 5 && moved[0] != still[0], "the code moved: {moved:?}");
        assert_eq!(moved[0], moved[1], "and by the same on both sides");
        panel.keys("w s");
        assert_eq!(panel.host.shared.borrow().get("changes.split"), Some(&json!(false)));
        // The agent answers: what it did since is there by itself.
        panel.keys("cmd-enter");
        std::fs::write(&total, text.replace("price + tax\n", "(price + tax).round()\n")).unwrap();
        git(&repo, &["checkout", "-qb", "work"]);
        panel.tell("open");
        panel.picture("new");
        panel.says(&["New since", "0/1 viewed", "Uncommitted"]);
        git(&repo, &["commit", "-qam", "agent"]);
        panel.tell("open");
        panel.picture("new-committed");
        panel.says(&["New since", "0/1 viewed", "Whole branch"]);

        // Lines that fit have no bar, and one of wide characters is as wide as it is drawn. Find goes to the end of it.
        let short = dir.join("short");
        write(&short, "a.txt", "one\n");
        git(&short, &["init", "-q"]);
        git(&short, &["add", "-A"]);
        git(&short, &["commit", "-qm", "start"]);
        // Combining marks take no room of their own: this one fits even beside its old line.
        for (text, bar) in [("two words\n".to_owned(), false), (format!("{}\n", "e\u{301}".repeat(50)), false), (format!("{}end\n", "字".repeat(6000)), true)] {
            write(&short, "a.txt", &text);
            let mut panel = Panel::open(&short, false, json!({"wide": true}), 1300., 800.);
            panel.press(700., 300., None);
            if bar { panel.keys("escape"); } // The click was on the wrapped line: no comment.
            panel.keys("w");
            for split in [false, true] {
                if split { panel.keys("s"); }
                assert_eq!(panel.has_bar(), bar, "{bar} {split}");
                if !bar { continue; }
                panel.picture(&format!("find-far-{split}"));
                panel.keys("/ e n d enter");
                panel.settle();
                panel.picture(&format!("found-far-{split}"));
                let found = panel.code(if split { 149. } else { 168. }, 1235., 1296.); // Its row: beside the old one, or under it.
                assert!(found.starts_with('字') && found.ends_with("end"), "Find shows what it found: {found:?}");
                panel.keys("escape");
            }
        }

        // Lines that only look long, by their symbols or how they are stored, don't hide the one that is.
        for symbol in ["©", "𝔸"] {
            write(&short, "a.txt", &format!("{}{}\n", (0..9).map(|i| format!("{}{i}\n", symbol.repeat(45))).collect::<String>(), "x".repeat(80)));
            let mut panel = Panel::open(&short, false, json!({"wide": true}), 1300., 800.);
            panel.press(700., 600., None);
            panel.keys("w s");
            assert!(panel.has_bar(), "{symbol}");
        }

        // A long diff: every line changed, half of them wrapping.
        let long = dir.join("long");
        let text = |word: &str| (0..2600).map(|i| format!("    let {word}_{i} = compute_the_thing(first_argument, \"text {i}\"{});\n", ", another_value".repeat(i % 5))).collect::<String>();
        write(&long, "src/big.rs", &text("before"));
        git(&long, &["init", "-q"]);
        git(&long, &["add", "-A"]);
        git(&long, &["commit", "-qm", "start"]);
        write(&long, "src/big.rs", &text("after"));
        for (name, props, width) in [("side", json!({"bare":true}), 360.), ("wide", json!({"wide": true}), 1300.), ("split", json!({"wide": true}), 1300.)] {
            let opening = Instant::now();
            let mut panel = Panel::open(&long, false, props, width, 900.);
            let opening = opening.elapsed();
            panel.press(width * 0.6, 86., None); // Too big to start open: unfold it.
            if name == "split" { panel.keys("s"); }
            let mut times = Vec::new();
            for _ in 0..200 { times.push(panel.wheel(-190.)); }
            assert_eq!(panel.review(), Value::Null);
            panel.picture(&format!("long-{name}"));
            times.sort();
            let (median, slow) = (times[100], times[190]);
            eprintln!("changes panel, 5,200 lines, {name}: opened in {opening:?}, a frame takes {median:?}, 1 in 20 over {slow:?}");
            if !cfg!(debug_assertions) { assert!(slow < Duration::from_millis(16), "{name}: {slow:?}"); }
        }
        std::fs::remove_dir_all(dir).unwrap();
    }
}
