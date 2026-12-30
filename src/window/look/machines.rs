//! Another machine, with a real apollo-core on both sides: a stand-in for ssh runs the lines on this
//! computer, in a home of its own.
use super::*;

struct There { home: PathBuf, core: PathBuf, env: Vec<(&'static str, String)> }

impl There {
    /// A machine with apollo-core in its home.
    fn new(root: &std::path::Path, name: &str) -> Self {
        let home = root.join(name);
        std::fs::create_dir_all(home.join("run")).unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(home.join("run"), std::os::unix::fs::PermissionsExt::from_mode(0o700)).unwrap();
        let core = install_there(&home);
        let at = |folder: &str| home.join(folder).to_str().unwrap().to_owned();
        let mut env = vec![
            ("HOME", at("")), ("XDG_RUNTIME_DIR", at("run")), ("XDG_STATE_HOME", at("state")), ("XDG_CONFIG_HOME", at("config")),
            ("APC_SESSION", format!("dev-{name}-{}", std::process::id())), ("PATH", "/usr/bin:/bin".into()), ("SHELL", "/bin/sh".into()),
        ];
        if cfg!(windows) {
            env.retain(|(name, _)| *name != "PATH");
            env.extend([("USERPROFILE", at("")), ("LOCALAPPDATA", at("AppData/Local")), ("APPDATA", at("AppData/Roaming"))]);
        }
        Self { home, core, env }
    }

    fn run(&self, args: &[&str]) -> std::process::Output {
        let mut command = std::process::Command::new(&self.core);
        // Nothing starts on Windows without the variables of the system.
        if cfg!(unix) { command.env_clear(); }
        command.args(args).envs(self.env.iter().cloned()).output().unwrap()
    }

    fn apc(&self, args: &[&str]) -> Value {
        let out = self.run(args);
        serde_json::from_slice(&out.stdout).unwrap_or_else(|_| panic!("{args:?}: {out:?}"))
    }
}

impl Drop for There {
    fn drop(&mut self) {
        self.run(&["server", "stop"]);
    }
}

/// `$APC_SSH`: `sam@<name>` is the machine of that name. Every call is a line in `dials`.
fn ssh(root: &std::path::Path, machines: &[(&str, &There)]) {
    let clear = if cfg!(windows) { "" } else { "-i " };
    let hosts: String = machines.iter().map(|(name, machine)| {
        let env: String = machine.env.iter().map(|(key, value)| format!("{key}='{value}' ")).collect();
        format!("*{name}) {} {clear}{env}sh -c \"$*\";;\n", there(&machine.home))
    }).collect();
    let script = script_program(&root.join("ssh"), &format!("echo x >> '{}'\ntarget=$1; shift\ncase $target in\n{hosts}esac\nexit 255\n", root.join("dials").display()));
    // One test per process, and no core runs yet.
    unsafe { std::env::set_var("APC_SSH", script) };
}

impl Look {
    /// A command as a script runs it, with what it answers in the end.
    fn asks(&mut self, name: &str, args: Value) -> Value {
        let (tx, rx) = std::sync::mpsc::channel();
        let now = self.edit(|this, window, cx| this.run_command(name, args, false, &mut Some(tx), window, cx));
        for _ in 0..100 {
            self.cx.run_until_parked();
            match rx.try_recv() {
                Ok(answer) => return answer,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => return now,
                Err(_) => std::thread::sleep(Duration::from_millis(20)),
            }
        }
        panic!("{name}: no answer")
    }

    fn until(&mut self, what: &str, done: impl Fn(&AppWindow) -> bool) {
        for _ in 0..600 {
            self.cx.run_until_parked();
            self.cx.advance_clock(Duration::from_millis(100));
            if self.edit(|this, _, _| done(this)) { return; }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("never {what}: {}", mods::published_machines());
    }
}

/// Another core there, and its record says how far it is meanwhile.
fn update(look: &mut Look, there: &There) {
    let old = there.apc(&["server", "status", "--json"])["pid"].clone();
    let core = look.edit(|this, _, _| this.core.clone());
    let steps = std::thread::spawn(move || {
        let mut steps = BTreeSet::new();
        for _ in 0..3000 {
            let list = core.call("machine.list", json!({})).unwrap();
            match list["machines"][0]["updating"].as_str() {
                Some(step) => { steps.insert(step.to_owned()); }
                None if !steps.is_empty() => break,
                None => {}
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        steps
    });
    let updated = look.asks("machine.update", json!({ "machine": "dev-box" }));
    assert!(updated["version"].as_str().is_some_and(|v| v.starts_with("apollo-core ")), "{updated}");
    let steps = steps.join().unwrap();
    assert!(steps.contains("copying") && steps.contains("restarting"), "{steps:?}");
    let status = there.apc(&["server", "status", "--json"]);
    assert_ne!(status["pid"], old, "{status}");
    look.until("connected after the update", |this| this.documents.get("dev-box").is_some_and(|slot| slot.available) && this.machines_off.is_empty());
}

#[::std::prelude::v1::test]
fn a_machine_is_disconnected_renamed_connected_and_updated_on_a_real_core() {
    let Some(out) = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from) else { return };
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    let root = PathBuf::from(std::env::var_os("HOME").unwrap());
    let there = There::new(&root, "devbox");
    ssh(&root, &[("devbox", &there)]);
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    let core = look.edit(|this, _, _| this.core.clone());
    let dials = || std::fs::read_to_string(root.join("dials")).unwrap().lines().count();
    let connected = |name: &'static str| move |this: &AppWindow| this.documents.get(name).is_some_and(|slot| slot.available) && this.machines_off.is_empty();
    let off = |name: &'static str| move |this: &AppWindow| this.machines_off.keys().eq([name]) && !this.documents.contains_key(name);

    assert_eq!(look.asks("machine.add", json!({ "target": "sam@devbox" }))["name"], "devbox");
    look.until("connected", connected("devbox"));
    let folder = there.home.join("my work").join("src");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("main.rs"), "").unwrap();
    look.run("space.new", json!({ "machine": "devbox", "folder": folder.parent().unwrap(), "name": "infra", "argv": sleeper() }));
    look.until("a terminal there", |this| this.live.keys().any(|t| t.starts_with("devbox/")));
    let pid = || there.apc(&["get", "--json", "t1"])["pid"].as_u64().unwrap();
    let running = pid();
    mods::set_shared("space.colors".into(), json!({ format!("{}", look.edit(|this, _, _| this.model.spaces.iter().find(|s| s.machine.is_some()).unwrap().id.clone())): "ansi5" }));

    // Paths there, asked of that core: with spaces, and `~` is its home.
    let main = core.stat("devbox", "~/my work/src/main.rs").unwrap();
    assert_eq!((&main["path"], &main["kind"]), (&json!(folder.join("main.rs")), &json!("file")), "{main}");
    assert_eq!(core.stat("devbox", "~/gone").unwrap()["exists"], false);

    // Disconnected: the core keeps it, and so it stays over a restart of the core.
    assert!(look.asks("machine.disconnect", json!({ "machine": "devbox" })).get("error").is_none());
    look.until("disconnected", off("devbox"));
    look.edit(|this, _, _| assert!(this.model.spaces.iter().all(|s| s.machine.is_none())));
    assert_eq!(mods::published_machines().as_array().unwrap().last().unwrap(), &json!({ "name": "devbox", "layout": "unavailable", "connected": false, "since": null, "off": true }));
    let before = dials();
    assert!(std::process::Command::new(crate::core_bin::path()).args(["server", "restart"]).status().unwrap().success());
    let generation = look.edit(|this, _, _| this.core_generation);
    look.until("back after the restart", |this| this.core_generation > generation && this.documents.get("").is_some_and(|slot| slot.available));
    look.wait();
    look.edit(|this, _, _| assert!(off("devbox")(this)));
    assert_eq!(dials(), before, "not dialed");

    // Renamed meanwhile, then connected: the same terminal, under the new name.
    look.asks("machine.rename", json!({ "machine": "devbox", "name": "Dev Box" }));
    look.until("renamed", off("dev-box"));
    assert_eq!(crate::window::machines::label("dev-box"), "Dev Box");
    assert_eq!(look.asks("machine.connect", json!({ "machine": "Dev Box" }))["state"], "connected");
    look.until("connected again", connected("dev-box"));
    look.until("its terminal back", |this| this.live.keys().any(|t| t.starts_with("dev-box/")));
    look.edit(|this, _, _| {
        let space = this.model.spaces.iter().find(|s| s.machine.as_deref() == Some("dev-box")).unwrap();
        assert_eq!((space.name.as_str(), mods::shared("space.colors").unwrap()[&space.id].as_str()), ("infra", Some("ansi5")));
    });

    // Core updates one that runs Windows only with a release, which it downloads.
    if cfg!(unix) {
        update(&mut look, &there);
        assert_eq!(pid(), running, "its terminals kept running");
    }
    // Replaced in one step, as the sidebar's Connect does for a machine that was rebuilt. One that
    // cannot be reached changes nothing.
    for (target, takes) in [("sam@nowhere", false), ("sam@devbox", true)] {
        let done = std::process::Command::new(crate::core_bin::path()).args(["machine", "add", target, "--name", "dev-box", "--replace", "dev-box", "--json"]).output().unwrap();
        assert_eq!(done.status.success(), takes, "{done:?}");
        look.wait();
        look.until("still there", connected("dev-box"));
        look.until("its terminal", |this| this.live.keys().any(|t| t.starts_with("dev-box/")));
        assert_eq!(pid(), running);
    }
    // Taken away by the person: it is gone from the core too.
    look.asks("machine.remove", json!({ "machine": "dev-box", "confirmed": true }));
    look.until("removed", |this| this.documents.len() == 1 && this.machines_off.is_empty());
}
