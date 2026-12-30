//! Machine-owned layout documents and this screen's private view.
use crate::{
    layout::{Content, Kind, Node},
    model::{Agent, Model, Recent, Space, Tab},
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Document {
    #[serde(default)]
    pub spaces: Vec<SharedSpace>,
    /// Oldest first.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub ended: Vec<Ended>,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    pub rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SharedSpace {
    id: String,
    name: String,
    folder: String,
    tabs: Vec<SharedTab>,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
struct SharedTab {
    #[serde(default)]
    id: String,
    #[serde(default)]
    name: String,
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    automatic: bool,
    #[serde(default = "empty_root")]
    root: Node,
    /// Fields this build doesn't read, kept so a newer build's survive this one's write.
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// A terminal whose program ended by itself, and where its pane was. When the computer shuts down a
/// shell can end before the core does, which looks like any other end; the core has it again at the
/// next start, and then it gets its place back (`put_back`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Ended {
    pub terminal: String,
    #[serde(default)]
    at_ms: u64,
    /// Its space with its tab only, as that was with the pane, and where both stood.
    space: SharedSpace,
    #[serde(default)]
    space_at: usize,
    #[serde(default)]
    tab_at: usize,
    #[serde(flatten)]
    rest: serde_json::Map<String, serde_json::Value>,
}

/// The core takes back only what ended this long before it, and a little more.
const ENDED_MS: u64 = 10_000;

fn empty_root() -> Node {
    Node::container("", crate::layout::Axis::Row, vec![])
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct View {
    active: Option<String>,
    spaces: BTreeMap<String, Option<String>>,
    tabs: BTreeMap<String, TabView>,
    recent: Vec<Recent>,
    attention: BTreeMap<String, Seen>,
    /// What it was before programs ended a moment ago: they may come back (`put_back`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub before: Option<Box<Before>>,
}

#[derive(Clone, Serialize, Deserialize)]
pub struct Before {
    view: View,
    /// The space in front once they were gone: another one is the person's choice since.
    after: Option<String>,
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

fn map_node(node: &mut Node, map: &impl Fn(&str) -> String) {
    node.id = map(&node.id);
    match &mut node.kind {
        Kind::Block { content: Content::Terminal { terminal } } => *terminal = map(terminal),
        Kind::Stack { active: Some(active), .. } => *active = map(active),
        _ => {}
    }
    for float in &mut node.floating {
        float.id = map(&float.id);
        if let Content::Terminal { terminal } = &mut float.content {
            *terminal = map(terminal);
        }
    }
    if let Some(children) = node.children_mut() {
        for child in children {
            map_node(child, map);
        }
    }
}

fn shared_tab(t: &Tab, map: &impl Fn(&str) -> String) -> SharedTab {
    let mut root = t.root.clone();
    map_node(&mut root, map);
    SharedTab { id: map(&t.id), name: t.name.clone(), automatic: t.automatic, root, rest: t.rest.clone() }
}

fn tab(t: &SharedTab, map: &impl Fn(&str) -> String) -> Tab {
    let mut root = t.root.clone();
    map_node(&mut root, map);
    Tab { id: map(&t.id), name: t.name.clone(), automatic: t.automatic, root, focused: None, before: vec![], zoomed: None, settled: None, rest: t.rest.clone() }
}

fn machine_of(address: &str) -> Option<&str> {
    address.split_once('/').map(|(m, _)| m)
}

/// Whether a program ended by itself a moment ago.
pub fn just_ended(model: &Model, now_ms: u64) -> bool {
    model.ended.iter().any(|e| now_ms.abs_diff(e.at_ms) < ENDED_MS)
}

/// The program of this pane ended by itself: remembers its place, before it goes. `live`: whether
/// the core has a terminal now.
pub fn note_ended(model: &mut Model, pane: &str, now_ms: u64, live: impl Fn(&str) -> bool) {
    let (Some(terminal), Some(space), Some(t)) = (model.address_of(pane), model.space_of(pane), model.tab_of(pane)) else { return };
    let machine = space.machine.as_deref();
    let map = |s: &str| local(s, machine).to_owned();
    let ended = Ended {
        at_ms: now_ms,
        space_at: model.spaces.iter().filter(|s| s.machine == space.machine).position(|s| s.id == space.id).unwrap_or(0),
        tab_at: space.tabs.iter().position(|x| x.id == t.id).unwrap_or(0),
        space: SharedSpace { id: map(&space.id), name: space.name.clone(), folder: space.folder.clone(), tabs: vec![shared_tab(t, &map)], rest: space.rest.clone() },
        terminal: terminal.clone(),
        rest: Default::default(),
    };
    // Whoever is still gone after that ended for good.
    model.ended.retain(|e| e.terminal != terminal && (live(&e.terminal) || now_ms.abs_diff(e.at_ms) < ENDED_MS));
    model.ended.push(ended);
}

/// The core has this terminal again: its pane is where it was, in the tab and the space it was in,
/// also when those went with it. Of several, the one that ended last comes first, so that each finds
/// its tab as it was. False: nothing is known of it.
pub fn put_back(model: &mut Model, terminal: &str) -> bool {
    let Some(at) = model.ended.iter().rposition(|e| e.terminal == terminal) else { return false };
    let Ended { space, space_at, tab_at, .. } = model.ended.remove(at);
    let machine = machine_of(terminal);
    let map = |s: &str| qualify(s, machine);
    let Some(mut was) = space.tabs.first().map(|t| tab(t, &map)) else { return false };
    let is_it = |n: &&Node| n.terminal() == Some(terminal);
    let Some(pane) = was.root.panes().into_iter().find(is_it).map(|n| n.id.clone()) else { return false };
    let now = model.tab(&was.id).map(|t| t.root.panes().into_iter().cloned().collect::<Vec<_>>()).unwrap_or_default();
    if model.tabs().any(|t| t.root.find(&pane).is_some()) || now.iter().any(|n| was.root.find(&n.id).is_none()) {
        return false; // The tab got another pane since: its old order means nothing any more.
    }
    // Everything where it was, without the panes that are not there.
    for id in was.root.panes().into_iter().map(|n| n.id.clone()).collect::<Vec<_>>() {
        match now.iter().find(|n| n.id == id) {
            // It may have another name or program by now.
            Some(n) => { let old = was.root.find_mut(&id).unwrap(); *old = Node { size: old.size, ..n.clone() }; }
            None if id != pane => { was.root.remove(&id); }
            None => {}
        }
    }
    let id = map(&space.id);
    if let Some(tab) = model.tab_mut(&was.id) {
        tab.root = was.root;
    } else if let Some(space) = model.space_mut(&id) {
        was.focused = Some(pane);
        space.tabs.insert(tab_at.min(space.tabs.len()), was);
    } else {
        was.focused = Some(pane);
        model.recent.retain(|r| r.name != space.name || r.folder != space.folder);
        let first = model.spaces.iter().position(|s| s.machine.as_deref() == machine).unwrap_or(model.spaces.len());
        let count = model.spaces.iter().filter(|s| s.machine.as_deref() == machine).count();
        let active = Some(was.id.clone());
        model.spaces.insert(first + space_at.min(count), Space { id: id.clone(), name: space.name, folder: space.folder, machine: machine.map(str::to_owned), active, tabs: vec![was], rest: space.rest });
        model.order_spaces();
        model.active.get_or_insert_with(|| id.clone());
    }
    model.number_panes(&id);
    true
}

impl Document {
    /// Whether both show the same.
    pub fn same_layout(&self, other: &Self) -> bool {
        self.spaces == other.spaces && self.rest == other.rest
    }

    /// Numbers for panes from before they had any. Done as it is read, so that every window has the
    /// same ones and none has to write them.
    pub fn number_panes(&mut self) {
        for space in &mut self.spaces { crate::layout::number_panes(space.tabs.iter_mut().map(|t| &mut t.root)); }
    }

    pub fn capture(model: &Model, machine: Option<&str>) -> Self {
        let map = |s: &str| local(s, machine).to_owned();
        Self {
            spaces: model
                .spaces
                .iter()
                .filter(|s| s.machine.as_deref() == machine)
                .map(|s| SharedSpace {
                    id: map(&s.id),
                    name: s.name.clone(),
                    folder: s.folder.clone(),
                    tabs: s
                        .tabs
                        .iter()
                        .map(|t| shared_tab(t, &map))
                        .collect(),
                    rest: s.rest.clone(),
                })
                .collect(),
            ended: model.ended.iter().filter(|e| machine_of(&e.terminal) == machine).map(|e| Ended { terminal: map(&e.terminal), ..e.clone() }).collect(),
            rest: Default::default(),
        }
    }

    pub fn replace(&self, model: &mut Model, machine: Option<&str>) {
        let view = View::capture(model);
        let at = model.spaces.iter().position(|s| s.machine.as_deref() == machine).unwrap_or(model.spaces.len());
        model.spaces.retain(|s| s.machine.as_deref() != machine);
        let map = |s: &str| qualify(s, machine);
        let spaces = self.spaces.iter().map(|s| Space {
            id: map(&s.id),
            name: s.name.clone(),
            folder: s.folder.clone(),
            machine: machine.map(str::to_owned),
            active: None,
            tabs: s
                .tabs
                .iter()
                .map(|t| tab(t, &map))
                .collect(),
            rest: s.rest.clone(),
        });
        model.spaces.splice(at..at, spaces);
        model.ended.retain(|e| machine_of(&e.terminal) != machine);
        model.ended.extend(self.ended.iter().map(|e| Ended { terminal: map(&e.terminal), ..e.clone() }));
        model.order_spaces();
        view.apply(model);
    }
}

impl Before {
    pub fn new(model: &Model) -> Box<Self> {
        Box::new(Self { view: View::capture(model), after: None, slots: Vec::new() })
    }

    /// The machine `old` is called `new`.
    pub fn renamed(&self, old: &str, new: &str) -> Self {
        let after = self.after.as_ref().map(|id| match id.split_once('/') { Some((m, rest)) if m == old => format!("{new}/{rest}"), _ => id.clone() });
        Self { view: self.view.renamed(old, new), after, slots: self.slots.clone() }
    }

    /// One more pane is gone.
    pub fn went(&mut self, model: &Model) { self.after = model.active.clone(); }

    pub fn slot_went(&mut self, terminal: String, with: Node, without: Node) { self.slots.push((terminal, with, without)); }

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

    /// A machine got another name: its spaces, and what is shown of them, stay as they are.
    pub fn rename_machine(model: &mut Model, old: &str, new: &str) {
        let (view, document) = (Self::capture(model).renamed(old, new), Document::capture(model, Some(old)));
        model.spaces.retain(|s| s.machine.as_deref() != Some(old));
        model.ended.retain(|e| machine_of(&e.terminal) != Some(old));
        model.agents = std::mem::take(&mut model.agents).into_iter().map(|(address, agent)| match address.split_once('/') {
            Some((machine, rest)) if machine == old => (format!("{new}/{rest}"), agent),
            _ => (address, agent),
        }).collect();
        document.replace(model, Some(new));
        view.apply(model);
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
        model.active = self.active.clone().filter(|id| model.space(id).is_some()).or_else(|| model.spaces.first().map(|s| s.id.clone()));
        model.recent = self.recent.clone();
        for (a, s) in &self.attention {
            model.agents.entry(a.clone()).or_insert_with(|| Agent { word: s.word.clone(), seen: s.seen, ..Default::default() });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::layout::Axis;
    fn model() -> Model {
        let mut m = Model::default();
        m.add_space("s", "work", "/work", Tab::new("t", "task", "p", "t1"));
        m
    }
    #[test]
    fn focus_zoom_and_settle_are_private() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        let before = Document::capture(&m, None);
        assert!(m.toggle_zoom("p"));
        m.settle("t", 12);
        assert_eq!(before, Document::capture(&m, None));
        let view = View::capture(&m);
        let mut other = Model::default();
        before.replace(&mut other, None);
        assert_eq!(other.tab("t").unwrap().zoomed, None);
        view.apply(&mut other);
        assert_eq!(other.tab("t").unwrap().zoomed.as_deref(), Some("p"));
        assert_eq!(other.tab("t").unwrap().settled, Some(12));
    }
    #[test]
    fn a_pane_name_reaches_every_window() {
        // pane.rename sets the pane node's title; another window reads the shared document.
        let mut m = model();
        m.tab_mut("t").unwrap().root.find_mut("p").unwrap().title = Some("login fix".into());
        let sent = serde_json::to_string(&Document::capture(&m, None)).unwrap();
        let mut other = Model::default();
        serde_json::from_str::<Document>(&sent).unwrap().replace(&mut other, None);
        assert_eq!(other.tab("t").unwrap().root.find("p").unwrap().title.as_deref(), Some("login fix"));
        // A cleared name clears there too.
        m.tab_mut("t").unwrap().root.find_mut("p").unwrap().title = None;
        Document::capture(&m, None).replace(&mut other, None);
        assert_eq!(other.tab("t").unwrap().root.find("p").unwrap().title, None);
    }
    #[test]
    fn a_document_from_before_pane_numbers_gets_the_same_ones_everywhere_and_is_not_written_for_them() {
        let pane = |id: &str| serde_json::json!({"id":id,"type":"block","content":{"terminal":id}});
        let tab = |id: &str, panes: Vec<serde_json::Value>| serde_json::json!({"id":id,"name":"","root":{"id":id,"type":"row","children":panes}});
        let mut numbered = pane("c");
        numbered["number"] = 1.into();
        let mut twice = numbered.clone();
        twice["id"] = "d".into();
        let old = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","tabs":[tab("t", vec![pane("a"), pane("b")]), tab("u", vec![numbered, twice])]}]});
        let read = || { let mut d: Document = serde_json::from_value(old.clone()).unwrap(); d.number_panes(); d };
        let mut m = Model::default();
        read().replace(&mut m, Some("mac"));
        assert_eq!(m.tabs().flat_map(|t| t.root.panes()).map(|p| (p.id.as_str(), p.number.unwrap())).collect::<Vec<_>>(), [("mac/a", 2), ("mac/b", 3), ("mac/c", 1), ("mac/d", 4)]);
        // What a window has is what it read: nothing to write, and nothing to fight about.
        assert_eq!(Document::capture(&m, Some("mac")), read());
        // The next real change takes them along.
        m.remove_pane("mac/b");
        let written = serde_json::to_value(Document::capture(&m, Some("mac"))).unwrap();
        assert_eq!(written["spaces"][0]["tabs"][0]["root"]["children"][0]["number"], 2);
        assert_eq!(written["spaces"][0]["tabs"][1]["root"]["children"][1]["number"], 4);
    }
    /// Three spaces; the one in the middle has splits with sizes, names, and a page beside a shell.
    fn day(machine: Option<&str>) -> Model {
        let id = |s: &str| qualify(s, machine);
        let mut m = Model::default();
        for (space, name) in [("a", "infra"), ("b", ""), ("c", "docs")] {
            m.add_space(&id(space), name, &format!("/code/{space}"), Tab::new(&id(&format!("{space}1")), "", &id(&format!("{space}p")), &id(&format!("{space}t"))));
            m.space_mut(&id(space)).unwrap().machine = machine.map(str::to_owned);
        }
        m.split(&id("bp"), Axis::Row, &id("bp2"), &id("bt2"));
        m.split(&id("bp2"), Axis::Column, &id("bp3"), &id("bt3"));
        m.split_with(&id("bp3"), Axis::Row, Node::block(id("files"), Content::Mod { name: "files".into(), props: serde_json::Value::Null }));
        let root = &mut m.tab_mut(&id("b1")).unwrap().root;
        root.find_mut(&id("bp")).unwrap().size = Some(crate::layout::Size::Weight { weight: 0.7 });
        root.find_mut(&id("bp3")).unwrap().title = Some("logs".into());
        m.add_tab(&id("b"), Tab::new(&id("b2"), "tests", &id("bp4"), &id("bt4")));
        m.split(&id("bp4"), Axis::Row, &id("bp5"), &id("bt5"));
        m
    }

    #[test]
    fn what_was_in_front_is_there_again_unless_the_person_went_elsewhere() {
        let was = || { let mut m = day(None); m.focus_pane("bp5"); m.active = Some("b".into()); m };
        let shown = |m: &Model| (m.active.clone().unwrap(), m.space("b").unwrap().active.clone().unwrap(), m.tab("b2").unwrap().focused.clone().unwrap());
        for elsewhere in [false, true] {
            let mut m = was();
            let mut before = Before::new(&m);
            for t in ["bt4", "bt5", "bt", "bt2", "bt3"] { ends(&mut m, t, 1); before.went(&m); }
            // In view.json, for the next window.
            let mut before: Before = serde_json::from_str(&serde_json::to_string(&before).unwrap()).unwrap();
            if elsewhere { m.active = Some(if m.active.as_deref() == Some("a") { "c" } else { "a" }.into()); }
            let now = m.active.clone();
            all_back(&mut m);
            before.show(&mut m, None, &now);
            let (space, tab, pane) = shown(&was());
            assert_eq!(shown(&m), (if elsewhere { now.unwrap() } else { space }, tab, pane));
            let (with, without) = (m.tab("b1").unwrap().root.clone(), m.tab("b2").unwrap().root.clone());
            before.slot_went("lt".into(), with.clone(), without.clone());
            assert_eq!(before.slot_back(&without, |_| false), None);
            assert_eq!(before.slot_back(&with, |_| true), None, "it was changed since");
            assert_eq!(before.slot_back(&without, |t| t == "lt"), Some(with));
            assert_eq!(before.slot_back(&without, |_| true), None);
        }
    }

    fn ends(m: &mut Model, terminal: &str, at: u64) {
        let pane = m.pane_of(terminal).unwrap();
        note_ended(m, &pane, at, |_| false);
        m.remove_pane(&pane);
    }

    fn all_back(m: &mut Model) {
        for terminal in m.ended.iter().rev().map(|e| e.terminal.clone()).collect::<Vec<_>>() { assert!(put_back(m, &terminal), "{terminal}"); }
    }

    #[test]
    fn panes_whose_programs_a_shutdown_ended_first_are_back_where_they_were() {
        const ALL: [&str; 7] = ["at", "bt", "bt2", "bt3", "bt4", "bt5", "ct"];
        for machine in [None, Some("devbox")] {
            let was = Document::capture(&day(machine), machine);
            for turn in 0..ALL.len() {
                for back in [false, true] {
                    let mut order = ALL.map(|t| qualify(t, machine));
                    order.rotate_left(turn);
                    if back { order.reverse(); }
                    let mut m = Model::default();
                    was.replace(&mut m, machine);
                    // Some of them only: the others ran until the core ended.
                    for (i, terminal) in order.iter().enumerate().take(ALL.len() - turn / 2) { ends(&mut m, terminal, 1000 + i as u64); }
                    // Saved, and read by another window the next day.
                    let text = serde_json::to_string(&Document::capture(&m, machine)).unwrap();
                    let mut m = Model::default();
                    serde_json::from_str::<Document>(&text).unwrap().replace(&mut m, machine);
                    all_back(&mut m);
                    assert_eq!(Document::capture(&m, machine), was, "{order:?}");
                    assert!(m.recent.is_empty());
                }
            }
        }
    }

    #[test]
    fn a_pane_that_comes_back_leaves_what_changed_since() {
        let mut m = day(None);
        ends(&mut m, "bt2", 1);
        m.tab_mut("b1").unwrap().root.find_mut("bp").unwrap().title = Some("server".into());
        assert!(put_back(&mut m, "bt2"));
        assert_eq!(m.tab("b1").unwrap().root.find("bp").unwrap().title.as_deref(), Some("server"));
        assert!(!put_back(&mut m, "bt2"), "once");
        // Its tab has another pane by now: it is placed like any other.
        ends(&mut m, "bt2", 1);
        m.split("bp", Axis::Row, "new", "nt");
        let before = Document::capture(&m, None);
        assert!(!put_back(&mut m, "bt2"));
        assert_eq!((m.ended.len(), before.same_layout(&Document::capture(&m, None))), (0, true));
    }

    #[test]
    fn what_ended_for_good_is_forgotten_with_the_next_one() {
        let mut m = day(None);
        ends(&mut m, "at", 1_000);
        ends(&mut m, "bt", 1_000);
        ends(&mut m, "ct", 5_000);
        assert_eq!(m.ended.len(), 3);
        // The core has this one again: a window is about to put it back.
        note_ended(&mut m, "bp4", 60_000, |t| t == "at");
        assert_eq!(m.ended.iter().map(|e| e.terminal.as_str()).collect::<Vec<_>>(), ["at", "bt4"]);
        // Two windows see an end at different times: that alone is no other layout.
        let mut other = Document::capture(&m, None);
        other.ended.clear();
        assert!(other.same_layout(&Document::capture(&m, None)));
        View::rename_machine(&mut m, "x", "y");
        assert_eq!(m.ended.len(), 2);
    }

    #[test]
    fn a_single_pane_does_not_restore_zoom() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        assert!(m.toggle_zoom("p"));
        let saved = View::capture(&m);

        Document::capture(&model(), None).replace(&mut m, None);
        assert_eq!(m.tab("t").unwrap().zoomed, None);

        saved.apply_machine(&mut m, None);
        assert_eq!(m.tab("t").unwrap().zoomed, None);
    }
    #[test]
    fn remote_roundtrip_qualifies_only_identity_not_mod_props() {
        let mut m = model();
        m.split_with("p", Axis::Row, Node::block("mod", Content::Mod { name: "test".into(), props: serde_json::json!({"terminal":"t1"}) }));
        let doc = Document::capture(&m, None);
        doc.replace(&mut m, Some("mac"));
        assert_eq!(m.address_of("mac/p").as_deref(), Some("mac/t1"));
        assert_eq!(doc, Document::capture(&m, Some("mac")));
        assert!(m.space("s").is_some());
        assert!(m.space("mac/s").is_some());
    }
    #[test]
    fn a_renamed_machine_keeps_what_is_shown_of_it() {
        let mut m = model();
        Document::capture(&m, None).replace(&mut m, Some("lisbon"));
        m.split("lisbon/p", Axis::Row, "lisbon/p2", "lisbon/t2");
        assert!(m.toggle_zoom("lisbon/p"));
        m.active = Some("lisbon/s".into());
        m.set_word("lisbon/t1", Some("done".into()), None, false);
        m.agents.get_mut("lisbon/t1").unwrap().seen = false;
        let document = Document::capture(&m, Some("lisbon"));

        View::rename_machine(&mut m, "lisbon", "devbox");

        assert_eq!(m.active.as_deref(), Some("devbox/s"));
        assert_eq!(m.space("devbox/s").unwrap().machine.as_deref(), Some("devbox"));
        assert_eq!(m.tab("devbox/t").unwrap().zoomed.as_deref(), Some("devbox/p"));
        assert_eq!(m.address_of("devbox/p2").as_deref(), Some("devbox/t2"));
        assert!(!m.agents["devbox/t1"].seen);
        assert!(!m.agents.contains_key("lisbon/t1"), "a later rename back must not find what was true before");
        assert!(m.space("lisbon/s").is_none());
        assert!(m.space("s").is_some(), "other machines stay");
        assert_eq!(document, Document::capture(&m, Some("devbox")), "nothing to save: names are not in the document");
    }
    #[test]
    fn replacement_preserves_valid_view_and_falls_back_when_deleted() {
        let mut m = model();
        m.split("p", Axis::Row, "p2", "t2");
        let doc = Document::capture(&m, None);
        m.focus_pane("p");
        doc.replace(&mut m, None);
        assert_eq!(m.focused_pane().as_deref(), Some("p"));
        let mut other = model();
        other.remove_pane("p");
        Document::capture(&other, None).replace(&mut m, None);
        assert!(m.active_space().is_none());
    }
    #[test]
    fn late_remote_load_restores_only_that_machines_view() {
        let mut m = model();
        Document::capture(&m, None).replace(&mut m, Some("mac"));
        m.split("mac/p", Axis::Row, "mac/p2", "mac/t2");
        assert!(m.toggle_zoom("mac/p"));
        m.active = Some("mac/s".into());
        let saved = View::capture(&m);
        let doc = Document::capture(&m, Some("mac"));
        m.spaces.retain(|s| s.machine.is_none());
        m.active = Some("s".into());
        m.tab_mut("t").unwrap().settled = Some(42);
        doc.replace(&mut m, Some("mac"));
        saved.apply_machine(&mut m, Some("mac"));
        assert_eq!(m.tab("t").unwrap().settled, Some(42));
        assert_eq!(m.tab("mac/t").unwrap().zoomed.as_deref(), Some("mac/p"));
        assert_eq!(m.active.as_deref(), Some("mac/s"));
    }
    #[test]
    fn seen_attention_survives_a_screen_restart_but_not_a_new_word() {
        let mut m = model();
        m.set_word("t1", Some("done".into()), None, false);
        m.agents.get_mut("t1").unwrap().seen = false;
        let saved = View::capture(&m);
        m.agents.clear();
        saved.apply_machine(&mut m, None);
        assert!(!m.agents["t1"].seen);
        m.set_word("t1", Some("working".into()), None, false);
        saved.apply_machine(&mut m, None);
        assert!(m.agents["t1"].seen);
    }
    /// A newer build may add fields to a space or tab (#718's `floating`): this
    /// build writes them back as they were, so a mixed-version machine keeps them.
    #[test]
    fn unknown_space_and_tab_fields_survive_a_read_and_write() {
        let text = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","color":"teal","tabs":[{"id":"t","name":"","root":
            {"id":"t","type":"row","children":[{"id":"p","type":"block","content":{"terminal":"t1"}}]},
            "floating":[{"pane":{"id":"q","type":"block","content":{"terminal":"t2"}},"rect":[0.2,0.2,0.6,0.6]}]}]}]});
        let read: Document = serde_json::from_value(text.clone()).unwrap();
        for machine in [None, Some("mac")] {
            let mut m = Model::default();
            read.replace(&mut m, machine);
            let id = |s: &str| qualify(s, machine);
            m.split(&id("p"), Axis::Row, &id("p2"), &id("t3"));
            let written = serde_json::to_value(Document::capture(&m, machine)).unwrap();
            assert_eq!(written["spaces"][0]["color"], "teal", "{machine:?}");
            assert_eq!(written["spaces"][0]["tabs"][0]["floating"], text["spaces"][0]["tabs"][0]["floating"], "{machine:?}");
        }
        // Read and written alone: the same document.
        let mut m = Model::default();
        read.replace(&mut m, None);
        assert_eq!(serde_json::to_value(Document::capture(&m, None)).unwrap(), text);
        assert!(!serde_json::to_string(&Document::capture(&model(), None)).unwrap().contains("rest"), "nothing extra: no field");
    }

    #[test]
    fn unknown_fields_of_a_pane_and_what_holds_it_survive_a_read_and_write() {
        let mut text = serde_json::json!({"spaces":[{"id":"s","name":"work","folder":"/w","tabs":[{"id":"t","name":"","root":
            {"id":"t","type":"row","grid":{"columns":2},"children":[
                {"id":"p","type":"block","content":{"terminal":"t1"},"number":1,"badge":{"text":"new"},"locked":true},
                {"id":"k","type":"stack","active":"q","folded":["q"],"children":[{"id":"q","type":"block","content":{"terminal":"t2"},"number":2}]}]}}]}]});
        let read: Document = serde_json::from_value(text.clone()).unwrap();
        for machine in [None, Some("mac")] {
            let mut m = Model::default();
            read.replace(&mut m, machine);
            assert_eq!(serde_json::to_value(Document::capture(&m, machine)).unwrap(), text, "{machine:?}: nothing to write");
            let id = |s: &str| qualify(s, machine);
            m.tab_mut(&id("t")).unwrap().root.find_mut(&id("p")).unwrap().title = Some("login fix".into());
            let written = serde_json::to_value(Document::capture(&m, machine)).unwrap();
            let was = &mut text["spaces"][0]["tabs"][0]["root"]["children"][0];
            was["title"] = "login fix".into();
            assert_eq!(&written["spaces"][0]["tabs"][0]["root"]["children"][0], &*was);
            was.as_object_mut().unwrap().remove("title");
        }
    }

    #[test]
    fn shared_fields_can_be_omitted() {
        let doc: Document = serde_json::from_value(serde_json::json!({"spaces":[{"id":"s","tabs":[{"id":"t"}]}]})).unwrap();
        assert_eq!(doc.spaces[0].name, "");
        assert_eq!(doc.spaces[0].folder, "");
        assert_eq!(doc.spaces[0].tabs[0].name, "");
        assert!(doc.spaces[0].tabs[0].root.children().is_empty());
        assert_eq!(serde_json::from_value::<Document>(serde_json::json!({})).unwrap(), Document::default());
    }
    #[test]
    fn machine_blocks_are_deterministic_and_moves_stay_inside_them() {
        let doc = Document::capture(&model(), None);
        let mut m = Model::default();
        doc.replace(&mut m, Some("z"));
        doc.replace(&mut m, Some("a"));
        doc.replace(&mut m, None);
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s", "a/s", "z/s"]);
        m.add_space("s2", "", "", Tab::new("t2", "", "p2", "t2"));
        m.order_spaces();
        assert!(m.move_space("s", usize::MAX));
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s", "a/s", "z/s"]);
        assert!(m.move_space("z/s", 1));
        assert_eq!(m.spaces.last().unwrap().id, "z/s");
        doc.replace(&mut m, Some("a"));
        assert_eq!(m.spaces.iter().map(|s| s.id.as_str()).collect::<Vec<_>>(), ["s2", "s", "a/s", "z/s"]);
    }
    #[test]
    fn fresh_ids_are_not_a_per_screen_counter() {
        assert_ne!(Model::default().fresh_id("p"), Model::default().fresh_id("p"));
    }
}
