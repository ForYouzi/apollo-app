//! What was seen last of each other machine. It is kept with the window, so that after a start one that is
//! away still shows its spaces, and what runs there. Only to look at: nothing of it goes to a core. And
//! only what is drawn is kept: the command of a program can hold a password, and so can any field that
//! this app doesn't know, and the title that a program gave itself.
use super::*;
use crate::{layout::Size, mirror::{local, qualify}};
use apollo_layout::{Extra, Group, Layout, Pane, Shown, Shows, Space, Tab, Tree};
use serde::{Deserialize, Serialize};

/// `seen.json` is another one: the mods that the person has seen.
const FILE: &str = "machines-seen.json";

/// Ids and addresses in it are those of that machine, as it can get another name meanwhile.
#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub(super) struct Seen {
    layout: Value,
    names: std::collections::BTreeMap<String, model::Names>,
    agents: std::collections::BTreeMap<String, SeenAgent>,
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
struct SeenAgent { app: Option<String>, word: Option<String> }

pub(super) type AllSeen = std::collections::BTreeMap<String, Seen>;

/// Written again at once: an earlier build kept more in it. One that can't be read goes.
pub(super) fn load() -> AllSeen {
    let path = file(FILE);
    let Ok(bytes) = std::fs::read(&path) else { return AllSeen::default() };
    let Ok(mut all) = serde_json::from_slice::<AllSeen>(&bytes) else {
        remove(&path);
        return AllSeen::default();
    };
    for seen in all.values_mut() {
        let agents = std::mem::take(&mut seen.agents);
        seen.names = std::mem::take(&mut seen.names).into_iter().map(|(id, names)| { let kept = names_kept(&names, agents.get(&id)); (id, kept) }).collect();
        seen.agents = agents;
        seen.layout = Layout::read(seen.layout.take()).map_or(Value::Null, |layout| json!(shown_only(&layout)));
    }
    if !write(&all) { remove(&path); }
    all
}

fn remove(path: &std::path::Path) { if let Err(e) = std::fs::remove_file(path) { logs::error!("cannot remove {FILE}: {}", logs::why(&e)); } }

fn write(all: &AllSeen) -> bool {
    let path = file(FILE);
    let result = crate::persist::write_private(&path, serde_json::to_string(all).unwrap_or_default() + "\n");
    logs::written(&path, &result);
    result.is_ok()
}

/// Only a name that a person gave. Any other can come from what the program does: then it is called after the agent and its folder.
fn names_kept(names: &model::Names, agent: Option<&SeenAgent>) -> model::Names {
    let short = if names.given { names.short.clone() } else {
        agent.and_then(|agent| agent.app.as_deref()).map(crate::programs::name).or_else(|| Some(names.folder.clone()).filter(|folder| !folder.is_empty())).unwrap_or_else(|| "Terminal".into())
    };
    let agent = if names.given { names.agent.clone() } else { names.workspace.as_ref().map_or_else(|| short.clone(), |space| format!("{space} \u{b7} {short}")) };
    model::Names { agent, short, given: names.given, tab: None, workspace: names.workspace.clone(), folder: names.folder.clone(), cwd: names.cwd.clone() }
}

/// What the window draws of a layout. Each field is named here: one that isn't is not kept.
fn shown_only(layout: &Layout) -> Layout {
    Layout { workspaces: layout.workspaces.iter().map(space).collect(), ..Layout::default() }
}

fn space(from: &Space) -> Space {
    let group = from.group().map_or(Value::Null, |group| json!(Group { extra: Extra::new(), ..group }));
    Space { name: from.name.clone(), group, tabs: from.tabs.iter().map(tab).collect(), ..Space::new(from.id.clone(), from.cwd.clone()) }
}

fn tab(from: &Tab) -> Tab {
    Tab {
        // One that it got by itself is called after its program.
        id: from.id.clone(), name: from.name.clone().filter(|_| !from.automatic), automatic: false, asked_for: None, root: from.root.clone(),
        layout: tree(&from.layout), panes: from.panes.iter().map(|(id, one)| (id.clone(), pane(one))).collect(), extra: Extra::new(),
    }
}

fn tree(from: &Tree) -> Tree {
    match from {
        Tree::Pane { pane, extra } => Tree::Pane { pane: pane.clone(), extra: sizes(extra) },
        Tree::Split { split, ratio, first, second, extra } => Tree::Split { split: *split, ratio: *ratio, first: Box::new(tree(first)), second: Box::new(tree(second)), extra: sizes(extra) },
    }
}

/// Of the look that this app gave a part: how large it is, and whether its panes lie on each other.
fn sizes(extra: &Extra) -> Extra {
    let (Some(look), mut kept) = (extra.get("app"), serde_json::Map::new()) else { return Extra::new() };
    if let Ok(size) = Size::deserialize(&look["size"]) { kept.insert("size".into(), json!(size)); }
    if look["gap"].is_number() { kept.insert("gap".into(), look["gap"].clone()); }
    if look["type"] == "stack" { kept.insert("type".into(), "stack".into()); }
    if kept.is_empty() { Extra::new() } else { Extra::from_iter([("app".to_owned(), Value::Object(kept))]) }
}

/// The panel of a mod without what it was opened with.
fn pane(from: &Pane) -> Pane {
    let app = from.shows().map(|shows| json!({ "shows": Shows { extra: Extra::new(), ..shows } }))
        .or_else(|| Some(json!({ "mod": from.app.as_ref()?["mod"].as_str()? })));
    let shown = from.shown().map(|shown| ("shown".to_owned(), json!(Shown { extra: Extra::new(), ..shown })));
    Pane { terminal: from.terminal.clone(), app, number: from.number, label: from.label.clone(), extra: shown.into_iter().collect(), ..Pane::default() }
}

impl AppWindow {
    /// As it is now, by the id of each machine. One that is away stays as it was.
    pub(super) fn save_seen(&mut self) {
        if self.machine_names.is_empty() { return; }
        let before = self.seen_last.clone();
        self.seen_last.retain(|id, _| self.machine_names.contains_key(id));
        for (machine, slot) in self.documents.iter().filter(|(machine, slot)| !machine.is_empty() && slot.known && slot.available) {
            let on = Some(machine.as_str());
            // Its own programs, wherever they are seen. A tab there can show some of other machines.
            let there: Vec<_> = slot.shared.layout().terminals().into_iter().map(|t| qualify(t, on)).collect();
            let id = |address: &String| local(address, on).to_owned();
            let agents: std::collections::BTreeMap<_, _> = there.iter().filter(|t| self.model.status(t).is_some()).filter_map(|t| Some((id(t), self.model.agents.get(t).map(|a| SeenAgent { app: a.app.clone(), word: a.word.clone() })?))).collect();
            let seen = Seen {
                layout: json!(shown_only(slot.shared.layout())),
                names: there.iter().filter_map(|t| Some((id(t), names_kept(self.model.names.get(t)?, agents.get(&id(t)))))).collect(),
                agents,
            };
            self.seen_last.insert(self.sure(machine), seen);
        }
        if self.seen_last != before { write(&self.seen_last); }
    }

    /// A machine that was not read since the start shows what was there last.
    pub(super) fn show_seen(&mut self, machine: &str) -> bool {
        let Some(slot) = self.documents.get(machine).filter(|slot| !slot.known && slot.seen.is_none()) else { return false };
        // Connected, it says itself in a moment.
        if slot.connected { return false; }
        let Some(seen) = self.seen_last.get(&self.sure(machine)).cloned() else { return false };
        let Ok(layout) = Layout::read(seen.layout) else { return false };
        let on = Some(machine);
        self.documents.get_mut(machine).unwrap().seen = Some(layout);
        self.show_layouts(on);
        if let Some(view) = &self.initial_view { view.apply_machine(&mut self.model, on); }
        for (terminal, names) in seen.names { self.model.names.entry(qualify(&terminal, on)).or_insert(names); }
        for (terminal, agent) in seen.agents {
            self.model.agents.entry(qualify(&terminal, on)).or_insert(model::Agent { app: agent.app, word: agent.word, running: true, seen: true, ..Default::default() });
        }
        true
    }
}
