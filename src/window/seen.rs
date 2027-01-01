//! What was seen last of each other machine. It is kept with the window, so that after a start one that is
//! away still shows its spaces, and what runs there. Only to look at: nothing of it goes to a core.
use super::*;
use crate::mirror::{local, qualify};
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

pub(super) fn load() -> AllSeen { std::fs::read_to_string(file(FILE)).ok().and_then(|text| serde_json::from_str(&text).ok()).unwrap_or_default() }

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
            let seen = Seen {
                layout: json!(slot.shared.layout()),
                names: there.iter().filter_map(|t| Some((id(t), self.model.names.get(t)?.clone()))).collect(),
                agents: there.iter().filter(|t| self.model.status(t).is_some()).filter_map(|t| Some((id(t), self.model.agents.get(t).map(|a| SeenAgent { app: a.app.clone(), word: a.word.clone() })?))).collect(),
            };
            self.seen_last.insert(self.sure(machine), seen);
        }
        if self.seen_last != before { let _ = write_atomic(&file(FILE), &(serde_json::to_string(&self.seen_last).unwrap_or_default() + "\n")); }
    }

    /// A machine that was not read since the start shows what was there last.
    pub(super) fn show_seen(&mut self, machine: &str) -> bool {
        let Some(slot) = self.documents.get(machine).filter(|slot| !slot.known && slot.seen.is_none()) else { return false };
        // Connected, it says itself in a moment.
        if slot.connected { return false; }
        let Some(seen) = self.seen_last.get(&self.sure(machine)).cloned() else { return false };
        let Ok(layout) = apollo_layout::Layout::read(seen.layout) else { return false };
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
