//! The window on a real apollo-core: `scripts/on-core` runs these, with a core of their own.
use super::*;
use crate::{apc::Stream, mirror_sync::{Clock, Outcome, Work, round}, vt::Vt};

/// The window, and a second connection to its core; nothing without `APOLLO_ON_CORE`.
pub(super) fn start() -> Option<(Look, Arc<Core>)> {
    let out = std::env::var_os("APOLLO_ON_CORE").map(PathBuf::from)?;
    assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
    crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
    mods::write_workspace().unwrap();
    let mut look = open("core", out, Default::default(), |_| Core::connect().unwrap());
    look.wait();
    Some((look, Core::connect().unwrap()))
}

fn list(core: &Core) -> Vec<Value> {
    core.call("terminal.list", json!({})).unwrap()["terminals"].as_array().unwrap().clone()
}

fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        if let Some(found) = ready() { return found; }
        assert!(Instant::now() < end, "never came: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

impl Look {
    /// The space with one terminal running this script, and its address.
    fn script(&mut self, name: &str, script: &str) -> String {
        self.run("space.new", json!({ "name": name, "argv": ["/bin/sh", "-c", script] }));
        self.wait();
        self.edit(|this, _, _| this.model.spaces.iter().find(|s| s.name == name).and_then(|s| model::addresses(&s.tabs[0].root).pop()).unwrap())
    }

    fn vt<R>(&mut self, address: &str, look: impl FnOnce(&mut Vt) -> R) -> R {
        self.edit(|this, _, cx| this.terms.values().find(|t| t.address == address).unwrap().view.read(cx).test_vt(look))
    }
}

/// Another client that shows a terminal, in a size of its own.
struct Viewer { attached: crate::apc::Attached, vt: Vt, whole: crate::apc::Snapshot }

impl Viewer {
    fn new(core: &Core, address: &str, cols: u16, rows: u16) -> Viewer {
        let attached = core.attach(address, cols, rows, json!({ "graphics": true, "cell": [8, 16] }), false, true, "other").unwrap();
        assert!(attached.snapshots, "core has the Ghostty of this app: {}", core.hello["codec"]);
        Viewer { attached, vt: Vt::new(cols, rows), whole: Default::default() }
    }

    fn read(&mut self, core: &Core) {
        while let Ok(item) = self.attached.stream.try_recv() {
            match item {
                Stream::Snapshot(piece) => {
                    core.credit(self.attached.channel, piece.len());
                    if let Some(whole) = self.whole.push(&piece) { self.vt = Vt::restored(&whole).unwrap(); }
                }
                Stream::Data(bytes) => {
                    core.credit(self.attached.channel, bytes.len());
                    self.vt.write(&bytes);
                }
                Stream::SizeControl { cols, rows, .. } => self.vt.resize(cols, rows, 8, 16),
                _ => {}
            }
        }
    }
}

const PICTURE: &str = "\\033_Ga=T,f=24,s=1,v=1,i=31,p=7,c=4,r=1,q=2;AAAA\\033\\\\";

fn is_whole(vt: &mut Vt) {
    let rows = vt.text_rows(0, 1).total;
    assert!(rows > 5000, "the whole scrollback, not {rows} rows");
    assert_eq!(vt.placements().iter().map(|p| p.image).collect::<Vec<_>>(), [31]);
    let shown = vt.rows;
    let link = (0..shown).find_map(|row| vt.link_at(2, row, |_, _, _| None)).expect("the link");
    assert_eq!(link.target, "https://example.com/77");
    assert_eq!(vt.kitty_keyboard_flags(), 5);
}

#[::std::prelude::v1::test]
fn a_reconnected_window_has_the_image_the_link_and_the_scrollback_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let script = format!("i=0; while [ $i -lt 5000 ]; do echo line $i; i=$((i+1)); done; printf '\\033[>1u\\033[>5u\\033]8;;https://example.com/77\\033\\\\PR 77\\033]8;;\\033\\\\\\n{PICTURE}'; read x; echo got $x; sleep 600");
    let address = look.script("whole", &script);
    look.vt(&address, is_whole);
    for _ in 0..2 {
        look.edit(|this, _, cx| this.reconnected(Core::connect().unwrap(), cx));
        look.wait();
        look.vt(&address, is_whole);
    }
    // Input and output go on from there.
    core.call("terminal.send", json!({ "terminal": address, "text": "typed" })).unwrap();
    look.wait();
    let text = look.vt(&address, |vt| {
        let total = vt.text_rows(0, 1).total;
        vt.text_rows(total - 40, 40).rows.iter().map(|r| r.cells.iter().map(|c| c.text.as_str()).collect::<String>() + "\n").collect::<String>()
    });
    assert!(text.contains("got typed"), "{text}");
}

#[::std::prelude::v1::test]
fn two_viewers_of_different_size_show_the_same_grid_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let address = look.script("sizes", &format!("printf '\\033]8;;https://example.com/77\\033\\\\PR 77\\033]8;;\\033\\\\\\n{PICTURE}'; while read x; do stty size; done"));
    let here = look.vt(&address, |vt| (vt.cols, vt.rows));
    let mut other = Viewer::new(&core, &address, 60, 20);
    until("the smaller grid", || { other.read(&core); (other.vt.cols == 60 && !other.vt.placements().is_empty()).then_some(()) });
    assert_eq!(other.vt.link_at(1, 0, |_, _, _| None).unwrap().target, "https://example.com/77");
    look.wait();
    assert_eq!(look.vt(&address, |vt| (vt.cols, vt.rows)), (60, 20), "the one that came last leads");
    assert_ne!(here, (60, 20));
    // This window takes it back by its size, and the other follows.
    look.edit(|this, _, cx| this.terms.values().find(|t| t.address == address).unwrap().view.read(cx).test_claim_size());
    look.wait();
    assert_eq!(look.vt(&address, |vt| (vt.cols, vt.rows)), here);
    until("the larger grid", || { other.read(&core); (other.vt.cols == here.0).then_some(()) });
    assert_eq!(other.vt.placements().len(), 1);
}

#[::std::prelude::v1::test]
fn two_windows_writing_the_layout_at_once_agree_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    look.script("first", "sleep 600");
    let other = Core::connect().unwrap();
    for turn in 0..10 {
        let Outcome::Read(layout, version) = round(&core, Work { machine: String::new(), write: None, clock: Clock::default() }).1 else { panic!("no layout") };
        let named = |name: String| {
            let mut value = serde_json::to_value(&layout).unwrap();
            value["workspaces"][0]["name"] = name.into();
            value["later"] = json!({ "kept": true });
            apollo_layout::Layout::read(value).unwrap()
        };
        let outcomes: Vec<_> = std::thread::scope(|s| {
            [(&core, "a"), (&other, "b")].map(|(core, who)| {
                let write = Some((named(format!("{who}{turn}")), version));
                s.spawn(move || round(core, Work { machine: String::new(), write, clock: Clock::default() }).1)
            }).map(|t| t.join().unwrap()).into()
        });
        let (mut won, mut lost) = (vec![], vec![]);
        for outcome in outcomes {
            match outcome {
                Outcome::Written(d, v) => won.push((d, v)),
                Outcome::Conflict(d, v) => lost.push((d, v)),
                _ => panic!("the layout could not be saved"),
            }
        }
        assert_eq!((won.len(), lost.len()), (1, 1));
        assert_eq!((&won[0].0, won[0].1), (&lost[0].0, lost[0].1), "the one that came late has what the first wrote");
    }
    // The window shows it, and its own next change goes on top.
    look.wait();
    let shown = look.edit(|this, _, _| this.model.spaces[0].name.clone());
    assert!(shown == "a9" || shown == "b9", "{shown}");
    let id = look.edit(|this, _, _| this.model.spaces[0].id.clone());
    look.run("space.rename", json!({ "id": id, "name": "mine" }));
    look.wait();
    let saved = core.call("doc.get", json!({ "name": apollo_layout::DOCUMENT })).unwrap();
    assert_eq!((&saved["value"]["workspaces"][0]["name"], &saved["value"]["later"]["kept"]), (&json!("mine"), &json!(true)));
}

#[::std::prelude::v1::test]
fn a_terminal_of_apollo_tui_survives_the_window_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let start = |more: Value| {
        let mut params = json!({ "argv": ["/bin/sh", "-c", "sleep 600"], "keep": true });
        params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        core.call("terminal.run", params).unwrap()["address"].as_str().unwrap().to_owned()
    };
    let run = |labels: Value, parent: Option<&str>| start(json!({ "labels": labels, "parent": parent }));
    let ours = look.script("ours", "sleep 600");
    let theirs = start(json!({ "labels": { "tui.popup": "1", "apollo.space": "x" }, "name": "reviewer" }));
    let free = start(json!({ "parent": theirs, "outlive_parent": true }));
    let helper = run(json!({}), Some(&theirs));
    let hidden = run(json!({}), Some(&ours));
    look.wait();
    look.run("terminal.keep", json!({ "terminal": helper, "place": "right" }));
    look.wait();
    let pane = look.edit(|this, _, _| this.model.pane_of(&helper)).expect("a person can open it");
    look.run("pane.close", json!({ "pane": pane }));
    look.run("terminal.kill", json!({ "terminal": ours }));
    look.wait();
    let live = |core: &Core| list(core).into_iter().filter(|t| t["state"] == "live").map(|t| (t["address"].as_str().unwrap().to_owned(), t)).collect::<HashMap<_, _>>();
    let left = live(&core);
    assert!(left.contains_key(&theirs) && left.contains_key(&helper), "{left:?}");
    assert!(!left.contains_key(&ours) && !left.contains_key(&hidden), "its own go, with their helpers");
    // By its name it is the same one.
    look.run("terminal.park", json!({ "terminal": "reviewer" }));
    look.wait();
    let left = live(&core);
    assert_eq!((&left[&theirs]["labels"], &left[&helper]["labels"]), (&json!({ "tui.popup": "1", "apollo.space": "x" }), &json!({})));
    // Apollo TUI closes that pane and has core forget it: what outlives it stays its own.
    look.run("space.new", json!({ "name": "again", "argv": ["/bin/sleep", "600"] }));
    look.wait();
    look.run("terminal.keep", json!({ "terminal": free, "place": "right" }));
    look.wait();
    let pane = look.edit(|this, _, _| this.model.pane_of(&free)).unwrap();
    for method in ["terminal.kill", "terminal.rm"] { core.call(method, json!({ "terminal": theirs })).unwrap(); }
    look.wait();
    look.run("pane.close", json!({ "pane": pane }));
    look.wait();
    drop(look);
    let left = live(&core);
    assert!(!left.contains_key(&theirs) && !left.contains_key(&helper));
    assert_eq!(left[&free]["labels"], json!({}));
}

#[::std::prelude::v1::test]
fn a_long_history_comes_whole_on_a_real_core() {
    let Some((_look, core)) = start() else { return };
    let run = json!({ "argv": ["/bin/sh", "-c", "seq 12000; echo end; sleep 600"], "size": { "cols": 30, "rows": 20 } });
    let address = core.call("terminal.run", run).unwrap()["address"].as_str().unwrap().to_owned();
    until("all of it", || core.call("terminal.read", json!({ "terminal": address })).unwrap()["text"].as_str().unwrap().contains("end").then_some(()));
    let mut viewer = Viewer::new(&core, &address, 30, 20);
    let rows = until("the snapshot", || { viewer.read(&core); Some(viewer.vt.text_rows(0, 1)).filter(|rows| rows.total > 20) });
    assert!(rows.total > 12_000, "{}", rows.total);
    assert_eq!(rows.rows[0].cells.iter().map(|c| c.text.as_str()).collect::<String>().trim_end(), "1");
}

#[::std::prelude::v1::test]
fn a_terminal_is_parked_adopted_interrupted_and_closed_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let record = |t: &str| core.call("terminal.get", json!({ "terminal": t })).unwrap();
    let address = look.script("life", "trap 'echo stopped' INT; while :; do sleep 1; done");
    look.run("terminal.park", json!({ "terminal": address }));
    look.wait();
    assert_eq!(look.edit(|this, _, _| this.model.pane_of(&address)), None);
    assert_eq!((&record(&address)["state"], &record(&address)["keep"]), (&json!("live"), &json!(false)));
    look.run("space.new", json!({ "name": "again" }));
    look.wait();
    let space = look.edit(|this, _, _| this.model.spaces.iter().find(|s| s.name == "again").unwrap().id.clone());
    // As a script or another window does.
    core.call("terminal.label", json!({ "terminal": address, "labels": { "apollo.space": space } })).unwrap();
    look.wait();
    let pane = look.edit(|this, _, _| this.model.pane_of(&address)).expect("adopted");
    assert_eq!(record(&address)["keep"], true);
    core.call("terminal.interrupt", json!({ "terminal": address, "timeout": 1 })).unwrap();
    look.wait();
    let text = core.call("terminal.read", json!({ "terminal": address })).unwrap();
    assert!(text["text"].as_str().unwrap().contains("stopped"), "{text}");
    // A picture beside it, larger than one message to the core may be.
    let picture = mods::home().join("picture.png");
    std::fs::write(&picture, vec![7u8; 13 << 20]).unwrap();
    let put = crate::core_bin::command().args(["put", "--json", &address]).arg(&picture).output().unwrap();
    let there: Value = serde_json::from_slice(&put.stdout).expect(&String::from_utf8_lossy(&put.stderr));
    assert_eq!(std::fs::metadata(there["path"].as_str().unwrap()).unwrap().len(), 13 << 20);
    look.run("pane.close", json!({ "pane": pane }));
    look.wait();
    assert!(!list(&core).iter().any(|t| t["address"] == address.as_str() && t["state"] == "live"));
}

/// 200 letters and an Enter, typed while `away` takes core away, 4 times. Of each the line, and
/// the lines the program got. `there`: it runs on another machine.
#[cfg(unix)]
fn lines_typed_while(there: bool, away: impl Fn(&Core) + Sync) -> Option<Vec<(String, Vec<String>)>> {
    let (mut look, core) = start()?;
    let machine = there.then(Machine::new);
    if let Some(machine) = &machine {
        core.call_timeout("machine.add", json!({ "via": machine.0, "name": "box" }), Duration::from_secs(30)).unwrap();
        look.wait();
    }
    let got = mods::home().join("got");
    std::fs::write(&got, "").unwrap();
    let script = format!("while read -r line; do echo \"$line\" >>'{}'; done", got.display());
    look.run("space.new", json!({ "name": "typed", "machine": there.then_some("box"), "argv": ["/bin/sh", "-c", script] }));
    look.wait();
    let address = look.edit(|this, _, _| this.live.keys().next().cloned()).expect("its terminal");
    drop(core);
    let attached = |look: &mut Look| look.edit(|this, _, cx| this.terms.values().any(|t| t.address == address && t.view.read(cx).is_attached()));
    let lines = || std::fs::read_to_string(&got).unwrap().lines().map(str::to_owned).collect::<Vec<_>>();
    let press = |look: &mut Look, key: &'static str| {
        look.keys(key);
        look.cx.advance_clock(Duration::from_millis(20));
        look.cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(8));
    };
    Some((0..4).map(|turn| {
        let core = Core::connect().unwrap();
        // No two turns type the same.
        let line: Vec<&'static str> = (0..200).map(|i| (i + turn) % 26).map(|i| &"abcdefghijklmnopqrstuvwxyz"[i..=i]).collect();
        let before = lines().len();
        std::thread::scope(|s| {
            for (i, letter) in line.iter().enumerate() {
                // Another place in the time between two letters each turn.
                if i == 40 { s.spawn(|| { std::thread::sleep(Duration::from_millis(turn as u64 * 2)); away(&core) }); }
                press(&mut look, letter);
            }
        });
        press(&mut look, "enter");
        until("the terminal again", || { look.wait(); attached(&mut look).then_some(()) });
        until("the line", || { look.wait(); (lines().len() > before).then_some(()) });
        let came = lines().split_off(before);
        for key in ["o", "k", "enter"] { press(&mut look, key); }
        until("typing goes on", || { look.wait(); (lines().last()? == "ok").then_some(()) });
        println!("{came:?}");
        (line.concat(), came)
    }).collect())
}

#[cfg(unix)]
#[::std::prelude::v1::test]
fn a_line_typed_while_core_restarts_comes_whole_on_a_real_core() {
    let restart = |_: &Core| assert!(std::process::Command::new("apc").args(["server", "restart"]).output().unwrap().status.success());
    for (line, came) in lines_typed_while(false, restart).unwrap_or_default() { assert_eq!(came, [line]); }
}

/// The core there restarts, and only the line to it is cut.
#[cfg(unix)]
#[::std::prelude::v1::test]
fn a_line_typed_while_the_line_to_a_machine_is_away_comes_whole_on_a_real_core() {
    let reach = PathBuf::from(std::env::var_os("HOME").unwrap()).join("reach");
    let restart = |_: &Core| assert!(std::process::Command::new(&reach).arg("apc server restart").output().unwrap().status.success());
    for (line, came) in lines_typed_while(true, restart).unwrap_or_default() { assert_eq!(came, [line]); }
}

#[cfg(unix)]
#[::std::prelude::v1::test]
fn a_line_typed_while_core_is_killed_comes_whole_on_a_real_core() {
    // Only core: what holds its terminals lives on, and so do they.
    let kill = |core: &Core| {
        let pid = core.call("server.status", json!({})).unwrap()["pid"].as_u64().unwrap();
        assert!(std::process::Command::new("kill").args(["-s", "KILL", &pid.to_string()]).status().unwrap().success());
    };
    for (line, came) in lines_typed_while(false, kill).unwrap_or_default() {
        // The key that core was passing on when it was killed can come twice.
        let once = came.iter().map(|got| { let mut keys: Vec<_> = got.chars().collect(); keys.dedup(); String::from_iter(keys) }).collect::<Vec<_>>();
        assert!(once == [line.clone()] && came[0].len() <= line.len() + 1, "{line}: {came:?}");
    }
}

/// Another machine: a second core in folders of its own beside the first, reached by a command.
#[cfg(unix)]
pub(super) struct Machine(pub(super) PathBuf);

#[cfg(unix)]
impl Machine {
    pub(super) fn new() -> Machine {
        use std::os::unix::fs::PermissionsExt;
        let root = PathBuf::from(std::env::var_os("HOME").unwrap());
        let (home, reach) = (root.join("box"), root.join("reach"));
        std::fs::create_dir_all(home.join("run")).unwrap();
        for folder in [home.clone(), home.join("run")] { std::fs::set_permissions(folder, PermissionsExt::from_mode(0o700)).unwrap(); }
        let at = home.display();
        std::fs::write(&reach, format!("#!/bin/sh\nexec env HOME={at} XDG_CONFIG_HOME={at}/config XDG_STATE_HOME={at}/state XDG_RUNTIME_DIR={at}/run /bin/sh -c \"$1\"\n")).unwrap();
        std::fs::set_permissions(&reach, PermissionsExt::from_mode(0o755)).unwrap();
        Machine(reach)
    }
}

#[cfg(unix)]
impl Drop for Machine {
    fn drop(&mut self) { let _ = std::process::Command::new(&self.0).arg("apc server stop").output(); }
}

#[cfg(unix)]
#[::std::prelude::v1::test]
fn a_terminal_on_another_machine_does_the_same_on_a_real_core() {
    let Some((mut look, core)) = start() else { return };
    let machine = Machine::new();
    core.call_timeout("machine.add", json!({ "via": machine.0, "name": "box" }), Duration::from_secs(30)).unwrap();
    look.wait();
    let known = |look: &mut Look| look.edit(|this, _, _| this.documents.get("box").map(|slot| (slot.connected, slot.available)));
    assert_eq!(known(&mut look), Some((true, true)), "the event stream tells of it, and its layout is read");
    look.run("space.new", json!({ "name": "there", "machine": "box", "argv": ["/bin/sh", "-c", format!("i=0; while [ $i -lt 5000 ]; do echo line $i; i=$((i+1)); done; printf '\\033[>1u\\033[>5u\\033]8;;https://example.com/77\\033\\\\PR 77\\033]8;;\\033\\\\\\n{PICTURE}'; sleep 600")] }));
    look.wait();
    let address = look.edit(|this, _, _| this.live.keys().find(|a| a.starts_with("box/")).cloned()).expect("its terminal");
    look.vt(&address, is_whole);
    look.edit(|this, _, cx| this.reconnected(Core::connect().unwrap(), cx));
    look.wait();
    look.vt(&address, is_whole);
    // One without a pane copies: "from a helper".
    core.call("terminal.run", json!({ "argv": ["/bin/sh", "-c", "sleep 1; printf '\\033]52;c;ZnJvbSBhIGhlbHBlcg==\\007'; sleep 600"], "on": "box" })).unwrap();
    look.wait();
    look.wait();
    assert_eq!(look.cx.update(|cx| cx.read_from_clipboard()).and_then(|item| item.text()).as_deref(), Some("from a helper"));
    core.call("machine.rm", json!({ "machine": "box" })).unwrap();
    look.wait();
    assert_eq!(known(&mut look), None, "and of its going");
    assert!(look.edit(|this, _, _| this.live.is_empty()));
}
