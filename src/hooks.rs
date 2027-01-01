//! Commands that a person's mods run when something happens here, also with no window open: the part
//! of `apollo-plugin.toml` that names hooks, as plugins of Apollo TUI have it. A script of
//! `apollo-hooks` runs them, in a terminal of the core of this computer. The app says which there
//! are, and tells what it did.
use crate::{apc::{self, Core}, logs};
use apollo_hooks::{End, Event, FAILED, Hooks, NAME, Plugin, Table, VERSION_LABEL, manifest::{self, Os}};
use apollo_layout::{Layout, Pane, Space, Tab};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashSet}, path::Path, sync::atomic::{AtomicBool, Ordering}, time::Duration};

/// This client among those that have hooks.
const CLIENT: &str = "app";

/// Whether the script is there. Without it nobody has to hear of anything.
static ON: AtomicBool = AtomicBool::new(false);

struct Line<'a>(&'a Core);

impl apollo_hooks::Core for Line<'_> {
    fn ask(&self, method: &str, params: Value, limit: Duration) -> Result<Value, apollo_hooks::Error> {
        // A window that closes waits for what it notes.
        let limit = if method.starts_with("doc.") { limit.min(Duration::from_secs(5)) } else { limit };
        self.0.call_timeout(method, params, limit).map_err(|e| apollo_hooks::Error::new(apc::error_kind(&e).unwrap_or(FAILED), format!("{e:#}")))
    }
}

/// `SystemRoot` where the core of this computer is one of Windows, not of WSL.
fn windows() -> Option<String> {
    (cfg!(windows) && crate::wsl::active().is_none()).then(|| std::env::var("SystemRoot").unwrap_or_default())
}

/// The hooks of this app, on the core of this computer.
fn with<R>(core: &Core, run: impl FnOnce(&Hooks) -> R) -> R {
    let (core, windows) = (Line(core), windows());
    run(&Hooks { core: &core, client: CLIENT, windows: windows.as_deref() })
}

/// What the mods of a person ask for.
pub struct Asked {
    pub table: Table,
    /// A mod whose hooks can't be read, or that a person should know something of.
    pub wrong: BTreeMap<String, String>,
}

/// Reads `mods/<name>/apollo-plugin.toml` of every mod. What a mod keeps is in `data/<name>`, as for its
/// JavaScript.
pub fn asked(home: &Path) -> Asked {
    let os = if crate::wsl::active().is_some() || cfg!(target_os = "linux") { Os::Linux } else if cfg!(windows) { Os::Windows } else { Os::Macos };
    let (mut plugins, mut wrong) = (Vec::new(), BTreeMap::new());
    for entry in std::fs::read_dir(home.join("mods")).into_iter().flatten().flatten() {
        let (dir, Ok(name)) = (entry.path(), entry.file_name().into_string()) else { continue };
        if name.starts_with('.') { continue; }
        let Ok(text) = std::fs::read_to_string(dir.join(manifest::FILE)) else { continue };
        let there = |path: &Path| crate::wsl::linux_path_if_active(path);
        let data = home.join("data").join(&name);
        let plugin = manifest::read(&text, manifest::FILE, &name, os).and_then(|manifest| {
            if !manifest.say.is_empty() { wrong.insert(name.clone(), format!("{}: {}", manifest::FILE, manifest.say.join("; "))); }
            Ok(Plugin { id: manifest.id, version: manifest.version, root: there(&dir)?, config: there(&data)?, state: there(&data.join("state"))?, bin: tui(), hooks: manifest.hooks })
        });
        match plugin {
            Ok(plugin) if !plugin.hooks.is_empty() => plugins.push(plugin),
            Ok(_) => {}
            Err(why) => drop(wrong.insert(name, why)),
        }
    }
    Asked { table: Table::of(CLIENT, &plugins, windows().is_some()), wrong }
}

/// `apollo-app check <mod>`: that its hooks can be read.
pub fn check(dir: &Path) -> Result<(), String> {
    let Ok(text) = std::fs::read_to_string(dir.join(manifest::FILE)) else { return Ok(()) };
    let read = manifest::read(&text, manifest::FILE, "mod", Os::Linux)?;
    if read.say.is_empty() { Ok(()) } else { Err(format!("{}: {}", manifest::FILE, read.say.join("; "))) }
}

/// Apollo TUI, if it is on this computer: a hook can use its commands.
fn tui() -> Option<String> {
    let name = if windows().is_some() { "apollo.exe" } else { "apollo" };
    let local = crate::mods::home().join(".local/bin").join(name);
    let found = std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default()).filter(|dir| dir.is_absolute()).map(|dir| dir.join(name)).chain([local]).find(|path| path.is_file())?;
    if crate::wsl::active().is_some() { return None; }
    Some(found.to_string_lossy().into_owned())
}

/// Whether the script runs with these hooks. `terminals`: those of the core of this computer.
pub fn is_set<'a>(core: &Core, mut terminals: impl Iterator<Item = &'a Value>, table: &Table) -> bool {
    let terminal = terminals.find(|t| t["name"] == NAME && t["address"].as_str().is_some_and(|a| !a.contains('/')));
    ON.store(terminal.is_some_and(|t| t["state"] == "live" && t["labels"][VERSION_LABEL].is_string()), Ordering::Relaxed);
    with(core, |hooks| hooks.is_set(terminal.unwrap_or(&Value::Null), table))
}

/// Makes the script run with the hooks that the mods ask for now. It can take seconds.
pub fn set(core: &Core, home: &Path) -> Result<(), String> {
    with(core, |hooks| hooks.set(|| Ok(asked(home).table))).map_err(|e| e.message)
}

/// Every hook on this computer, of the mods and of the plugins of Apollo TUI.
pub fn list(core: &Core) -> Result<Value, String> {
    let hooks = with(core, |hooks| hooks.hooks()).map_err(|e| e.message)?;
    Ok(json!({ "hooks": hooks.into_iter().map(|one| {
        json!({ "id": one.hook.plugin, "client": one.hook.client, "event": one.hook.event, "command": one.hook.argv, "folder": one.hook.root, "runs": one.instead.is_none() })
    }).collect::<Vec<_>>() }))
}

/// What hooks did in this session, the newest last.
pub fn runs(core: &Core, id: Option<&str>, limit: usize) -> Result<Value, String> {
    let runs = with(core, |hooks| hooks.runs(id, limit)).map_err(|e| e.message)?;
    Ok(json!({ "runs": runs.into_iter().map(|run| {
        let (state, code) = match run.end {
            End::Running => ("running", None),
            End::Code(code) => (if code == 0 { "done" } else { "failed" }, Some(code)),
            End::Lost => ("lost", None),
            End::Refused => ("refused", None),
            // Its system takes no program with so much given to it: it never ran.
            End::TooLong => ("too_long", None),
        };
        let about = run.about.unwrap_or_default();
        json!({ "id": about.plugin, "event": about.event.or(about.action), "command": about.argv, "state": state, "exit_code": code,
            "started_ms": run.started_ms, "ended_ms": run.ended_ms, "stdout": run.stdout.text, "stderr": run.stderr.text, "cut": run.stdout.is_cut || run.stderr.is_cut })
    }).collect::<Vec<_>>() }))
}

/// One process of this app among all.
fn process() -> String { format!("app-{}", std::process::id()) }

/// The layout that a write changes, and the programs in it that ended by themselves.
pub struct Before { pub layout: Layout, pub ended: HashSet<String> }

/// Notes what comes with a write of the layout, before it. Its ids are for `became`.
pub fn note(core: &Core, before: &Before, after: &Layout, version: u64) -> Vec<String> {
    if !ON.load(Ordering::Relaxed) { return Vec::new(); }
    let events = changes(before, after);
    if events.is_empty() { return Vec::new(); }
    with(core, |hooks| hooks.note(&process(), &events, Some(version + 1))).unwrap_or_else(|e| {
        logs::error!("hooks of mods do not hear of a change of the layout: {}", e.kind);
        Vec::new()
    })
}

/// Whether that write is in the core.
pub fn became(core: &Core, ids: &[String], written: bool) {
    if ids.is_empty() { return; }
    if let Err(e) = with(core, |hooks| if written { hooks.happened(ids) } else { hooks.forget(ids) }) { logs::error!("hooks of mods may hear late of a change of the layout: {}", e.kind); }
}

/// Tells what happened already.
pub fn tell(core: &Core, events: &[Event]) {
    if !ON.load(Ordering::Relaxed) || events.is_empty() { return; }
    if let Err(e) = with(core, |hooks| hooks.note(&process(), events, None)) { logs::error!("hooks of mods do not hear of something: {}", e.kind); }
}

pub fn is_on() -> bool { ON.load(Ordering::Relaxed) }

pub fn event(name: &str, data: Value) -> Event {
    let mut data = data;
    data["type"] = name.into();
    Event { event: json!({ "event": name, "data": data }), context: None }
}

pub fn workspace(layout: &Layout, id: &str) -> Value {
    let Some((at, space)) = layout.workspaces.iter().enumerate().find(|(_, s)| s.id == id) else { return json!({ "workspace_id": id }) };
    json!({ "workspace_id": id, "number": at + 1, "label": space.shown_name(), "pane_count": space.tabs.iter().map(|t| t.panes.len()).sum::<usize>(), "tab_count": space.tabs.len() })
}

fn tab(space: &Space, tab: &Tab) -> Value {
    let number = space.tabs.iter().position(|t| t.id == tab.id).unwrap_or(0) + 1;
    json!({ "tab_id": tab.id, "workspace_id": space.id, "number": number, "label": tab.name.clone().unwrap_or_else(|| number.to_string()), "pane_count": tab.panes.len() })
}

fn pane(space: &Space, tab: &Tab, id: &str, pane: &Pane) -> Value {
    json!({ "pane_id": id, "terminal_id": pane.terminal, "workspace_id": space.id, "tab_id": tab.id, "label": space.pane_name(pane), "cwd": pane.cwd.as_ref().unwrap_or(&space.cwd) })
}

/// What a write of the layout is for hooks, in the words of `apollo-hooks`.
fn changes(Before { layout: before, ended }: &Before, after: &Layout) -> Vec<Event> {
    let mut events = Vec::new();
    let (spaces, tabs) = (|l: &Layout| l.workspaces.iter().map(|s| s.id.clone()).collect::<Vec<_>>(), |s: &Space| s.tabs.iter().map(|t| t.id.clone()).collect::<Vec<_>>());
    let space_of = |l: &'_ Layout, id: &str| l.workspaces.iter().find(|s| s.id == id).cloned();
    // Where a pane that is there now was before: in another workspace it got another id.
    let old_id = |id: &str| after.moved.iter().find(|(old, new)| new.as_str() == id && !before.moved.contains_key(*old)).map(|(old, _)| old.clone());
    for space in &after.workspaces {
        let Some(old) = space_of(before, &space.id) else { events.push(event("workspace_created", json!({ "workspace": workspace(after, &space.id) }))); continue };
        if old.name != space.name { events.push(event("workspace_renamed", json!({ "workspace_id": space.id, "label": space.shown_name() }))); }
        if old.cwd != space.cwd || old.worktree != space.worktree { events.push(event("workspace_updated", json!({ "workspace": workspace(after, &space.id) }))); }
    }
    for space in &after.workspaces {
        let old = space_of(before, &space.id);
        for one in &space.tabs {
            match old.as_ref().and_then(|s| s.tabs.iter().find(|t| t.id == one.id)) {
                None => events.push(event("tab_created", json!({ "tab": tab(space, one) }))),
                Some(was) if was.name != one.name => events.push(event("tab_renamed", json!({ "tab_id": one.id, "workspace_id": space.id, "label": tab(space, one)["label"] }))),
                Some(_) => {}
            }
        }
        if let Some(old) = &old && let Some((moved, at)) = moved(&tabs(old), &tabs(space)) {
            events.push(event("tab_moved", json!({ "tab_id": moved, "workspace_id": space.id, "insert_index": at, "tabs": space.tabs.iter().map(|t| tab(space, t)).collect::<Vec<_>>() })));
        }
    }
    let mut stays = HashSet::new();
    for (space, one, id, content) in after.panes() {
        let was = old_id(id).unwrap_or_else(|| id.to_owned());
        match before.panes().find(|(_, _, old, _)| **old == was) {
            None => events.push(event("pane_created", json!({ "pane": pane(space, one, id, content) }))),
            Some((from, tab_before, ..)) => {
                stays.insert(was.clone());
                if tab_before.id == one.id { continue; }
                let gone = (!after.workspaces.iter().any(|s| s.tabs.iter().any(|t| t.id == tab_before.id))).then(|| tab_before.id.clone());
                events.push(event("pane_moved", json!({ "previous_pane_id": was, "previous_workspace_id": from.id, "previous_tab_id": tab_before.id, "pane": pane(space, one, id, content), "closed_tab_id": gone })));
            }
        }
    }
    for (space, _, id, content) in before.panes() {
        // One whose program ended by itself did exit: the script hears that from the core. One that is in the
        // background now, or that another client only had here, was not closed either.
        let closed = content.terminal.as_ref().is_none_or(|t| !ended.contains(t) && after.closing.contains_key(t) && !before.closing.contains_key(t));
        if closed && !stays.contains(id) { events.push(event("pane_closed", json!({ "pane_id": id, "workspace_id": space.id }))); }
    }
    for space in &before.workspaces {
        let now = space_of(after, &space.id);
        for one in &space.tabs {
            if now.as_ref().is_none_or(|s| s.tabs.iter().all(|t| t.id != one.id)) { events.push(event("tab_closed", json!({ "tab_id": one.id, "workspace_id": space.id }))); }
        }
        if now.is_none() { events.push(event("workspace_closed", json!({ "workspace_id": space.id, "workspace": workspace(before, &space.id) }))); }
    }
    if let Some((moved, at)) = moved(&spaces(before), &spaces(after)) {
        events.push(event("workspace_moved", json!({ "workspace_id": moved, "insert_index": at, "workspaces": after.workspaces.iter().map(|s| workspace(after, &s.id)).collect::<Vec<_>>() })));
    }
    events
}

/// The one whose place among the others changed, and its place now. Those that came or went count not.
fn moved(before: &[String], after: &[String]) -> Option<(String, usize)> {
    let old: Vec<_> = before.iter().filter(|id| after.contains(id)).collect();
    let new: Vec<_> = after.iter().filter(|id| before.contains(id)).collect();
    let without = |list: &[&String], id: &String| list.iter().filter(|one| **one != id).map(|one| (*one).clone()).collect::<Vec<_>>();
    if old == new { return None; }
    let id = new.iter().find(|id| without(&old, id) == without(&new, id)).or(new.iter().zip(&old).find(|(a, b)| a != b).map(|(a, _)| a))?;
    Some(((*id).clone(), after.iter().position(|one| one == *id)?))
}

#[cfg(test)]
mod tests {
    use super::*;
    use apollo_layout::{Intent, Pane, Spot, Split, What, Writer};

    fn told(before: &Before, after: &Layout) -> Vec<String> {
        changes(before, after).iter().map(|e| {
            let data = &e.event["data"];
            assert_eq!(e.event["event"], data["type"]);
            let id = ["pane", "tab", "workspace"].iter().find_map(|what| data[*what][format!("{what}_id")].as_str().or(data[format!("{what}_id")].as_str())).unwrap();
            format!("{} {id}", e.name())
        }).collect()
    }

    #[test]
    fn what_a_write_of_the_layout_is_for_hooks() {
        let by = || Writer { computer: "c".into(), pid: 1, started_ms: 1 };
        let mut layout = Layout::default();
        let mut step = |intents: Vec<Intent>| {
            let ended = intents.iter().filter_map(|i| if let Intent::Ended { terminal, .. } = i { Some(terminal.clone()) } else { None }).collect();
            let before = Before { layout: layout.clone(), ended };
            for intent in intents { layout = layout.apply(&intent).unwrap().layout; }
            told(&before, &layout)
        };
        let adopt = |terminal: &str, to: Spot| { let mut content = Pane::new(terminal.into()); content.cwd = Some("/src".into()); Intent::Adopt { terminal: terminal.into(), content: Box::new(content), to } };
        let space = |name: &str| Spot::NewWorkspace { cwd: "/src".into(), name: Some(name.into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None };
        let tab = || Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None };
        let beside = |pane: &str| Spot::Beside { pane: pane.into(), split: Split::Right, ratio: 0.5, before: false };
        assert_eq!(step(vec![adopt("t1", space("shop"))]), ["workspace.created w1", "tab.created w1:t1", "pane.created w1:p1"]);
        assert_eq!(step(vec![adopt("t2", tab()), adopt("t3", beside("w1:p1"))]), ["tab.created w1:t2", "pane.created w1:p3", "pane.created w1:p2"]);
        assert_eq!(step(vec![Intent::Rename { what: What::Tab("w1:t2".into()), name: Some("logs".into()) }, Intent::Rename { what: What::Workspace("w1".into()), name: Some("store".into()) }]), ["workspace.renamed w1", "tab.renamed w1:t2"]);
        assert_eq!(step(vec![Intent::MoveTab { tab: "w1:t2".into(), at: 0 }]), ["tab.moved w1:t2"]);
        // Its size or its name is nothing that a hook can be for.
        assert_eq!(step(vec![Intent::Rename { what: What::Pane("w1:p1".into()), name: Some("x".into()) }]), [""; 0]);
        assert_eq!(step(vec![adopt("t4", space("docs"))]), ["workspace.created w2", "tab.created w2:t1", "pane.created w2:p1"]);
        assert_eq!(step(vec![Intent::MoveWorkspace { workspace: "w2".into(), at: 0 }]), ["workspace.moved w2"]);
        // To another workspace: a new id, and the tab it leaves goes.
        assert_eq!(step(vec![Intent::MovePane { pane: "w1:p2".into(), to: beside("w2:p1") }]), ["pane.moved w2:p2", "tab.closed w1:t2"]);
        assert_eq!(step(vec![Intent::Close { what: What::Pane("w1:p3".into()), layout: None, named: None, by: by(), now_ms: 1 }]), ["pane.closed w1:p3"]);
        // Gone without an exit of its program, and its exit, which the core tells.
        assert_eq!(step(vec![Intent::Detach { pane: "w2:p2".into(), now_ms: 1 }]), [""; 0]);
        assert_eq!(step(vec![Intent::Ended { terminal: "t1".into(), kept: false, layout: None, by: by(), now_ms: 2 }]), ["tab.closed w1:t1", "workspace.closed w1"]);
        assert_eq!(step(vec![Intent::Close { what: What::Workspace("w2".into()), layout: None, named: None, by: by(), now_ms: 3 }]), ["pane.closed w2:p1", "tab.closed w2:t1", "workspace.closed w2"]);
    }

    #[test]
    fn the_hooks_of_every_mod_are_read_and_what_is_wrong_is_said() {
        let home = crate::test_tmp().join(format!("apollo-hooks-{}", std::process::id()));
        let mods = [("notes", Some("[[events]]\non = \"tab.created\"\ncommand = [\"echo\"]\n")), ("odd", Some("[[events]]\non = \"tab.created\"\n")), ("newer", Some("[[events]]\non = \"moon.rises\"\ncommand = [\"echo\"]\n")), ("plain", None)];
        for (name, text) in mods {
            std::fs::create_dir_all(home.join("mods").join(name)).unwrap();
            if let Some(text) = text { std::fs::write(home.join("mods").join(name).join(manifest::FILE), text).unwrap(); }
        }
        let read = asked(&home);
        assert!(!read.table.is_empty());
        assert_eq!(read.wrong.into_iter().collect::<Vec<_>>(), [
            ("newer".to_owned(), "apollo-plugin.toml: events[0].on: no event is called `moon.rises`".to_owned()),
            ("odd".to_owned(), "apollo-plugin.toml: events[0].command: it is missing".to_owned()),
        ]);
        std::fs::remove_dir_all(home.join("mods/notes")).unwrap();
        assert!(asked(&home).table.is_empty());
        std::fs::remove_dir_all(home).unwrap();
    }
}
