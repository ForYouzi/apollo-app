//! The window with a machine over real SSH: `APOLLO_TEST_SSH=<target> scripts/on-core <test program>
//! window::look::ssh::over_real_ssh`. apollo-core has to be there already, and ssh must get in without
//! a question. Everything it makes there has an id or a file name of its own, and goes in the end;
//! nothing else there is touched. The name of the machine is in nothing that it prints or leaves.
use super::{super::shared::on, on_core::start, *};
use std::process::{Command, Stdio};

/// What the window calls the machine, in place of the name in its address.
const NAME: &str = "there";
const LINES: usize = 60;

fn target() -> Option<String> { std::env::var("APOLLO_TEST_SSH").ok().filter(|t| !t.is_empty()) }

/// The words that give the machine away: its address, and the parts of it.
fn secrets() -> Vec<String> {
    let target = target().unwrap_or_default();
    let mut all: Vec<String> = [target.as_str()].into_iter().chain(target.split(['@', ':'])).map(str::to_owned).collect();
    // What ssh makes of an alias.
    if let Ok(out) = Command::new("ssh").args(["-G", &target]).stderr(Stdio::null()).output() {
        all.extend(String::from_utf8_lossy(&out.stdout).lines().filter_map(|line| line.strip_prefix("hostname ")).map(str::to_owned));
    }
    all.retain(|word| word.len() > 2);
    all.sort_by_key(|word| std::cmp::Reverse(word.len()));
    all.dedup();
    all
}

fn without(mut text: String, secrets: &[String]) -> String {
    for word in secrets { text = text.replace(word, "<machine>"); }
    text
}

/// A line in a shell there.
fn there(line: &str) -> String {
    let out = Command::new("ssh").args(["-o", "BatchMode=yes", &target().unwrap(), &format!("PATH=\"$HOME/.local/bin:$PATH\"; {line}")]).stdin(Stdio::null()).output().unwrap();
    assert!(out.status.success(), "a line there: {}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    String::from_utf8_lossy(&out.stdout).into_owned()
}

impl Look {
    /// As a person types it, whatever the letters are.
    fn types(&mut self, text: &str) {
        for letter in text.chars() {
            let key = gpui::Keystroke { key: if letter == ' ' { "space".into() } else { letter.to_lowercase().to_string() }, key_char: Some(letter.to_string()), ..Default::default() };
            self.cx.update_window(self.window, |_, window, cx| window.dispatch_keystroke(key, cx)).unwrap();
            self.cx.advance_clock(Duration::from_millis(10));
            self.cx.run_until_parked();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

/// Everything of that machine that a person sees: spaces, tabs, names and what is in their panes.
fn seen(look: &mut Look) -> Value {
    look.edit(|this, _, _| {
        let spaces = this.model.spaces.iter().filter(|s| s.machine.is_some());
        json!(spaces.map(|s| json!([s.id, s.name, s.tabs.iter().map(|t| json!([t.id, t.name, model::addresses(&t.root)])).collect::<Vec<_>>()])).collect::<Vec<_>>())
    })
}

fn status(look: &mut Look, agent: &str) -> Value {
    look.edit(|_, _, _| mods::published("agents").as_array().unwrap().iter().find(|a| a["address"] == agent).map_or(Value::Null, |a| a["status"].clone()))
}

/// What this test made there, gone also when it fails.
struct Made { core: Arc<Core>, terminals: Vec<String>, file: String }

impl Drop for Made {
    fn drop(&mut self) {
        for terminal in &self.terminals { let _ = self.core.call("terminal.kill", json!({ "terminal": terminal })); }
        // Its own name, made of a random number: nothing else is called so.
        let _ = Command::new("ssh").args(["-o", "BatchMode=yes", &target().unwrap(), &format!("rm -f -- {}", self.file)]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let _ = self.core.call("machine.rm", json!({ "machine": NAME }));
        // The core of this test has the address in its files and logs.
        let _ = crate::core_bin::command().args(["server", "stop"]).stdout(Stdio::null()).stderr(Stdio::null()).status();
        let secrets = secrets();
        let mut folders = vec![PathBuf::from(std::env::var_os("HOME").unwrap())];
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
                let (path, kind) = (entry.path(), entry.file_type());
                if kind.as_ref().is_ok_and(|kind| kind.is_dir()) { folders.push(path); } else if kind.is_ok_and(|kind| kind.is_file())
                    && let Ok(text) = std::fs::read_to_string(&path)
                {
                    let clean = without(text.clone(), &secrets);
                    if clean != text { let _ = std::fs::write(&path, clean); }
                }
            }
        }
    }
}

#[::std::prelude::v1::test]
fn over_real_ssh() {
    let Some(target) = target() else { return println!("skipped: APOLLO_TEST_SSH names no machine") };
    let words = secrets();
    let _ = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| eprintln!("{}", without(why.to_string(), &words))));
    let (mut look, core) = start().expect("run it with scripts/on-core");
    let id = look.edit(|this, _, _| this.model.fresh_id("apollo-test-"));
    let mut made = Made { core: core.clone(), terminals: Vec::new(), file: format!("/tmp/{id}") };

    // Added as a person does it, and called something else.
    look.edit(|this, window, cx| this.run_as("machine.add", json!({}), true, window, cx));
    look.wait();
    look.types(&target);
    look.keys("enter");
    let known = |this: &AppWindow| this.documents.iter().find(|(machine, slot)| !machine.is_empty() && slot.available).map(|(machine, _)| machine.clone());
    until(&mut look, "the machine is connected", |look| look.edit(|this, _, _| known(this).is_some()));
    look.wait();
    look.close();
    let first = look.edit(|this, _, _| known(this)).unwrap();
    core.call("machine.rename", json!({ "machine": first, "new_name": NAME })).unwrap();
    until(&mut look, "its new name", |look| look.edit(|this, _, _| known(this).as_deref() == Some(NAME)));
    let own = |look: &mut Look| look.edit(|this, _, _| this.model.all_addresses().into_iter().filter(|a| on(a) == Some(NAME)).collect::<BTreeSet<_>>());
    let before = own(&mut look);
    // What came there since: this test made it.
    let next = |look: &mut Look, made: &mut Made, what: &str| {
        until(look, what, |look| own(look).iter().any(|a| !before.contains(a) && !made.terminals.contains(a)));
        let address = own(look).into_iter().find(|a| !before.contains(a) && !made.terminals.contains(a)).unwrap();
        made.terminals.push(address.clone());
        address
    };

    // A space, a split, and a tab with an agent.
    look.run("space.new", json!({ "name": id, "machine": NAME, "argv": ["/bin/sh", "-c", format!("cat > {}", made.file)] }));
    let cat = next(&mut look, &mut made, "the space there");
    look.run("pane.split", json!({ "direction": "right" }));
    let shell = next(&mut look, &mut made, "the split there");
    let agent = "say() { printf '\\033]7501;state=%s:app=claude-code\\033\\\\' $1; }; say working; read -r line; say blocked; read -r line; say idle; exec cat";
    look.run("tab.new", json!({ "name": "agent", "argv": ["/bin/sh", "-c", agent] }));
    let agent = next(&mut look, &mut made, "the tab there");
    look.wait();
    for says in ["working", "blocked", "idle"] {
        until(&mut look, says, |look| { let now = status(look, &agent); now == says || says == "idle" && now == "done" });
        look.types("go");
        look.keys("enter");
    }
    println!("added, a space, a split, a tab, and an agent's card follow");

    // 60 lines, while the core there restarts twice.
    let pane = look.edit(|this, _, _| this.model.pane_of(&cat)).unwrap();
    look.run("pane.focus", json!({ "pane": pane }));
    look.wait();
    let lines: Vec<String> = (1..=LINES).map(|n| format!("line {n} of {LINES} the quick brown fox")).collect();
    std::thread::scope(|scope| {
        let mut away = None;
        for (n, line) in lines.iter().enumerate() {
            if n == LINES / 6 || n == LINES * 2 / 3 {
                if let Some(last) = away.take() { std::thread::ScopedJoinHandle::join(last).unwrap(); }
                away = Some(scope.spawn(|| { let start = Instant::now(); there("apc server restart"); println!("core there restarted in {} ms", start.elapsed().as_millis()); }));
            }
            look.types(line);
            look.keys("enter");
        }
    });
    let text = |look: &mut Look, whole: bool| {
        let mut got = String::new();
        let end = Instant::now() + Duration::from_secs(60);
        while Instant::now() < end {
            look.wait();
            got = there(&format!("cat {}", made.file));
            if whole == (got.lines().count() >= LINES) { break; }
        }
        got
    };
    let got = text(&mut look, true);
    let wrong: Vec<_> = lines.iter().map(|line| (line, got.lines().filter(|l| l == line).count())).filter(|(_, times)| *times != 1).collect();
    assert!(got.lines().eq(&lines), "{} lines came for {LINES}; not once: {wrong:?}; empty: {}; others: {:?}", got.lines().count(), got.lines().filter(|l| l.is_empty()).count(), got.lines().filter(|l| !lines.iter().any(|line| line == l)).collect::<Vec<_>>());
    println!("{LINES} lines, each whole and once");

    // The window closes, and the next one has everything.
    until(&mut look, "all three are there", |look| [&cat, &shell, &agent].iter().all(|a| own(look).contains(*a)));
    look.wait();
    let last = seen(&mut look);
    look.edit(|this, window, cx| this.drain_documents(window, cx));
    drop(look);
    let file = mods::home().join("next-window-there.json");
    let ran = Command::new(std::env::current_exe().unwrap()).args(["--exact", "window::look::ssh::the_next_window_there", "--nocapture", "--test-threads=1"]).env("APOLLO_NEXT_WINDOW", &file).env("APOLLO_TEST_SPACE", &id).output().unwrap();
    assert!(ran.status.success(), "{}{}", String::from_utf8_lossy(&ran.stdout), String::from_utf8_lossy(&ran.stderr));
    let now: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    assert_eq!(now, last);
    println!("the next window shows the same, and closed the space");
    let left: Vec<_> = made.terminals.iter().filter(|t| core.call("terminal.get", json!({ "terminal": t })).is_ok_and(|r| r["state"] == "live")).collect();
    assert!(left.is_empty(), "{left:?}");
}

/// Shows what is there, and closes the space of the test, as a person does.
#[::std::prelude::v1::test]
fn the_next_window_there() {
    let (Some(file), Some(space)) = (std::env::var_os("APOLLO_NEXT_WINDOW"), std::env::var("APOLLO_TEST_SPACE").ok()) else { return };
    let (mut look, core) = start().unwrap();
    let of = |this: &AppWindow| this.model.spaces.iter().find(|s| s.name == space).map(|s| s.id.clone());
    until(&mut look, "the space is there", |look| look.edit(|this, _, _| of(this).is_some_and(|_| this.live.keys().any(|a| on(a) == Some(NAME)))));
    look.wait();
    std::fs::write(file, seen(&mut look).to_string()).unwrap();
    let id = look.edit(|this, _, _| of(this)).unwrap();
    let all = look.edit(|this, _, _| this.model.space(&id).unwrap().tabs.iter().flat_map(|t| model::addresses(&t.root)).collect::<Vec<_>>());
    look.run("space.close", json!({ "id": id, "confirmed": true }));
    until(&mut look, "its programs ended", |_| all.iter().all(|t| core.call("terminal.get", json!({ "terminal": t })).map_or(true, |r| r["state"] != "live")));
    look.edit(|this, window, cx| this.drain_documents(window, cx));
}
