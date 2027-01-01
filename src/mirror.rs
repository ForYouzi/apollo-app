//! What only this window knows of the layouts: what is in front, the focus, the zoom.
use crate::{
    layout::Node,
    model::{Agent, Model, Recent},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct View {
    active: Option<String>,
    spaces: BTreeMap<String, Option<String>>,
    tabs: BTreeMap<String, TabView>,
    recent: Vec<Recent>,
    attention: BTreeMap<String, Seen>,
    /// What it was before programs ended a moment ago: a shutdown ends them, and they come back.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<Before>>,
}

/// Programs that end within this time of each other end for the same reason.
const TOGETHER_MS: u64 = 10_000;

#[derive(Clone, Serialize, Deserialize)]
pub struct Before {
    view: View,
    /// The space in front once they were gone: another one is the person's choice since.
    after: Option<String>,
    /// Their panes, and when the last one ended.
    #[serde(default)]
    gone: Vec<String>,
    #[serde(default)]
    last_ms: u64,
    /// The layout around the tabs with each terminal of its own that ended, and without it.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    slots: Vec<(String, Node, Node)>,
}

#[derive(Clone, Default, Serialize, Deserialize)]
struct TabView {
    focused: Option<String>,
    before: Vec<String>,
    zoomed: Option<String>,
    settled: Option<u64>,
}

#[derive(Clone, Serialize, Deserialize)]
struct Seen {
    word: Option<String>,
    seen: bool,
}

pub fn qualify(id: &str, machine: Option<&str>) -> String {
    machine.map_or_else(|| id.to_owned(), |m| format!("{m}/{id}"))
}

pub fn local<'a>(id: &'a str, machine: Option<&str>) -> &'a str {
    machine.and_then(|m| id.strip_prefix(m).and_then(|s| s.strip_prefix('/'))).unwrap_or(id)
}

impl Before {
    pub fn new(model: &Model, now_ms: u64) -> Box<Self> {
        Box::new(Self { view: View::capture(model), after: None, gone: Vec::new(), last_ms: now_ms, slots: Vec::new() })
    }

    /// The last one ended too long ago to have ended with the next one.
    pub fn is_old(&self, now_ms: u64) -> bool { now_ms.saturating_sub(self.last_ms) > TOGETHER_MS }

    /// The machine `old` is called `new`.
    pub fn renamed(&self, old: &str, new: &str) -> Self {
        let map = |id: &String| match id.split_once('/') { Some((m, rest)) if m == old => format!("{new}/{rest}"), _ => id.clone() };
        Self { view: self.view.renamed(old, new), after: self.after.as_ref().map(map), gone: self.gone.iter().map(map).collect(), slots: self.slots.clone(), ..*self }
    }

    /// One more pane is gone.
    pub fn went(&mut self, model: &Model, pane: &str, now_ms: u64) {
        (self.after, self.last_ms) = (model.active.clone(), now_ms);
        self.gone.push(pane.to_owned());
    }

    /// How many of them have no place now.
    pub fn missing(&self, model: &Model) -> usize { self.gone.iter().filter(|pane| model.tab_of(pane).is_none()).count() }

    pub fn slot_went(&mut self, terminal: String, with: Node, without: Node) { self.slots.push((terminal, with, without)); }

    /// Nothing in the layout around the tabs waits any more.
    pub fn is_whole(&self) -> bool { self.slots.is_empty() }

    /// The layout around the tabs with this terminal in its place, if nothing else changed there.
    pub fn slot_back(&mut self, now: &Node, live: impl Fn(&str) -> bool) -> Option<Node> {
        self.slots.pop_if(|(terminal, _, without)| without == now && live(terminal)).map(|(_, with, _)| with)
    }

    /// Panes of a machine are back: its tabs show what they showed, and the space that was in front
    /// is there again unless the person went to another one since (`now`: the one in front then).
    pub fn show(&self, model: &mut Model, machine: Option<&str>, now: &Option<String>) {
        let mut view = self.view.clone();
        if *now != self.after { view.active = None; }
        view.apply_machine(model, machine);
    }
}

impl View {
    pub fn capture(model: &Model) -> Self {
        Self {
            active: model.active.clone(),
            recent: model.recent.clone(),
            spaces: model.spaces.iter().map(|s| (s.id.clone(), s.active.clone())).collect(),
            tabs: model.tabs().map(|t| (t.id.clone(), TabView { focused: t.focused.clone(), before: t.before.clone(), zoomed: t.zoomed.clone(), settled: t.settled })).collect(),
            attention: model.agents.iter().map(|(a, s)| (a.clone(), Seen { word: s.word.clone(), seen: s.seen })).collect(),
            before: None,
        }
    }

    /// Restore saved choices when a machine's first document arrives, without
    /// resetting choices already made on other machines during startup.
    pub fn apply_machine(&self, model: &mut Model, machine: Option<&str>) {
        let mut merged = Self::capture(model);
        for space in model.spaces.iter().filter(|s| s.machine.as_deref() == machine) {
            if let Some(active) = self.spaces.get(&space.id) {
                merged.spaces.insert(space.id.clone(), active.clone());
            }
            for tab in &space.tabs {
                if let Some(view) = self.tabs.get(&tab.id) {
                    merged.tabs.insert(tab.id.clone(), view.clone());
                }
            }
            if self.active.as_deref() == Some(&space.id) {
                merged.active = self.active.clone();
            }
        }
        for (address, seen) in &self.attention {
            if address.split_once('/').map(|(m, _)| m) == machine {
                merged.attention.insert(address.clone(), seen.clone());
            }
        }
        if machine.is_none() {
            merged.recent = self.recent.clone();
        }
        merged.apply(model);
        for (address, seen) in &self.attention {
            if address.split_once('/').map(|(m, _)| m) == machine
                && let Some(agent) = model.agents.get_mut(address)
                && agent.word == seen.word
            {
                agent.seen = seen.seen;
            }
        }
    }

    pub fn preserve_unloaded(&mut self, saved: &Self, loaded: impl Fn(Option<&str>) -> bool) {
        let unloaded = |id: &str| !loaded(id.split_once('/').map(|(m, _)| m));
        self.spaces.extend(saved.spaces.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.tabs.extend(saved.tabs.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
        self.attention.extend(saved.attention.iter().filter(|(id, _)| unloaded(id)).map(|(id, v)| (id.clone(), v.clone())));
    }

    /// The same choices once `old` is called `new`: its ids and addresses start with its name.
    pub fn renamed(&self, old: &str, new: &str) -> Self {
        let map = |s: &str| match s.split_once('/') {
            Some((machine, rest)) if machine == old => format!("{new}/{rest}"),
            _ => s.to_owned(),
        };
        let mut view = self.clone();
        view.active = view.active.as_deref().map(map);
        view.spaces = self.spaces.iter().map(|(id, active)| (map(id), active.as_deref().map(map))).collect();
        view.tabs = self.tabs.iter().map(|(id, t)| (map(id), TabView {
            focused: t.focused.as_deref().map(map), before: t.before.iter().map(|id| map(id)).collect(), zoomed: t.zoomed.as_deref().map(map), settled: t.settled,
        })).collect();
        view.attention = self.attention.iter().map(|(a, s)| (map(a), s.clone())).collect();
        view.before = self.before.as_ref().map(|b| Box::new(b.renamed(old, new)));
        view
    }

    pub fn apply(&self, model: &mut Model) {
        for s in &mut model.spaces {
            s.active = self.spaces.get(&s.id).cloned().flatten().filter(|id| s.tab(id).is_some()).or_else(|| s.tabs.first().map(|t| t.id.clone()));
            for t in &mut s.tabs {
                if let Some(v) = self.tabs.get(&t.id) {
                    t.focused = v.focused.clone().filter(|id| t.root.find(id).is_some());
                    t.zoomed = v.zoomed.as_ref().filter(|id| t.root.panes().len() >= 2 && t.root.find(id).is_some()).cloned();
                    t.before = v.before.iter().filter(|id| t.root.find(id).is_some()).cloned().collect();
                    t.settled = v.settled;
                }
                if t.focused.is_none() {
                    t.focused = t.root.panes().first().map(|n| n.id.clone());
                }
            }
        }
        model.active = self.active.clone().filter(|id| model.space(id).is_some_and(|space| !space.elsewhere)).or_else(|| model.spaces.iter().find(|s| !s.elsewhere).map(|s| s.id.clone()));
        model.recent = self.recent.clone();
        for (a, s) in &self.attention {
            model.agents.entry(a.clone()).or_insert_with(|| Agent { word: s.word.clone(), seen: s.seen, ..Default::default() });
        }
    }
}

