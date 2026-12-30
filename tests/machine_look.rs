//! Draws Add a machine with real fonts, without a window, and clicks through setting up a machine
//! against a stand-in for `apc`. `MACHINE_LOOK=<folder>` keeps the pictures. macOS only: the other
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
    use std::{cell::RefCell, path::{Path, PathBuf}, process::Command, rc::Rc, sync::Arc, time::Duration};

    /// A dialog as the app frames it (`render_overlays`).
    struct Dialog(Entity<apollo_shell::ShellRoot>, Value);
    impl Render for Dialog {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let color = |name: &str| Rgba::try_from(self.1[name].as_str().unwrap()).unwrap();
            div().size_full().bg(color("background")).child(div().absolute().inset_0().bg(hsla(0., 0., 0., 0.35)).flex().items_center().justify_center()
                .child(div().w(px(620.)).max_w_full().max_h(relative(0.85)).flex().overflow_hidden().bg(color("popover")).border_1().border_color(color("border")).rounded(px(8.)).shadow_lg().child(div().flex_1().w_full().min_w(px(0.)).child(self.0.clone()))))
        }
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
            json!({"background":"#ffffff","surface":"#f6f8fa","popover":"#ffffff","raised":"#f1f3f5","hover":"#e8eaed","selected":"#dfe3e8","border":"#d0d7de","input":"#d0d7de","foreground":"#1f2328","muted":"#59636e","dim":"#818b98","accent":"#0969da","accent_foreground":"#ffffff","solid":"#1f2328","solid_foreground":"#ffffff","blocked":"#9a6700","working":"#0969da","selection":"#b6d7ff"})
        } else {
            json!({"background":"#141617","surface":"#1d2021","popover":"#1d2021","raised":"#1c1f20","hover":"#32302f","selected":"#3c3836","border":"#3c3836","input":"#504945","foreground":"#cfbc97","muted":"#d5c4a1","dim":"#928374","accent":"#fabd2f","accent_foreground":"#141617","solid":"#fabd2f","solid_foreground":"#141617","blocked":"#fb4934","working":"#fabd2f","selection":"#3c3836"})
        };
        let ansi: [&str; 8] = if light { ["#24292f","#cf222e","#116329","#4d2d00","#0969da","#8250df","#1b7c83","#6e7781"] } else { ["#1d2021","#fb4934","#b8bb26","#fabd2f","#83a598","#d3869b","#8ec07c","#d5c4a1"] };
        for (i, color) in ansi.iter().enumerate() { colors[format!("ansi{i}")] = json!(color); }
        colors
    }

    /// Stands in for apollo-core and its hidden terminal, with what OpenSSH and `apc` really print.
    #[derive(Default)]
    struct Fake { missing: bool, asks: bool, at: usize, exit: Option<i32>, installing: bool, added: bool, sent: Vec<String>, runs: Vec<Value> }
    const TRUST: &str = "The authenticity of host 'lisbon (10.0.0.12)' can't be established.\nED25519 key fingerprint is: SHA256:3Fq9vXc1mQ0y7TzK4uJd8RhWnB2sLeGpA6iVoYxNtCk\nThis key is not known by any other names.\nAre you sure you want to continue connecting (yes/no/[fingerprint])?";
    impl Fake {
        fn screen(&self) -> String {
            let password = "sam@lisbon's password:";
            let trusted = format!("{TRUST} yes\nWarning: Permanently added 'lisbon' (ED25519) to the list of known hosts.\n{password}");
            match (self.installing, self.at) {
                (true, _) => "{\"name\":\"lisbon\"}".into(),
                (_, 0) => TRUST.into(),
                (_, 1) => trusted,
                (_, 2) => format!("{trusted}\nPermission denied, please try again.\n{password}"),
                _ => format!("{trusted}\nPermission denied, please try again.\n{password}\njapan has no apc. Copy this apc (0.1.0) there? [Y/n]"),
            }
        }
        fn answer(&mut self, program: &str, args: &[&str]) -> (i32, String) {
            let fails = |kind: &str, message: &str| (1, json!({"error":{"kind":kind,"message":message}}).to_string());
            match (program, args) {
                ("ssh", _) => (0, "OpenSSH_10.5p1".into()),
                ("sh", _) => (0, if matches!(self.at, 1 | 2) { "lflags: icanon -echo echoe" } else { "lflags: icanon echo echoe" }.into()),
                (_, ["--version"]) => (0, "apollo-core 0.1.0".into()),
                (_, ["machine", "ls", ..]) => (0, json!({"machines": if self.added { json!([{"name":"lisbon","target":"sam@lisbon","state":"connected"}]) } else { json!([]) }}).to_string()),
                (_, ["machine", "add", ..]) if self.asks => fails("unreachable", "cannot reach sam@lisbon: Host key verification failed."),
                (_, ["machine", "add", ..]) if self.missing => fails("apc_missing", "apc is not installed"),
                (_, ["machine", "add", ..]) => fails("unreachable", "ssh: connect to host lisbon port 22: Operation timed out"),
                (_, ["run", rest @ ..]) => {
                    self.runs.push(json!(rest));
                    (self.installing, self.at, self.exit) = (rest.contains(&"--install"), 0, None);
                    (0, json!({"address":"t9"}).to_string())
                }
                (_, ["get", ..]) => (0, json!({"state": if self.exit.is_some() { "finished" } else { "live" }, "exit_code": self.exit, "pid": 7}).to_string()),
                (_, ["read", ..]) => (0, json!({"text": self.screen()}).to_string()),
                _ => (0, "{}".into()),
            }
        }
        fn type_in(&mut self, text: &str) {
            self.sent.push(text.into());
            match text { "n" => self.exit = Some(1), "wrong" => self.at = 2, _ => self.at += if self.at == 1 { 2 } else { 1 } }
        }
    }
    /// `MACHINE_APC=<program>` puts a real `apc` in its place, with the real `sh` and `ssh`.
    fn output(fake: &Rc<RefCell<Fake>>, program: &str, args: &[String]) -> HostValue {
        let (code, out) = if let Some(real) = std::env::var_os("MACHINE_APC") {
            let out = Command::new(if program == "apc" { real.as_os_str() } else { program.as_ref() }).args(args).stdin(std::process::Stdio::null()).output().unwrap();
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            return HostObject::new().field("code", f64::from(out.status.code().unwrap())).field("stdout", text(&out.stdout)).field("stderr", text(&out.stderr)).into();
        } else { fake.borrow_mut().answer(program, &args.iter().map(String::as_str).collect::<Vec<_>>()) };
        HostObject::new().field("code", f64::from(code)).field("stdout", out).field("stderr", String::new()).into()
    }
    fn strings(v: &HostValue) -> Vec<String> { v.as_array().unwrap().iter().map(|s| s.as_str().unwrap().to_owned()).collect() }

    type Calls = Rc<RefCell<Vec<Value>>>;
    fn apollo(home: &Path, fake: &Rc<RefCell<Fake>>, light: bool, props: Value, calls: Calls) -> HostModule {
        let mut module = HostModule::new("apollo");
        for (name, value) in [
            ("theme", theme(light)), ("props", props), ("shared", Value::Null), ("home", json!(home.to_str().unwrap())), ("terminals", json!([])),
            ("settings", json!({"font_size":13,"font_family":"JetBrains Mono","ui_font_family":"Geist","zoom":1})),
            ("window", json!({"active":true,"visible":true,"platform":"macos","buttons":false})),
        ] { module = module.function(name, move |_| Ok(to_host(&value))); }
        for name in ["run", "closeOverlay", "openOverlay", "setShared"] {
            let calls = calls.clone();
            module = module.function(name, move |a| { calls.borrow_mut().push(json!([name, from_host(a.value(0)?), a.get(1).map(from_host)])); Ok(if name == "openOverlay" { "o1".into() } else { HostValue::Null }) });
        }
        module = module.function("machineLabel", |a| Ok(a.string(0)?.into())).function("machines", |_| Ok(to_host(&json!([{"name":"lisbon","layout":"ready"}])))).function("machineRecords", |_| Ok(HostValue::Null));
        let (exec, apc, send) = (fake.clone(), fake.clone(), fake.clone());
        module
            .async_function("exec", move |a| Ok(std::future::ready(Ok(output(&exec, a.string(0)?, &strings(a.value(1)?))))))
            .async_function("apc", move |a| Ok(std::future::ready(Ok(output(&apc, "apc", &strings(a.value(0)?))))))
            .async_function("sendText", move |a| {
                if std::env::var_os("MACHINE_APC").is_some() { output(&send, "apc", &["send".into(), a.string(0)?.into(), a.string(1)?.into()]); }
                else { send.borrow_mut().type_in(a.string(1)?); }
                Ok(std::future::ready(Ok(HostValue::Null)))
            })
            .async_function("readTextFile", |a| Ok(std::future::ready(Ok(std::fs::read_to_string(a.string(0)?).map(HostValue::from).unwrap_or(HostValue::Null)))))
    }

    struct Panel { cx: HeadlessAppContext, window: AnyWindowHandle, root: Entity<apollo_shell::ShellRoot>, _runtime: Rc<ShellRuntime> }
    impl Panel {
        fn open(app: &Path, name: &str, module: HostModule, light: bool, (width, height): (f32, f32)) -> Self {
            let mut cx = HeadlessAppContext::with_platform(gpui_platform::current_platform(true).text_system(), Arc::new(apollo_shell::AppAssets::new(app.to_owned())), || {
                // Only pictures need the GPU, which a build machine can lack.
                if std::env::var_os("MACHINE_LOOK").is_some() { gpui_platform::current_headless_renderer() } else { Ok(None) }
            });
            cx.update(apollo_shell::init);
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
            apollo_shell::policy::set_default(Policy::new().with_capabilities(apollo_shell::Capabilities::new().clipboard_write(true)).with_host_module(module).unwrap());
            let runtime = ShellRuntime::new_isolated().unwrap();
            let mut shown = None;
            let window = cx.open_window(size(px(width), px(height)), |window, cx| {
                let root = runtime.try_load(app.join("mods").join(name), window, cx).unwrap();
                root.update(cx, |r, cx| r.set_fit_content(true, cx));
                shown = Some(root.clone());
                cx.new(|_| Dialog(root, theme(light)))
            }).unwrap().into();
            let mut panel = Self { cx, window, root: shown.unwrap(), _runtime: runtime };
            panel.settle(20);
            panel
        }
        fn draw(&mut self) { self.cx.update_window(self.window, |_, window, cx| window.draw(cx).clear(cx)).unwrap(); }
        /// Lets `frames` twentieths of a second pass.
        fn settle(&mut self, frames: usize) {
            for _ in 0..frames {
                self.cx.advance_clock(Duration::from_millis(50));
                self.cx.run_until_parked();
                self.cx.update_window(self.window, |_, window, cx| window.simulate_next_frame(cx)).unwrap();
                self.draw();
            }
        }
        fn keys(&mut self, keys: &'static str) {
            for key in keys.split(' ') {
                let key = Keystroke::parse(key).unwrap().with_simulated_ime();
                // A button acts on the release, as with a mouse.
                let up = KeyUpEvent { keystroke: key.clone() }.to_platform_input();
                self.cx.update_window(self.window, |_, window, cx| { window.dispatch_keystroke(key, cx); window.dispatch_event(up, cx); }).unwrap();
                self.cx.run_until_parked();
                self.draw();
            }
        }
        /// Until the dialog says `text`: a question counts once it stayed a second, in real time.
        fn until(&mut self, text: &str) {
            for _ in 0..400 {
                self.settle(4);
                if self.tree().contains(text) { return self.settle(4); }
                std::thread::sleep(Duration::from_millis(20));
            }
            panic!("never said {text:?}: {}", self.tree());
        }
        /// The guard against a key meant for the step before.
        fn rest(&mut self) { std::thread::sleep(Duration::from_millis(550)); self.settle(2); }
        fn picture(&mut self, name: &str) {
            let Ok(dir) = std::env::var("MACHINE_LOOK") else { return };
            self.draw();
            let image = self.cx.update_window(self.window, |_, window, _| window.render_to_image().unwrap()).unwrap();
            image.save(Path::new(&dir).join(format!("{name}.png"))).unwrap();
        }
        fn tree(&mut self) -> String {
            let root = self.root.clone();
            self.cx.update(|cx| { let view: Entity<apollo_shell::ScriptView> = root.read(cx).content().clone().downcast().unwrap(); view.read(cx).snapshot().unwrap().debug_tree() })
        }
    }

    /// A copy: loading a mod writes its type files beside it.
    fn staged(dir: &Path) -> PathBuf {
        let app = dir.join("app");
        for name in ["machine-add", "workspace-chrome"] {
            let (from, to) = (Path::new(env!("CARGO_MANIFEST_DIR")).join("defaults/mods").join(name), app.join("mods").join(name));
            std::fs::create_dir_all(&to).unwrap();
            for file in std::fs::read_dir(from).unwrap().flatten() { std::fs::copy(file.path(), to.join(file.file_name())).unwrap(); }
        }
        app
    }

    pub fn main() {
        let dir = std::env::temp_dir().join(format!("apollo-machine-look-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.canonicalize().unwrap();
        let app = staged(&dir);
        let ssh = dir.join(".ssh");
        std::fs::create_dir_all(&ssh).unwrap();
        std::fs::write(ssh.join("config"), "Host devbox\n  HostName 10.0.0.12\n  User sam\nHost build\n  HostName build.example.com\nHost gpu-lab\n").unwrap();
        let open = |fake: Fake, light: bool, size: (f32, f32), props: Value| {
            let (fake, calls) = (Rc::new(RefCell::new(fake)), Calls::default());
            (Panel::open(&app, "machine-add", apollo(&dir, &fake, light, props, calls.clone()), light, size), fake, calls)
        };
        let ssh_tab = || json!({"tab":"ssh","overlay":"add"});

        // By hand: a real `apc` whose host `devbox` is new, asks for the passphrase "open sesame", and has no apollo-core.
        if std::env::var_os("MACHINE_APC").is_some() {
            let (mut panel, _, _) = open(Fake::default(), false, (760., 620.), ssh_tab());
            for (says, keys) in [("From your ssh config", "s s h space d e v b o x enter"), ("First time connecting to devbox", "tab tab tab tab space"), ("Unlock your SSH key", "w r o n g enter"),
                ("That didn't work. Try again.", "o p e n space s e s a m e enter"), ("apollo-core isn't on devbox yet", "enter"), ("devbox is ready", "escape")] {
                panel.until(says);
                panel.rest();
                panel.picture(&format!("real-{}", says.split(' ').next().unwrap()));
                panel.keys(keys);
            }
            return std::fs::remove_dir_all(dir).unwrap();
        }

        // The common case: Add, then one Enter on Install.
        let (mut panel, fake, calls) = open(Fake { missing: true, ..Fake::default() }, false, (760., 620.), ssh_tab());
        panel.picture("list");
        panel.keys("s s h space s a m @ l i s b o n enter");
        panel.until("apollo-core isn't on lisbon yet");
        panel.picture("missing");
        assert!(panel.tree().contains("This puts version 0.1.0 in your home folder on lisbon. No administrator rights needed."), "{}", panel.tree());
        assert!(fake.borrow().runs.is_empty(), "nothing is installed before the person agrees");
        panel.rest();
        panel.keys("enter");
        panel.until("Installing apollo-core on lisbon");
        panel.picture("installing");
        assert!(fake.borrow().runs[0].as_array().unwrap().ends_with(&[json!("--install"), json!("--json"), json!("--"), json!("sam@lisbon")]), "{:?}", fake.borrow().runs);
        (fake.borrow_mut().exit, fake.borrow_mut().added) = (Some(0), true);
        panel.until("lisbon is ready");
        panel.picture("ready");
        panel.rest();
        panel.keys("enter");
        assert!(calls.borrow().contains(&json!(["run", "space.new", {"machine":"lisbon"}])), "{:?}", calls.borrow());

        // Every question: a new host, a wrong password, the right one.
        for light in [false, true] {
            let name = |step: &str| if light { format!("{step}-light") } else { step.to_owned() };
            let (mut panel, fake, _) = open(Fake { asks: true, ..Fake::default() }, light, (760., 620.), ssh_tab());
            panel.keys("s a m @ l i s b o n enter");
            panel.until("First time connecting to lisbon");
            panel.picture(&name("trust"));
            panel.rest();
            panel.keys("enter space");
            assert!(fake.borrow().sent.is_empty(), "Enter alone never trusts a machine");
            // Past Show terminal, Copy and Cancel.
            panel.keys("tab tab tab tab");
            panel.picture(&name("trust-focused"));
            panel.keys("space");
            panel.until("lisbon wants your password");
            assert_eq!(fake.borrow().sent, ["yes"]);
            panel.rest();
            panel.keys("enter");
            assert_eq!(fake.borrow().sent, ["yes"], "an empty answer is not sent");
            panel.keys("w r o n g");
            panel.picture(&name("password"));
            assert!(!panel.tree().contains("wrong"), "the answer is not in what is drawn: {}", panel.tree());
            panel.keys("enter");
            panel.until("That didn't work. Try again.");
            panel.picture(&name("again"));
            panel.rest();
            panel.keys("cmd-z enter");
            assert_eq!(fake.borrow().sent, ["yes", "wrong"], "undo does not bring an answer back");
            panel.keys("h u n t e r enter");
            panel.until("apollo-core isn't on lisbon yet");
            assert_eq!(fake.borrow().sent, ["yes", "wrong", "hunter", "n"], "apc's own offer is declined and asked in our words");
        }

        // From Settings, Machines: another name for a machine.
        for light in [false, true] {
            let (mut panel, _, calls) = open(Fake { added: true, ..Fake::default() }, light, (560., 420.), json!({"rename":"lisbon","target":"sam@lisbon","overlay":"add","from":"settings"}));
            panel.picture(if light { "rename-light" } else { "rename" });
            panel.keys("D e v space b o x");
            assert!(panel.tree().contains("Commands use dev-box."), "typing replaces the old name: {}", panel.tree());
            panel.picture(if light { "rename-typed-light" } else { "rename-typed" });
            panel.keys("enter");
            panel.settle(4);
            assert_eq!(calls.borrow_mut().remove(0), json!(["setShared", "machines.names", {"dev-box":"Dev box"}]), "shown as it was typed");
            assert_eq!(calls.borrow()[0][0], "closeOverlay");
            assert_eq!(calls.borrow()[1], json!(["run", "app.settings", {"section":"machines"}]), "back to the list of machines");
        }

        // Narrow, and what goes wrong.
        let (mut panel, _, calls) = open(Fake::default(), false, (460., 620.), ssh_tab());
        panel.keys("s a m @ l i s b o n enter");
        panel.until("lisbon does not answer");
        panel.picture("failed-460");
        panel.keys("escape");
        panel.settle(4);
        assert!(panel.tree().contains("From your ssh config"), "Esc goes back to the list: {}", panel.tree());
        assert!(!calls.borrow().iter().any(|c| c[0] == "closeOverlay"));
        std::fs::remove_dir_all(dir).unwrap();
    }
}
