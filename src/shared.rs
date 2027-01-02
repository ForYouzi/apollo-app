//! The layout of one machine as this window has it: the document that every window and Apollo TUI
//! share (`apollo-layout`), and what was done here and is not written yet. The window shows it as
//! its own tree of rows and columns; a tab's tree goes back into the document only when a person
//! changed it here, so that reading one writes nothing.
use crate::{
    layout::{Axis, Content, Edge, Kind, Node, Size},
    mirror::{View, local, qualify},
    model::{Model, Space, Tab},
};
use apollo_layout::{Extra, Intent, Labels, Layout, Made, Pane, Refused, Split, Spot, Tree, What, label_changes, leaving_labels};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};

/// The field of the app on a pane, a tab or a part of its tree: what only the app knows of it.
const APP: &str = "app";

#[derive(Default)]
pub struct Shared {
    /// As the core has it.
    saved: Layout,
    pub version: u64,
    /// With all that was done here since.
    now: Layout,
    /// Not written yet, oldest first.
    waiting: Vec<Act>,
    last: u64,
    writes: bool,
    /// What was sent and may be in the core: an answer can be lost.
    sent: Vec<Sent>,
    /// The core refused several together: each goes alone, until the one that it doesn't take is found.
    alone: bool,
    /// The last change when the line was lost with a close in it.
    lost: Option<u64>,
    unclosed: bool,
    /// A name that was not given, as the space is one with others by now.
    unnamed: bool,
    /// What became of the closes that belong to a plan.
    closed: Vec<(u64, What, Closed)>,
}

/// A layout with all up to this act, made from this version.
struct Sent {
    number: u64,
    version: u64,
    layout: Layout,
    /// This write's own word in the layout.
    mark: String,
}

/// What became of a close.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Closed {
    Written,
    /// The line was lost before.
    Lost,
    /// Somebody else wrote first, and it was taken back.
    Overtaken,
}

struct Act {
    number: u64,
    intent: Intent,
    /// What each id in it had (`named`): on a newer layout that id can be somebody else's.
    about: Vec<Option<HashSet<String>>>,
    /// The terminals that end when it is written.
    ends: Vec<String>,
    /// Who waits until it is written.
    told: Option<Tell>,
    /// The mark that its space had, for one that changes it or its name.
    group: Option<String>,
    /// The plan that a close belongs to. Such a one is never done again by itself.
    plan: Option<u64>,
}

impl Act {
    fn close(&self) -> Option<(u64, What)> { if let (Some(plan), Intent::Close { what, .. }) = (self.plan, &self.intent) { Some((plan, what.clone())) } else { None } }
}

/// What follows a write.
#[derive(Debug, Default, PartialEq)]
pub struct Follows {
    pub ends: Vec<String>,
    pub labels: Vec<(String, Labels)>,
}

/// What of a layout a person sees in another tab, and what this layout shows of other machines.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Elsewhere {
    /// Its panes that are not drawn here: their programs are seen in a tab of another machine, or they show a program
    /// that nobody has yet or any more.
    pub unseen: HashSet<String>,
    /// Its panes that show a program of another machine.
    pub shows: HashMap<String, Showing>,
}

/// A program of another machine, as its own layout has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Showing { pub address: String, pub title: Option<String>, pub number: usize }

/// Why what was done here is not in the core.
#[derive(Debug, Clone, PartialEq)]
pub enum NotWritten {
    /// It was taken back.
    Never(String),
    /// Its machine is away. It is written when that is back.
    Yet(String),
}

impl std::fmt::Display for NotWritten {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result { let (Self::Never(why) | Self::Yet(why)) = self; f.write_str(why) }
}

pub type Written = Result<(), NotWritten>;
pub type Tell = async_channel::Sender<Written>;

impl Shared {
    pub fn layout(&self) -> &Layout { &self.now }

    /// One that nothing is written to.
    pub fn only_to_show(layout: Layout) -> Self { Self { now: layout, ..Self::default() } }

    /// What the next write changes, for the hooks of mods.
    pub fn changes(&self) -> crate::hooks::Before {
        let ended = self.waiting.iter().filter_map(|act| if let Intent::Ended { terminal, .. } = &act.intent { Some(terminal.clone()) } else { None }).collect();
        crate::hooks::Before { layout: self.saved.clone(), ended }
    }

    pub fn is_saved(&self) -> bool { self.waiting.is_empty() }

    /// A close waits to hear what became of it: the next layout says so, also one of the same version.
    pub fn has_lost(&self) -> bool { self.lost.is_some() }

    /// The line was lost, with or without a write on it. No close that waits is written any more, also one that was not sent.
    pub fn line_lost(&mut self) {
        if self.waiting.iter().any(|act| matches!(act.intent, Intent::Close { .. })) { self.lost = Some(self.last); }
    }

    /// Whether a close came to nothing since this was asked.
    pub fn take_unclosed(&mut self) -> bool { std::mem::take(&mut self.unclosed) }

    /// The same for a name of a space.
    pub fn take_unnamed(&mut self) -> bool { std::mem::take(&mut self.unnamed) }

    /// A mark that waits is not written any more. Whether it can be in the core all the same, as it was sent. None: it does
    /// not wait.
    pub fn forget_mark(&mut self, space: &str, mark: &str) -> Option<bool> {
        let at = self.waiting.iter().position(|act| matches!(&act.intent, Intent::Group { workspace, group: Some(group) } if workspace == space && group.id == mark))?;
        let number = self.waiting.remove(at).number;
        let mut now = self.saved.clone();
        for act in &mut self.waiting {
            if let Ok(done) = now.apply(&act.intent) { (now, act.ends) = (done.layout, done.kill); }
        }
        self.now = now;
        Some(self.sent.iter().any(|sent| sent.number >= number))
    }

    pub fn is_in_it(&self, what: &What) -> bool { has(&self.now, what).is_some() }

    /// What ends with the closes of these plans.
    pub fn ends_of(&self, plans: &HashSet<u64>) -> Vec<String> {
        self.waiting.iter().filter(|act| act.plan.is_some_and(|plan| plans.contains(&plan))).flat_map(|act| act.ends.clone()).collect()
    }

    /// What became of closes since this was asked.
    pub fn take_closed(&mut self) -> Vec<(u64, What, Closed)> { std::mem::take(&mut self.closed) }

    /// A close for a plan, which hears of it with `take_closed`. False: there is nothing to write.
    pub fn close(&mut self, intent: Intent, plan: Option<u64>) -> Result<bool, Refused> {
        let last = self.last;
        self.act_and_tell(intent, None)?;
        if self.last == last { return Ok(false); }
        if let Some(act) = self.waiting.last_mut() { act.plan = plan; }
        Ok(true)
    }

    /// What is being started in something, and would end with it: by the key in `pending`.
    pub fn starts_in(&self, what: &What) -> Vec<String> {
        let has = has(&self.now, what).unwrap_or_default();
        self.now.pending.keys().filter(|op| has.contains(&format!("{NO_TERMINAL}{op}"))).cloned().collect()
    }

    /// Does it here at once. It is written with the next `write`; `told` hears then, or that it can't be.
    pub fn act_and_tell(&mut self, intent: Intent, told: Option<Tell>) -> Result<Made, Refused> {
        let done = self.now.apply(&intent)?;
        let (about, group) = (about(&intent, &self.saved, &self.now), group_at(&intent, &self.now));
        let changed = done.layout != self.now || !done.kill.is_empty();
        self.now = done.layout;
        if !changed && told.is_none() { return Ok(done.made); }
        // A border that is dragged says where it is many times a second: the last one counts.
        if let (Intent::Arrange { tab, .. }, Some(Act { number, intent: Intent::Arrange { tab: before, .. }, .. })) = (&intent, self.waiting.last())
            && tab == before && self.sent.iter().all(|sent| sent.number < *number)
        {
            self.waiting.pop();
        }
        self.last += 1;
        self.waiting.push(Act { number: self.last, intent, about, ends: done.kill, told, group, plan: None });
        Ok(done.made)
    }

    /// What to write now, if anything is new and no write is under way. Nothing while a lost close waits for what the
    /// core has: that is read first.
    pub fn write(&mut self) -> Option<(Layout, u64)> {
        if self.writes || self.lost.is_some() { return None; }
        let act = if self.alone { self.waiting.first() } else { self.waiting.last() }?;
        let number = act.number;
        let alone = self.alone.then(|| self.saved.apply(&act.intent).ok()).flatten().map(|done| done.layout);
        let mark = self.now.mark(random());
        let mut layout = alone.unwrap_or_else(|| self.now.clone());
        // Alone it has none yet.
        let mark = if layout.has_mark(&mark) { mark } else { layout.mark(random()) };
        // The same once more, as the last try didn't get there: that one, or each try would be kept.
        if let Some(last) = self.sent.last().filter(|last| (last.number, last.version) == (number, self.version)) {
            layout.writes = last.layout.writes.clone();
            if layout == last.layout { self.writes = true; return Some((layout, self.version)); }
            layout.mark(random());
        }
        self.sent.push(Sent { number, version: self.version, layout: layout.clone(), mark });
        self.writes = true;
        Some((layout, self.version))
    }

    /// The labels to give before this write: those of a place go from the programs that lose theirs with
    /// it and run on, such as helpers that go back to their starters. Later, a repair would give it back.
    pub fn leaving(&self, layout: &Layout, now_ms: u64) -> Vec<(String, Labels)> { leaving_labels(&self.saved, layout, now_ms) }

    /// The write under way is in the core.
    pub fn written(&mut self, layout: Layout, version: u64) -> Follows {
        self.writes = false;
        let sent = std::mem::take(&mut self.sent).last().map_or(0, |sent| sent.number);
        let done = self.waiting.iter().take_while(|act| act.number <= sent).count();
        let mut follows = Follows { ends: Vec::new(), labels: label_changes(&self.saved, &layout) };
        for act in self.waiting.drain(..done) {
            if let Some((plan, what)) = act.close() { self.closed.push((plan, what, Closed::Written)); }
            follows.ends.extend(act.ends);
            if let Some(told) = act.told { let _ = told.try_send(Ok(())); }
        }
        (self.saved, self.version) = (layout, version);
        self.alone &= !self.waiting.is_empty();
        follows
    }

    /// Whether what was sent is in what the core has now: then it was written, whatever the answer was,
    /// and whoever wrote after it.
    pub fn found(&mut self, layout: &Layout, version: u64) -> Option<Follows> {
        let at = self.sent.iter().rposition(|sent| sent.layout == *layout || layout.has_mark(&sent.mark))?;
        self.sent.truncate(at + 1);
        let alone = self.sent[at].layout == *layout;
        let mut follows = self.written(layout.clone(), version);
        if !alone || self.lost.is_some() {
            // Somebody can have given a program that was to end another place.
            follows.ends.retain(|terminal| !layout.terminals().contains(terminal.as_str()));
            self.read(layout.clone(), version);
        }
        Some(follows)
    }

    /// No clear answer, or none was possible: what the core has says what became of it.
    pub fn not_written(&mut self) { self.writes = false; }

    /// The core never takes this write. The one change in it that is to blame is taken back, once it is
    /// known: true if nobody waited to hear that.
    pub fn refused(&mut self, why: &str) -> Option<bool> {
        self.writes = false;
        let sent = self.sent.pop()?;
        if self.waiting.iter().take_while(|act| act.number <= sent.number).count() > 1 {
            self.alone = true;
            return None;
        }
        self.alone = false;
        let act = self.waiting.remove(0);
        self.closed.extend(act.close().map(|(plan, what)| (plan, what, Closed::Lost)));
        let told = act.told;
        self.read(self.saved.clone(), self.version);
        Some(told.is_none_or(|told| told.try_send(Err(NotWritten::Never(why.to_owned()))).is_err()))
    }

    /// Another layout is in the core. What was done here is done again on it, to the same programs
    /// wherever they are now. Whether it shows something else now.
    pub fn read(&mut self, layout: Layout, version: u64) -> bool {
        let before = std::mem::replace(&mut self.now, layout.clone());
        let old = std::mem::replace(&mut self.saved, layout);
        (self.version, self.writes) = (version, false);
        // A write whose answer was lost, and after which somebody else wrote so often that its mark is gone.
        let arrived = self.sent.iter().filter(|sent| self.waiting.iter().any(|act| act.number <= sent.number && is_there(&act.intent, &old, &sent.layout, &self.now))).map(|sent| sent.number).max();
        // So many wrote since that this can't be known: then such a change is not made once more, or it
        // could undo what they did.
        let unknown = self.sent.iter().filter(|sent| version.saturating_sub(sent.version) > apollo_layout::WRITES_MAX as u64).map(|sent| sent.number).max();
        for act in self.waiting.extract_if(.., |act| unknown.is_some_and(|last| act.number <= last) && !arrived.is_some_and(|last| act.number <= last) && harms_twice(&act.intent)) {
            if let Some(told) = act.told { let _ = told.try_send(Err(NotWritten::Never("the layout has changed too much since".into()))); }
        }
        let lost = self.lost.take();
        for act in self.waiting.extract_if(.., |act| lost.is_some_and(|last| act.number <= last) && matches!(act.intent, Intent::Close { .. })) {
            self.unclosed = true;
            if let Some((plan, what)) = act.close() { self.closed.push((plan, what, Closed::Lost)); }
            if let Some(told) = act.told { let _ = told.try_send(Err(NotWritten::Never("the line was lost before it was written".into()))); }
        }
        // One that was made from this version can still arrive.
        self.sent.retain(|sent| sent.version >= version);
        for act in self.waiting.extract_if(.., |act| arrived.is_some_and(|last| act.number <= last) && harms_twice(&act.intent)) {
            if let Some(told) = act.told { let _ = told.try_send(Ok(())); }
        }
        for act in self.waiting.extract_if(.., |act| act.plan.is_some()) { self.closed.extend(act.close().map(|(plan, what)| (plan, what, Closed::Overtaken))); }
        self.waiting.retain_mut(|act| match again(&act.intent, &act.about, act.group.as_deref(), &self.now).and_then(|intent| Ok((self.now.apply(&intent)?, intent))) {
            Ok((done, intent)) => {
                self.now = done.layout;
                (act.intent, act.ends) = (intent, done.kill);
                true
            }
            Err(why) => {
                self.unnamed |= matches!((&act.intent, &why), (Intent::Rename { what: What::Workspace(_), .. }, Refused::Changed));
                if let Some(told) = &act.told { let _ = told.try_send(Err(NotWritten::Never(why.to_string()))); }
                false
            }
        });
        (&self.now.workspaces, &self.now.detached) != (&before.workspaces, &before.detached)
    }

    /// The line is lost: nobody waits any longer for what can't be written now. A close is not written
    /// later either, or it would end what a person sees again meanwhile.
    pub fn give_up(&mut self, why: &str) {
        self.line_lost();
        for told in self.waiting.iter_mut().filter_map(|act| act.told.take()) { let _ = told.try_send(Err(NotWritten::Yet(why.to_owned()))); }
    }

    /// The window's spaces of this machine become those of the layout. What only this window knows
    /// of them stays: the tab in front, the focus, the zoom.
    pub fn show(&self, model: &mut Model, machine: Option<&str>, elsewhere: &Elsewhere) {
        let view = View::capture(model);
        let at = model.spaces.iter().position(|s| s.machine.as_deref() == machine).unwrap_or(model.spaces.len());
        model.spaces.retain(|s| s.machine.as_deref() != machine);
        let id = |s: &str| qualify(s, machine);
        let spaces: Vec<_> = self.now.workspaces.iter().map(|space| Space {
            id: id(&space.id),
            name: space.name.clone().unwrap_or_default(),
            folder: space.cwd.clone(),
            machine: machine.map(str::to_owned),
            group: space.group().filter(|_| machine.is_none_or(|machine| !model.apart.contains(machine))).map(|group| group.id),
            active: None,
            elsewhere: !space.tabs.is_empty() && space.tabs.iter().all(|tab| tab.panes.keys().all(|pane| elsewhere.unseen.contains(pane))),
            tabs: space.tabs.iter().filter_map(|tab| {
                let seen = tab.layout.clone().retain(&mut |pane| !elsewhere.unseen.contains(pane))?;
                let mut root = root(tab, &seen, &id);
                for (pane, showing) in &elsewhere.shows {
                    let Some(node) = tab.panes.contains_key(pane).then(|| root.find_mut(&id(pane))).flatten() else { continue };
                    node.set_content(Content::Terminal { terminal: showing.address.clone() });
                    (node.title, node.number) = (showing.title.clone(), u32::try_from(showing.number).ok());
                }
                Some(Tab {
                    id: id(&tab.id),
                    name: tab.name.clone().unwrap_or_default(),
                    automatic: tab.automatic,
                    root,
                    focused: None, before: vec![], zoomed: None, settled: None,
                })
            }).collect(),
        }).collect();
        model.spaces.splice(at..at, spaces);
        model.order_spaces();
        view.apply(model);
    }

    /// A tab has this tree in the window now. `None`: as the layout has it, but for what no screen shows.
    pub fn arranged(&self, tab: &str, root: &Node, machine: Option<&str>) -> Option<Intent> {
        let tab = self.now.workspaces.iter().flat_map(|s| &s.tabs).find(|t| t.id == local(tab, machine))?;
        let layout = with_unseen(root, &tab.layout, machine)?;
        (layout != tab.layout).then(|| Intent::Arrange { tab: tab.id.clone(), layout })
    }

    /// A pane went beside another one of its tab, which has this tree in the window now. What is around
    /// both stays as the layout has it, with all that this app doesn't know of it.
    pub fn moved(&self, tab: &str, root: &Node, pane: &str, beside: &str, edge: Edge, machine: Option<&str>) -> Vec<Intent> {
        let id = |id: &str| local(id, machine).to_owned();
        let axis = if matches!(edge, Edge::Left | Edge::Right) { Axis::Row } else { Axis::Column };
        let to = Spot::Beside { pane: id(beside), split: split(axis), ratio: 0.5, before: matches!(edge, Edge::Left | Edge::Top) };
        let go = Intent::MovePane { pane: id(pane), to };
        let of = |layout: &Layout| layout.workspaces.iter().flat_map(|s| &s.tabs).find(|t| t.id == id(tab)).map(|t| t.layout.clone());
        let Ok(done) = self.now.apply(&go) else { return Vec::new() };
        let Some(there) = of(&done.layout) else { return Vec::new() };
        let layout = with_unseen(root, &there, machine).filter(|layout| *layout != there);
        std::iter::once(go).chain(layout.map(|layout| Intent::Arrange { tab: id(tab), layout })).collect()
    }

    /// The tree of a tab when this pane is gone: its place goes to the one before it.
    pub fn without(&self, pane: &str) -> Option<Tree> {
        let tab = self.now.workspaces.iter().flat_map(|s| &s.tabs).find(|t| t.panes.contains_key(pane))?;
        let mut root = root(tab, &tab.layout, &str::to_owned);
        root.remove(pane)?;
        let mut left = tab.clone();
        left.retain(|id| id != pane).then(|| tree(&root, &left.layout, None))?
    }
}

#[derive(Clone, Copy)]
enum Thing { Space, Tab, Pane }

/// The ids in an intent, and whether it ends or moves what they name.
fn named(intent: &mut Intent) -> Vec<(bool, Thing, &mut String)> {
    fn place(to: &mut Spot) -> Option<(bool, Thing, &mut String)> {
        match to {
            Spot::NewWorkspace { .. } => None,
            Spot::NewTab { workspace, .. } => Some((false, Thing::Space, workspace)),
            Spot::Beside { pane, .. } | Spot::Again { pane } => Some((false, Thing::Pane, pane)),
        }
    }
    fn thing(ends: bool, what: &mut What) -> Vec<(bool, Thing, &mut String)> {
        match what {
            What::Workspace(id) => vec![(ends, Thing::Space, id)],
            What::Tab(id) => vec![(ends, Thing::Tab, id)],
            What::Pane(id) => vec![(ends, Thing::Pane, id)],
            What::Detached(_) => Vec::new(),
        }
    }
    match intent {
        Intent::Close { what, .. } => thing(true, what),
        Intent::Rename { what, .. } => thing(false, what),
        Intent::Detach { pane, .. } | Intent::Release { pane } => vec![(true, Thing::Pane, pane)],
        Intent::MovePane { pane, to } => std::iter::once((true, Thing::Pane, pane)).chain(place(to)).collect(),
        Intent::MoveTab { tab, .. } => vec![(true, Thing::Tab, tab)],
        Intent::MergeTab { tab, into, .. } => std::iter::once((true, Thing::Tab, tab)).chain(thing(false, into)).collect(),
        Intent::StepPane { pane, unseen, .. } => std::iter::once((true, Thing::Pane, pane)).chain(unseen.iter_mut().map(|one| (false, Thing::Pane, one))).collect(),
        Intent::MoveWorkspace { workspace, .. } => vec![(true, Thing::Space, workspace)],
        Intent::Swap { one, other } => vec![(true, Thing::Pane, one), (true, Thing::Pane, other)],
        Intent::Resize { first, second, .. } => vec![(false, Thing::Pane, first), (false, Thing::Pane, second)],
        Intent::SetPane { pane, .. } => vec![(false, Thing::Pane, pane)],
        Intent::SetTab { tab, .. } | Intent::Arrange { tab, .. } => vec![(false, Thing::Tab, tab)],
        Intent::SetWorkspace { workspace, .. } | Intent::Mark { workspace, .. } | Intent::Group { workspace, .. } => vec![(false, Thing::Space, workspace)],
        Intent::ShowTab { into, .. } => thing(false, into),
        Intent::SeenHome { pane, .. } => vec![(false, Thing::Pane, pane)],
        Intent::Begin { to, .. } | Intent::Show { to, .. } | Intent::Attach { to, .. } | Intent::Adopt { to, .. } => place(to).into_iter().collect(),
        // These name a program or a view, which nothing else ever has.
        Intent::SeenIn { .. } | Intent::Hide { .. } => Vec::new(),
        Intent::Started { .. } | Intent::Abort { .. } | Intent::Ended { .. } | Intent::Gone { .. } => Vec::new(),
    }
}

/// Another number each time.
pub fn random() -> u64 { std::hash::BuildHasher::hash_one(&std::hash::RandomState::new(), 0) }

/// Before what is no terminal in `things`.
const NO_TERMINAL: &str = "no terminal: ";

/// Done twice, a swap is undone, a pane of a mod is there twice, and a moved pane goes once more, away from
/// what came to it. Anything else changes nothing then.
fn harms_twice(intent: &Intent) -> bool { matches!(intent, Intent::Swap { .. } | Intent::Show { .. } | Intent::MovePane { .. } | Intent::MergeTab { .. } | Intent::StepPane { .. }) }

/// Whether what such an intent changed between `old` and `sent` is in the layout that the core has `now`.
fn is_there(intent: &Intent, old: &Layout, sent: &Layout, now: &Layout) -> bool {
    match intent {
        Intent::Swap { one, other } => {
            let one_first = |layout: &Layout| {
                let order: Vec<_> = layout.workspaces.iter().flat_map(|s| &s.tabs).flat_map(|t| t.layout.panes()).collect();
                let at = |id: &str| order.iter().position(|pane| *pane == layout.resolve(id));
                Some(at(one)? < at(other)?)
            };
            one_first(old).zip(one_first(sent)).is_some_and(|(old, sent)| old != sent) && one_first(now) == one_first(sent)
        }
        Intent::MovePane { pane, .. } => {
            let tab = |layout: &Layout| layout.panes().find(|(_, _, id, _)| *id == layout.resolve(pane)).map(|(_, tab, ..)| tab.id.clone());
            tab(sent).is_some_and(|there| tab(old).is_some_and(|before| before != there) && tab(now) == Some(there))
        }
        Intent::StepPane { pane, .. } => {
            let tree = |layout: &Layout| layout.panes().find(|(_, _, id, _)| *id == layout.resolve(pane)).map(|(_, tab, ..)| tab.layout.clone());
            tree(sent).is_some_and(|there| tree(old).is_some_and(|before| before != there) && tree(now) == Some(there))
        }
        Intent::MergeTab { tab, .. } => {
            let tabs = |layout: &'_ Layout| layout.workspaces.iter().flat_map(|s| &s.tabs).map(|t| (t.id.clone(), t.panes.keys().cloned().collect::<Vec<_>>())).collect::<Vec<_>>();
            let of = |layout: &Layout, pane: &str| tabs(layout).into_iter().find(|(_, panes)| panes.iter().any(|id| id == layout.resolve(pane))).map(|(tab, _)| tab);
            // Not only that the tab is gone, as somebody else can have closed it: its panes are where they went.
            let panes = tabs(old).into_iter().find(|(id, _)| id == tab).map(|(_, panes)| panes).unwrap_or_default();
            panes.iter().any(|pane| of(sent, pane).is_some_and(|there| there != *tab && of(now, pane) == Some(there)))
        }
        Intent::Show { content, .. } => {
            let shows = |layout: &Layout, id: &str| layout.panes().any(|(_, _, pane, has)| pane == id && has.terminal.is_none() && has.app == content.app);
            sent.panes().any(|(_, _, id, _)| shows(sent, id) && !shows(old, id) && shows(now, id))
        }
        _ => false,
    }
}

/// The spaces, tabs or panes with what is in each: its terminals, the programs that are about to start
/// there and would end with it, and what a pane without a program shows.
fn things(layout: &Layout, kind: Thing) -> Vec<(&str, HashSet<String>)> {
    let shown = |pane: &Pane| pane.terminal.clone().unwrap_or_else(|| format!("{NO_TERMINAL}{}", json!(pane.app)));
    let of = |tab: &apollo_layout::Tab| tab.panes.values().map(shown).collect::<Vec<_>>();
    let coming = |here: &dyn Fn(&Spot) -> bool| layout.pending.iter().filter(|(_, p)| !p.closed && p.to.as_ref().is_some_and(here)).map(|(op, _)| format!("{NO_TERMINAL}{op}")).collect::<Vec<_>>();
    // The pane can have another id by now.
    let at = |to: &Spot, tab: &apollo_layout::Tab| matches!(to, Spot::Beside { pane, .. } | Spot::Again { pane } if tab.panes.contains_key(layout.resolve(pane)));
    let spaces = layout.workspaces.iter();
    match kind {
        Thing::Space => spaces.map(|s| {
            let coming = coming(&|to| matches!(to, Spot::NewTab { workspace, .. } if *workspace == s.id) || s.tabs.iter().any(|t| at(to, t)));
            (s.id.as_str(), s.tabs.iter().flat_map(of).chain(coming).collect())
        }).collect(),
        Thing::Tab => spaces.flat_map(|s| &s.tabs).map(|t| (t.id.as_str(), of(t).into_iter().chain(coming(&|to| at(to, t))).collect())).collect(),
        Thing::Pane => layout.panes().map(|(_, _, id, pane)| {
            (id, std::iter::once(shown(pane)).chain(coming(&|to| matches!(to, Spot::Again { pane } if layout.resolve(pane) == id))).collect())
        }).collect(),
    }
}

/// What is in this, if it is there.
fn has(layout: &Layout, what: &What) -> Option<HashSet<String>> {
    let (kind, id) = match what { What::Workspace(id) => (Thing::Space, id), What::Tab(id) => (Thing::Tab, id), What::Pane(id) => (Thing::Pane, id), What::Detached(_) => return None };
    let id = layout.resolve(id);
    things(layout, kind).into_iter().find(|(known, _)| *known == id).map(|(_, has)| has)
}

/// What is in what an intent names. None where the id is enough: it only names that, and the
/// core has the id already, which nobody else gets then.
fn about(intent: &Intent, saved: &Layout, now: &Layout) -> Vec<Option<HashSet<String>>> {
    named(&mut intent.clone()).into_iter().map(|(ends, kind, id)| {
        if !ends && things(saved, kind).iter().any(|(known, _)| known == id) { return None; }
        let id = now.resolve(id);
        things(now, kind).into_iter().find(|(known, _)| *known == id).map(|(_, has)| has)
    }).collect()
}

/// The intent for a newer layout: about where the same terminals are now. What ends or moves something
/// counts only when nobody else's are there too, and a close when nothing at all is new there.
/// A mark, or a name with it, only when nobody gave that space another mark, or took it out.
fn again(intent: &Intent, about: &[Option<HashSet<String>>], group: Option<&str>, now: &Layout) -> Result<Intent, Refused> {
    let mut intent = intent.clone();
    let closes = matches!(intent, Intent::Close { .. });
    let is_terminal = |what: &String| !what.starts_with(NO_TERMINAL);
    for ((ends, kind, id), had) in named(&mut intent).into_iter().zip(about) {
        let Some(had) = had else { continue };
        let is_it = |has: &HashSet<String>| has.iter().any(|what| had.contains(what)) && (!ends || has.iter().all(|what| had.contains(what) || !closes && !is_terminal(what)));
        let there: Vec<_> = things(now, kind).into_iter().filter(|(_, has)| is_it(has)).collect();
        if there.iter().any(|(at, _)| *at == now.resolve(id)) { continue; }
        // Only a terminal says that this is the same one under another id.
        let Some((at, _)) = there.iter().find(|(_, has)| has.iter().any(|what| is_terminal(what) && had.contains(what))) else { return Err(Refused::NotFound(id.clone())) };
        *id = (*at).to_owned();
    }
    if let Intent::Group { group: new, .. } = &intent {
        let (is, new) = (group_at(&intent, now), new.as_ref().map(|group| group.id.as_str()));
        if is.as_deref() != group && is.as_deref() != new { return Err(Refused::Changed); }
    }
    if let Intent::Mark { group: new, .. } = &intent && let Some(was) = group {
        // It was taken out of that space, and this does not put it back.
        let is = group_at(&intent, now);
        if is.as_deref().is_none_or(|is| is != was && is != new.id) { return Err(Refused::Changed); }
    }
    // Of a space that is one with others by now, the name is not this one's alone.
    if matches!(intent, Intent::Rename { what: What::Workspace(_), .. }) && group_at(&intent, now).as_deref() != group { return Err(Refused::Changed); }
    Ok(intent)
}

/// The mark of the space that this is about.
fn group_at(intent: &Intent, layout: &Layout) -> Option<String> {
    let (Intent::Group { workspace, .. } | Intent::Mark { workspace, .. } | Intent::Rename { what: What::Workspace(workspace), .. }) = intent else { return None };
    Some(layout.workspaces.iter().find(|space| space.id == *workspace)?.group()?.id)
}

/// Tests that put a model together by hand get the layout that shows it.
#[cfg(test)]
impl Shared {
    pub fn of(model: &Model, machine: Option<&str>, version: u64) -> Self {
        let id = |id: &str| local(id, machine).to_owned();
        let mut now = Layout::default();
        for space in model.spaces.iter().filter(|s| s.machine.as_deref() == machine) {
            let mut numbers: Vec<_> = space.tabs.iter().flat_map(|t| t.root.panes()).filter_map(|p| p.number).collect();
            let mut shared = apollo_layout::Space::new(id(&space.id), space.folder.clone());
            shared.name = Some(space.name.clone()).filter(|name| !name.is_empty());
            for tab in &space.tabs {
                let mut panes = std::collections::BTreeMap::new();
                for node in tab.root.panes() {
                    let mut pane = match node.content() {
                        Some(Content::Terminal { terminal }) => Pane::new(id(terminal)),
                        Some(Content::Mod { name, props }) => mod_pane(name, props.clone()),
                        _ => continue,
                    };
                    let number = node.number.unwrap_or_else(|| (1..).find(|n| !numbers.contains(n)).unwrap());
                    numbers.push(number);
                    (pane.number, pane.label) = (number as usize, node.title.clone());
                    panes.insert(id(&node.id), pane);
                }
                let Some(first) = panes.keys().next().cloned() else { continue };
                let layout = tree(&tab.root, &Tree::Pane { pane: first.clone(), extra: Extra::new() }, machine).unwrap();
                shared.tabs.push(serde_json::from_value(json!({ "id": id(&tab.id), "name": (!tab.name.is_empty()).then_some(&tab.name), "automatic": tab.automatic, "root": first, "layout": layout, "panes": panes })).unwrap());
            }
            if !shared.tabs.is_empty() { now.workspaces.push(shared); }
        }
        Self { saved: now.clone(), now, version, ..Self::default() }
    }

    /// Whether the window shows what is here.
    pub fn shows(&self, model: &Model, machine: Option<&str>) -> bool {
        // Not by the sizes, nor by what holds the panes: the layout has them in its own way.
        fn part(node: &Node) -> Value {
            if node.is_pane() { return json!([node.id, node.title, node.content()]); }
            json!([node.axis().map(|a| a == Axis::Row), node.children().iter().map(part).collect::<Vec<_>>()])
        }
        let spaces = |model: &Model| model.spaces.iter().filter(|s| s.machine.as_deref() == machine).map(|s| json!([s.id, s.name, s.folder, s.tabs.iter().map(|t| json!([t.id, t.name, t.automatic, part(&t.root)])).collect::<Vec<_>>()])).collect::<Vec<_>>();
        let mut shown = Model::default();
        self.show(&mut shown, machine, &Elsewhere::default());
        spaces(&shown) == spaces(model)
    }
}

/// What a pane of the layout shows. One that only another program knows is empty.
fn content(pane: &Pane, id: &impl Fn(&str) -> String) -> Content {
    match (&pane.terminal, &pane.app) {
        (Some(terminal), _) => Content::Terminal { terminal: id(terminal) },
        (None, app) => {
            let app = app.as_ref().unwrap_or(&Value::Null);
            // A program of a machine that this computer doesn't know.
            if pane.shows().is_some() { return Content::Mod { name: UNKNOWN_MACHINE.into(), props: Value::Null }; }
            Content::Mod { name: app["mod"].as_str().unwrap_or_default().to_owned(), props: app["props"].clone() }
        }
    }
}

/// What a pane is that shows a program of a machine which is not in the list here. No mod has such a name.
pub const UNKNOWN_MACHINE: &str = "?machine";

/// A new pane for a mod.
pub fn mod_pane(name: &str, props: Value) -> Pane {
    let mut pane = Pane::new(String::new());
    let mut app = json!({ "mod": name });
    if !props.is_null() { app["props"] = props; }
    (pane.terminal, pane.app) = (None, Some(app));
    pane
}

fn axis(split: Split) -> Axis {
    match split { Split::Right => Axis::Row, Split::Down => Axis::Column }
}

pub fn split(axis: Axis) -> Split {
    match axis { Axis::Row => Split::Right, Axis::Column => Split::Down }
}

/// The tree of a tab as the window has it: a row of what is side by side, however it was split.
fn root(tab: &apollo_layout::Tab, layout: &Tree, id: &impl Fn(&str) -> String) -> Node {
    let (mut children, mut look) = (Vec::new(), None);
    match layout {
        Tree::Split { split: Split::Right, extra, .. } => {
            side_by_side(layout, Split::Right, 1.0, true, tab, id, &mut children);
            look = extra.get(APP);
        }
        other => children.push(node(other, tab, id)),
    }
    with_look(Node::container(id(&tab.id), Axis::Row, children), look, id)
}

fn node(tree: &Tree, tab: &apollo_layout::Tab, id: &impl Fn(&str) -> String) -> Node {
    match tree {
        Tree::Pane { pane, extra } => {
            let Some(entry) = tab.panes.get(pane) else { return Node::block(id(pane), Content::Mod { name: String::new(), props: Value::Null }) };
            let mut node = Node::block(id(pane), content(entry, id));
            node.title = entry.label.clone().filter(|name| !name.is_empty());
            node.number = u32::try_from(entry.number).ok();
            with_look(node, extra.get(APP), id)
        }
        Tree::Split { split, first, second, extra, .. } => {
            let mut children = Vec::new();
            side_by_side(tree, *split, 1.0, true, tab, id, &mut children);
            let name = format!("s:{}:{}", first.panes().first().unwrap_or(&""), second.panes().first().unwrap_or(&""));
            with_look(Node::container(id(&name), axis(*split), children), extra.get(APP), id)
        }
    }
}

/// The parts of splits of one direction, each with its share. One that the app draws in a way of its
/// own (`APP`) stays a part.
fn side_by_side(tree: &Tree, direction: Split, share: f32, top: bool, tab: &apollo_layout::Tab, id: &impl Fn(&str) -> String, out: &mut Vec<Node>) {
    match tree {
        Tree::Split { split, ratio, first, second, extra } if *split == direction && (top || !extra.contains_key(APP)) => {
            side_by_side(first, direction, share * ratio, false, tab, id, out);
            side_by_side(second, direction, share * (1.0 - ratio), false, tab, id, out);
        }
        part => {
            let mut node = node(part, tab, id);
            node.size.get_or_insert(Size::Weight { weight: share });
            out.push(node);
        }
    }
}

/// What the layout has fields for.
const KNOWN: [&str; 6] = ["id", "type", "content", "children", "title", "number"];

/// The rest of a node: a width in pixels, colors, what floats over it.
fn look(node: &Node) -> Option<Value> {
    let mut look = serde_json::to_value(node).ok()?;
    let fields = look.as_object_mut()?;
    for name in KNOWN { fields.remove(name); }
    if matches!(node.size, Some(Size::Weight { .. })) { fields.remove("size"); }
    if let Kind::Stack { .. } = node.kind { fields.insert("type".into(), "stack".into()); }
    (!fields.is_empty()).then_some(look)
}

fn with_look(node: Node, look: Option<&Value>, id: &impl Fn(&str) -> String) -> Node {
    let Some(look) = look.and_then(Value::as_object) else { return node };
    let Ok(Value::Object(mut fields)) = serde_json::to_value(&node) else { return node };
    fields.extend(look.iter().filter(|(name, _)| *name == "type" || !KNOWN.contains(&name.as_str())).map(|(name, value)| (name.clone(), value.clone())));
    if let Some(active) = fields.get_mut("active") && let Some(child) = active.as_str() { *active = id(child).into(); }
    serde_json::from_value(Value::Object(fields)).unwrap_or(node)
}

/// The window's tree, and in it the panes of `old` that it doesn't draw, each still beside what it was beside.
fn with_unseen(root: &Node, old: &Tree, machine: Option<&str>) -> Option<Tree> {
    let seen: HashSet<String> = root.panes().iter().map(|pane| local(&pane.id, machine).to_owned()).collect();
    let is_seen = |pane: &str| seen.contains(pane);
    if old.panes().iter().all(|pane| is_seen(pane)) { return tree(root, old, machine); }
    let mut new = tree(root, &old.clone().retain(&mut |pane| is_seen(pane))?, machine)?;
    put_back(old, &is_seen, &mut new);
    Some(new)
}

/// The smallest part of a tree with all of these panes.
fn smallest<'a>(tree: &'a mut Tree, panes: &HashSet<&str>) -> &'a mut Tree {
    let holds = |part: &Tree| panes.iter().all(|pane| part.panes().contains(pane));
    let side = match &*tree { Tree::Split { first, .. } if holds(first) => 1, Tree::Split { second, .. } if holds(second) => 2, _ => 0 };
    if side == 0 { return tree; }
    let Tree::Split { first, second, .. } = tree else { unreachable!() };
    smallest(if side == 1 { first } else { second }, panes)
}

fn put_back(old: &Tree, is_seen: &impl Fn(&str) -> bool, new: &mut Tree) {
    let Tree::Split { split, ratio, first, second, extra } = old else { return };
    for side in [first, second] { put_back(side, is_seen, new); }
    let has = |side: &Tree| side.panes().into_iter().any(is_seen);
    let (unseen, beside, before) = match (has(first), has(second)) { (false, true) => (first, second, true), (true, false) => (second, first, false), _ => return };
    let panes: HashSet<&str> = beside.panes().into_iter().filter(|pane| is_seen(pane)).collect();
    let at = smallest(new, &panes);
    let rest = Box::new(std::mem::replace(at, Tree::Pane { pane: String::new(), extra: Extra::new() }));
    let (first, second) = if before { (unseen.clone(), rest) } else { (rest, unseen.clone()) };
    *at = Tree::Split { split: *split, ratio: *ratio, first, second, extra: extra.clone() };
}

/// The window's tree as the layout has it. What `old` has of the same panes stays as it is there, with
/// all that this app doesn't know of it.
fn tree(root: &Node, old: &Tree, machine: Option<&str>) -> Option<Tree> {
    if root.is_pane() { return part(root, old, machine); }
    let shown: Vec<_> = root.children().iter().collect();
    let mut tree = parts(&shown, root.axis().unwrap_or(Axis::Row), old, machine)?;
    if let Tree::Split { split: Split::Right, extra, .. } = &mut tree && shown.len() > 1 { set_look(extra, root, machine); }
    Some(tree)
}

fn weight(node: &Node) -> f32 {
    match node.size { Some(Size::Weight { weight }) if weight > 0.0 => weight, _ => 1.0 }
}

/// The look of a node as the layout has it: without the machine.
fn local_look(node: &Node, machine: Option<&str>) -> Option<Value> {
    let mut look = look(node)?;
    if let Some(active) = look.get_mut("active") && let Some(child) = active.as_str() { *active = local(child, machine).into(); }
    Some(look)
}

/// What the window understood of the look that the layout has for such a node.
fn known_look(extra: &Extra, node: &Node) -> Option<Value> {
    let bare = if node.is_pane() { Node::block(String::new(), Content::Terminal { terminal: String::new() }) } else { Node::container(String::new(), Axis::Row, Vec::new()) };
    look(&with_look(bare, extra.get(APP), &str::to_owned))
}

/// Fields that this version doesn't know stay.
fn set_look(extra: &mut Extra, node: &Node, machine: Option<&str>) {
    let (new, known) = (local_look(node, machine), known_look(extra, node));
    if new == known { return; }
    let mut fields = extra.remove(APP).and_then(|app| if let Value::Object(fields) = app { Some(fields) } else { None }).unwrap_or_default();
    for name in known.iter().flat_map(|known| known.as_object().unwrap().keys()) { fields.remove(name); }
    if let Some(Value::Object(new)) = new { fields.extend(new); }
    if !fields.is_empty() { extra.insert(APP.into(), Value::Object(fields)); }
}

fn part(node: &Node, old: &Tree, machine: Option<&str>) -> Option<Tree> {
    if node.is_pane() {
        let pane = local(&node.id, machine).to_owned();
        let mut extra = leaf_extra(old, &pane).cloned().unwrap_or_default();
        set_look(&mut extra, node, machine);
        return Some(Tree::Pane { pane, extra });
    }
    let shown: Vec<_> = node.children().iter().collect();
    let mut tree = parts(&shown, node.axis().unwrap_or(Axis::Row), old, machine)?;
    if let Tree::Split { extra, .. } = &mut tree { set_look(extra, node, machine); }
    Some(tree)
}

/// Side by side, as splits: those that `old` has of just these panes, and for the rest each parts off
/// the first of what is left.
fn parts(nodes: &[&Node], direction: Axis, old: &Tree, machine: Option<&str>) -> Option<Tree> {
    let nodes: Vec<_> = nodes.iter().copied().filter(|node| !node.panes().is_empty()).collect();
    if nodes.len() < 2 { return nodes.first().and_then(|node| part(node, old, machine)); }
    let mut known = Vec::new();
    splits(old, split(direction), &mut known);
    let has = |nodes: &[&Node], tree: &[&Tree]| {
        let panes: HashSet<_> = nodes.iter().flat_map(|node| node.panes()).map(|pane| local(&pane.id, machine)).collect();
        panes == tree.iter().flat_map(|tree| tree.panes()).collect()
    };
    let same = known.iter().find_map(|(ratio, [first, second], extra)| {
        let at = (1..nodes.len()).find(|at| has(&nodes[..*at], &[first]) && has(&nodes[*at..], &[second]))?;
        Some((at, *ratio, *extra))
    });
    // Else some of them that belong together there.
    let together = || (2..nodes.len()).rev().find(|at| known.iter().any(|(_, sides, _)| has(&nodes[..*at], sides)));
    let (one, other) = nodes.split_at(same.map(|(at, ..)| at).or_else(together).unwrap_or(1));
    let side = |nodes: &[&Node]| {
        let mut side = parts(nodes, direction, old, machine)?;
        // Only what is drawn as a part of its own has a look.
        if nodes.len() > 1 && let Tree::Split { extra, .. } = &mut side { extra.remove(APP); }
        Some(Box::new(side))
    };
    let share = |nodes: &[&Node]| nodes.iter().map(|node| weight(node)).sum::<f32>();
    let mut ratio = share(one) / (share(one) + share(other));
    // One of a width in pixels has no share. And a share is a product of ratios: what comes back from it
    // is not the same to the last digit.
    let fixed = nodes.iter().any(|node| matches!(node.size, Some(Size::Px { .. })));
    ratio = match same { Some((_, was, _)) if fixed || (ratio - was).abs() <= 1e-5 => was, _ => (ratio * 1e6).round() / 1e6 };
    Some(Tree::Split { split: split(direction), ratio, first: side(one)?, second: side(other)?, extra: same.map(|(.., extra)| extra.clone()).unwrap_or_default() })
}

/// The splits of one direction in a tree: ratio, sides, and what is not known here.
fn splits<'a>(tree: &'a Tree, direction: Split, out: &mut Vec<(f32, [&'a Tree; 2], &'a Extra)>) {
    let Tree::Split { split, ratio, first, second, extra } = tree else { return };
    if *split == direction { out.push((*ratio, [first, second], extra)); }
    splits(first, direction, out);
    splits(second, direction, out);
}

fn leaf_extra<'a>(tree: &'a Tree, id: &str) -> Option<&'a Extra> {
    match tree {
        Tree::Pane { pane, extra } => (pane == id).then_some(extra),
        Tree::Split { first, second, .. } => leaf_extra(first, id).or_else(|| leaf_extra(second, id)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use apollo_layout::Writer;

    impl Shared {
        fn act(&mut self, intent: Intent) -> Result<Made, Refused> { self.act_and_tell(intent, None) }
    }

    fn me() -> Writer { Writer { computer: "c".into(), pid: 1, started_ms: 1 } }

    /// What a person does in a day, in the layout alone. Terminals are t1, t2, and so on.
    struct Day { shared: Shared, started: usize }

    impl Day {
        fn new() -> Self { Self { shared: Shared::default(), started: 0 } }

        fn start(&mut self, to: Spot) -> String {
            self.started += 1;
            let (op, terminal) = (format!("op{}", self.started), format!("t{}", self.started));
            let mut content = Pane::new(String::new());
            content.terminal = None;
            self.shared.act(Intent::Begin { op: op.clone(), content: Box::new(content), to, by: me(), now_ms: 1 }).unwrap();
            self.shared.act(Intent::Started { op, terminal, now_ms: 1 }).unwrap().pane.unwrap()
        }

        fn beside(&mut self, pane: &str, axis: Axis) -> String {
            self.start(Spot::Beside { pane: pane.into(), split: split(axis), ratio: 0.5, before: false })
        }

        fn model(&self, machine: Option<&str>) -> Model {
            let mut model = Model::default();
            self.shared.show(&mut model, machine, &Elsewhere::default());
            model
        }
    }

    fn space(name: &str) -> Spot { Spot::NewWorkspace { cwd: format!("/code/{name}"), name: Some(name.into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None } }

    fn sizes(node: &Node) -> Vec<(String, f32)> { node.children().iter().map(|c| (c.id.clone(), (weight(c) * 1000.0).round() / 1000.0)).collect() }

    #[test]
    fn splits_of_one_direction_are_one_row_and_a_border_moves_two_of_them() {
        for machine in [None, Some("devbox")] {
            let mut day = Day::new();
            let a = day.start(space("storefront"));
            let b = day.beside(&a, Axis::Row);
            let c = day.beside(&b, Axis::Row);
            let d = day.beside(&c, Axis::Column);
            let id = |s: &str| qualify(s, machine);
            let mut model = day.model(machine);
            let root = &model.spaces[0].tabs[0].root;
            assert_eq!(sizes(root), [(id(&a), 0.5), (id(&b), 0.25), (id("s:w1:p3:w1:p4"), 0.25)]);
            assert_eq!(sizes(&root.children()[2]), [(id(&c), 0.5), (id(&d), 0.5)]);
            assert_eq!(day.shared.arranged(&id("w1:t1"), root, machine), None, "reading it writes nothing");
            // The border between the first two: the third stays as wide as it is.
            let tab = model.tab_mut(&id("w1:t1")).unwrap();
            tab.root.find_mut(&id(&a)).unwrap().size = Some(Size::Weight { weight: 0.3 });
            tab.root.find_mut(&id(&b)).unwrap().size = Some(Size::Weight { weight: 0.45 });
            let intent = day.shared.arranged(&id("w1:t1"), &model.tab(&id("w1:t1")).unwrap().root, machine).unwrap();
            day.shared.act(intent).unwrap();
            let shown = day.model(machine);
            assert_eq!(sizes(&shown.spaces[0].tabs[0].root), [(id(&a), 0.3), (id(&b), 0.45), (id("s:w1:p3:w1:p4"), 0.25)]);
        }
    }

    #[test]
    fn what_only_the_app_knows_of_a_part_stays_with_it() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Column);
        day.shared.act(Intent::Show { content: Box::new(mod_pane("files", json!({ "root": "src" }))), to: Spot::Beside { pane: b.clone(), split: Split::Right, ratio: 0.5, before: false } }).unwrap();
        let mut model = day.model(Some("devbox"));
        let root = &mut model.tab_mut("devbox/w1:t1").unwrap().root;
        assert_eq!(root.find("devbox/w1:p3").unwrap().content(), Some(&Content::Mod { name: "files".into(), props: json!({ "root": "src" }) }));
        root.find_mut("devbox/w1:p3").unwrap().size = Some(Size::Px { px: 300.0 });
        root.find_mut("devbox/w1:p1").unwrap().hidden = true;
        root.find_mut("devbox/s:w1:p1:w1:p2").unwrap().gap = Some(4.0);
        let wanted = root.clone();
        let intent = day.shared.arranged("devbox/w1:t1", &wanted, Some("devbox")).unwrap();
        day.shared.act(intent).unwrap();
        let shown = day.model(Some("devbox"));
        let shown = &shown.tab("devbox/w1:t1").unwrap().root;
        let part = |root: &Node, id: &str| { let n = root.find(id).unwrap(); (n.size, n.hidden, n.gap) };
        for id in ["devbox/w1:p1", "devbox/w1:p3", "devbox/s:w1:p1:w1:p2"] { assert_eq!(part(shown, id), part(&wanted, id), "{id}"); }
        assert_eq!(day.shared.arranged("devbox/w1:t1", shown, Some("devbox")), None);
        assert!(!serde_json::to_string(day.shared.layout()).unwrap().contains("devbox"), "the machine is not in its own layout");
    }

    #[test]
    fn the_place_of_a_closed_pane_goes_to_the_one_before_it() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        let c = day.beside(&b, Axis::Row);
        let layout = day.shared.without(&b);
        assert!(layout.is_some());
        day.shared.act(Intent::Close { what: What::Pane(b), layout, named: None, by: me(), now_ms: 2 }).unwrap();
        assert_eq!(sizes(&day.model(None).spaces[0].tabs[0].root), [(a, 0.75), (c, 0.25)]);
    }

    #[test]
    fn it_is_done_at_once_written_later_and_done_again_on_a_newer_layout() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let (layout, version) = day.shared.write().unwrap();
        assert_eq!(day.shared.write(), None, "one at a time");
        let (told, hears) = async_channel::bounded(1);
        // Done while that is under way.
        day.shared.act_and_tell(Intent::Close { what: What::Pane(a.clone()), layout: None, named: None, by: me(), now_ms: 2 }, Some(told)).unwrap();
        assert!(day.shared.layout().workspaces.is_empty());
        let follows = day.shared.written(layout.clone(), version + 1);
        assert_eq!(follows.ends, [""; 0], "that one is not written yet");
        assert_eq!(follows.labels[0].0, "t1");
        assert!(hears.try_recv().is_err());
        // Another window named the space meanwhile.
        let (_, version) = day.shared.write().unwrap();
        let newer = layout.apply(&Intent::Rename { what: What::Workspace("w1".into()), name: Some("shop".into()) }).unwrap().layout;
        assert!(!day.shared.read(newer, version + 1), "it is closed here all the same");
        let (layout, version) = day.shared.write().unwrap();
        assert_eq!(day.shared.written(layout, version + 1), Follows { ends: vec!["t1".into()], labels: vec![] });
        assert_eq!(hears.try_recv(), Ok(Ok(())));
        assert!(day.shared.is_saved() && day.shared.write().is_none());
        // What it was about is gone.
        let (told, hears) = async_channel::bounded(1);
        let b = day.start(space("docs"));
        let (layout, version) = day.shared.write().unwrap();
        day.shared.written(layout, version + 1);
        day.shared.act_and_tell(Intent::Rename { what: What::Pane(b), name: Some("logs".into()) }, Some(told)).unwrap();
        assert!(day.shared.read(Layout::default(), version + 2));
        assert!(matches!(hears.try_recv(), Ok(Err(_))) && day.shared.is_saved());
    }

    #[test]
    fn what_the_app_knows_of_a_pane_goes_with_it_in_a_swap() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        let mut model = day.model(None);
        let pane = model.tab_mut("w1:t1").unwrap().root.find_mut(&a).unwrap();
        (pane.min, pane.size) = (Some(200.0), Some(Size::Px { px: 300.0 }));
        let intent = day.shared.arranged("w1:t1", &model.tabs().next().unwrap().root, None).unwrap();
        day.shared.act(intent).unwrap();

        let mut model = day.model(None);
        model.swap_panes(&a, &b).unwrap();
        let root = model.tabs().next().unwrap().root.clone();
        day.shared.act(Intent::Swap { one: a.clone(), other: b.clone() }).unwrap();
        if let Some(rest) = day.shared.arranged("w1:t1", &root, None) { day.shared.act(rest).unwrap(); }
        let shown = day.model(None).tabs().next().unwrap().root.clone();
        let of = |id: &str| { let pane = shown.find(id).unwrap(); (pane.min, matches!(pane.size, Some(Size::Px { px: 300.0 }))) };
        assert_eq!((of(&a), of(&b)), ((Some(200.0), false), (None, true)));
        assert_eq!(shown.children().iter().map(|c| c.id.as_str()).collect::<Vec<_>>(), [&b, &a]);
    }

    #[test]
    fn a_write_without_an_answer_is_not_done_twice() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        let (layout, version) = day.shared.write().unwrap();
        day.shared.written(layout, version + 1);
        let order = |shared: &Shared| shared.layout().workspaces.iter().flat_map(|s| &s.tabs).map(|t| t.layout.panes().join(" ")).collect::<Vec<_>>();
        let swap = Intent::Swap { one: a.clone(), other: b.clone() };
        let tab = Intent::Show { content: Box::new(mod_pane("files", Value::Null)), to: Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None } };
        for act in [swap.clone(), tab, Intent::Close { what: What::Pane(b.clone()), layout: None, named: None, by: me(), now_ms: 2 }] { day.shared.act(act).unwrap(); }
        let (sent, version) = day.shared.write().unwrap();
        day.shared.not_written();
        let done = [a.clone(), "w1:p3".to_owned()];
        assert_eq!(order(&day.shared), done);
        // The next look says that it is there, as the core gives it back.
        let back = |layout: &Layout| Layout::read(json!(layout)).unwrap();
        assert_eq!(day.shared.found(&back(&sent), version + 1).unwrap().ends, ["t2"]);
        assert_eq!((order(&day.shared), day.shared.is_saved(), day.shared.version), (done.to_vec(), true, version + 1));
        // It was not there, so it is sent again, and then the first one comes late.
        let c = day.beside(&a, Axis::Row);
        let (layout, version) = day.shared.write().unwrap();
        day.shared.written(layout.clone(), version + 1);
        day.shared.act(Intent::Swap { one: a.clone(), other: c.clone() }).unwrap();
        let (first, version) = day.shared.write().unwrap();
        day.shared.not_written();
        assert!(day.shared.found(&back(&layout), version).is_none());
        day.shared.read(layout, version);
        day.shared.act(Intent::Rename { what: What::Pane(c.clone()), name: Some("logs".into()) }).unwrap();
        day.shared.write().unwrap();
        assert!(day.shared.found(&back(&first), version + 1).is_some());
        assert_eq!((order(&day.shared)[0].clone(), day.shared.is_saved()), (format!("{c} {a}"), false), "the name is still to be written");
    }

    #[test]
    fn what_the_core_never_takes_is_taken_back_and_the_rest_goes_on() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let (layout, version) = day.shared.write().unwrap();
        day.shared.written(layout, version + 1);
        let name = |name: &str| Intent::Rename { what: What::Workspace("w1".into()), name: Some(name.into()) };
        let (told, hears) = async_channel::bounded(1);
        day.shared.act(name("shop")).unwrap();
        day.shared.act_and_tell(Intent::Rename { what: What::Pane(a.clone()), name: Some("too long".into()) }, Some(told)).unwrap();
        day.shared.act(Intent::Rename { what: What::Tab("w1:t1".into()), name: Some("tests".into()) }).unwrap();
        // The core: a document with that name is too large for it.
        let mut core = version + 1;
        let mut write = |shared: &mut Shared| {
            let (layout, _) = shared.write().unwrap();
            if json!(layout).to_string().contains("too long") { return shared.refused("too large"); }
            core += 1;
            shared.written(layout, core);
            None
        };
        assert_eq!([(); 4].map(|()| write(&mut day.shared)), [None, None, Some(false), None]);
        assert_eq!(hears.try_recv(), Ok(Err(NotWritten::Never("too large".into()))));
        let space = &day.shared.layout().workspaces[0];
        assert_eq!((space.name.as_deref(), space.tabs[0].name.as_deref(), space.tabs[0].panes[&a].label.as_deref()), (Some("shop"), Some("tests"), None));
        assert!(day.shared.is_saved() && !day.shared.alone);
    }

    /// Between two writes this window gives ids that another one gives, too: it may have written first.
    #[test]
    fn what_was_done_is_done_again_to_the_same_programs() {
        let close = |what: What| Intent::Close { what, layout: None, named: None, by: me(), now_ms: 2 };
        let tab = |space: &str| Spot::NewTab { workspace: space.into(), name: None, automatic: false, asked_for: None, at: None };
        let detach = |pane: &str| Intent::Detach { pane: pane.into(), now_ms: 2 };
        let ids = |shared: &Shared| shared.layout().workspaces[0].tabs.iter().map(|t| t.panes.values().map(|p| p.terminal.clone().unwrap()).collect::<Vec<_>>().join("+")).collect::<Vec<_>>();
        // `t1` is written, and `t2` in a tab of its own is not. Another window made one with the same ids.
        let start = |acts: &[Intent], theirs: &[Intent]| {
            let mut day = Day::new();
            day.start(space("storefront"));
            let (saved, version) = day.shared.write().unwrap();
            day.shared.written(saved.clone(), version + 1);
            assert_eq!(day.start(tab("w1")), "w1:p2");
            for act in acts { day.shared.act(act.clone()).unwrap(); }
            let newer = theirs.iter().fold(saved, |layout, act| layout.apply(act).unwrap().layout);
            day.shared.read(newer, version + 2);
            day.shared
        };
        let adopt = |terminal: &str, to: Spot| Intent::Adopt { terminal: terminal.into(), content: Box::new(Pane::new(terminal.into())), to };
        let theirs = [adopt("theirs", tab("w1"))];
        for what in [What::Tab("w1:t2".into()), What::Pane("w1:p2".into())] {
            let shared = start(&[close(what)], &theirs);
            assert_eq!((ids(&shared), shared.layout().closing.keys().map(String::as_str).collect::<Vec<_>>()), (vec!["t1".to_owned(), "theirs".into()], vec!["t2"]));
            assert_eq!(shared.waiting.last().unwrap().ends, ["t2"]);
        }
        let shared = start(&[detach("w1:p2")], &theirs);
        assert_eq!((ids(&shared), &*shared.layout().detached[0].terminal), (vec!["t1".to_owned(), "theirs".into()], "t2"));
        assert_eq!(ids(&start(&[Intent::MoveTab { tab: "w1:t2".into(), at: 0 }], &theirs)), ["t2", "t1", "theirs"]);
        // A name and a place go with them, too.
        let shared = start(&[Intent::Rename { what: What::Tab("w1:t2".into()), name: Some("mine".into()) }, adopt("t3", Spot::Beside { pane: "w1:p2".into(), split: Split::Right, ratio: 0.5, before: false })], &theirs);
        assert_eq!(shared.layout().workspaces[0].tabs.iter().map(|t| t.name.as_deref()).collect::<Vec<_>>(), [None, None, Some("mine")]);
        assert_eq!(ids(&shared), ["t1", "theirs", "t2+t3"]);
        // Somebody else's program is there now, too: that one does not end.
        let beside = adopt("theirs", Spot::Beside { pane: "w1:p1".into(), split: Split::Right, ratio: 0.5, before: false });
        for what in [What::Tab("w1:t1".into()), What::Workspace("w1".into())] {
            let shared = start(&[close(what)], std::slice::from_ref(&beside));
            assert_eq!((ids(&shared), shared.layout().closing.len()), (vec!["t1+theirs".to_owned(), "t2".into()], 0));
        }
        // One of two is gone: the other is still closed.
        let shared = start(&[adopt("t3", Spot::Beside { pane: "w1:p1".into(), split: Split::Right, ratio: 0.5, before: false }), close(What::Tab("w1:t1".into()))], &[close(What::Pane("w1:p1".into())), adopt("theirs", Spot::NewWorkspace { cwd: "/".into(), name: None, tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None })]);
        assert!(!shared.layout().closing.contains_key("theirs") && shared.layout().terminals().contains("theirs"), "{:?}", shared.layout());
    }

    #[test]
    fn a_drag_is_one_change_unless_a_write_took_the_last_one() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        day.beside(&a, Axis::Row);
        let to = |shared: &mut Shared, share: f32| {
            let mut model = Model::default();
            shared.show(&mut model, None, &Elsewhere::default());
            let root = &mut model.spaces[0].tabs[0].root;
            root.children_mut().unwrap()[0].size = Some(Size::Weight { weight: share });
            root.children_mut().unwrap()[1].size = Some(Size::Weight { weight: 1.0 - share });
            let intent = shared.arranged("w1:t1", root, None).unwrap();
            shared.act(intent).unwrap();
            shared.waiting.len()
        };
        let before = day.shared.waiting.len();
        assert_eq!([0.4, 0.3, 0.2].map(|share| to(&mut day.shared, share)), [before + 1; 3]);
        day.shared.write().unwrap();
        assert_eq!([0.6, 0.7].map(|share| to(&mut day.shared, share)), [before + 2; 2]);
    }

    /// A pane goes elsewhere: what was not touched keeps what another program wrote there.
    #[test]
    fn what_the_app_does_not_know_of_a_part_stays_when_others_around_it_change() {
        // Each part says which panes it had.
        fn noted(tree: &mut Value) -> String {
            let name = if let Some(pane) = tree["pane"].as_str() { pane.trim_start_matches("w1:p").to_owned() } else {
                let sides = ["first", "second"].map(|side| noted(&mut tree[side]));
                format!("({}{})", sides[0], sides[1])
            };
            tree["tui"] = json!({ "was": name });
            name
        }
        fn kept(tree: &Value) -> Vec<String> {
            let own = if tree["tui"].is_null() { "new".to_owned() } else { tree["tui"]["was"].as_str().unwrap().to_owned() };
            std::iter::once(own).chain(["first", "second"].into_iter().filter(|side| tree[*side].is_object()).flat_map(|side| kept(&tree[side]))).collect()
        }
        let pane = |n: usize| json!({ "pane": format!("w1:p{n}") });
        let split = |split: &str, first: Value, second: Value| json!({ "split": split, "ratio": 0.4, "first": first, "second": second });
        // 1 2 | 3 over (4 5), over 6 7.
        let mut layout = split("down", split("right", split("right", pane(1), pane(2)), split("down", pane(3), split("right", pane(4), pane(5)))), split("right", pane(6), pane(7)));
        layout["first"]["app"] = json!({ "gap": 4.0 });
        noted(&mut layout);
        let panes: serde_json::Map<_, _> = (1..=7).map(|n| (format!("w1:p{n}"), json!({ "terminal": format!("t{n}"), "number": n }))).collect();
        let document = json!({ "schema": 1, "next_ws": 2, "workspaces": [{ "id": "w1", "cwd": "/code", "next_tab": 2, "next_pane": 8, "tabs": [{ "id": "w1:t1", "root": "w1:p1", "layout": layout, "panes": panes }] }] });
        for machine in [None, Some("devbox")] {
            let id = |n: usize| qualify(&format!("w1:p{n}"), machine);
            for (from, to, edge, now) in [
                // 5 under 3: only the split between these two is new.
                (5, 3, Edge::Bottom, "(((12)(3(45)))(67)) ((12)(3(45))) (12) 1 2 (3(45)) new 3 5 4 (67) 6 7"),
                // 7 left of 6 changes that split alone.
                (7, 6, Edge::Left, "(((12)(3(45)))(67)) ((12)(3(45))) (12) 1 2 (3(45)) 3 (45) 4 5 new 7 6"),
                // 6 right of 2.
                (6, 2, Edge::Right, "(((12)(3(45)))(67)) ((12)(3(45))) (12) 1 new 2 6 (3(45)) 3 (45) 4 5 7"),
            ] {
                let mut shared = Shared::default();
                shared.read(Layout::read(document.clone()).unwrap(), 1);
                let mut model = Model::default();
                shared.show(&mut model, machine, &Elsewhere::default());
                assert!(model.move_pane(&id(from), &id(to), Some(edge)));
                let tab = qualify("w1:t1", machine);
                let root = &model.tab(&tab).unwrap().root;
                for intent in shared.moved(&tab, root, &id(from), &id(to), edge, machine) { shared.act(intent).unwrap(); }
                let tree = json!(shared.layout().workspaces[0].tabs[0].layout);
                assert_eq!((kept(&tree).join(" ").as_str(), &tree["first"]["app"]), (now, &json!({ "gap": 4.0 })));
                let mut shown = Model::default();
                shared.show(&mut shown, machine, &Elsewhere::default());
                let drawn = |root: &Node| (root.panes().iter().map(|p| p.id.clone()).collect::<Vec<_>>(), [root, &root.children()[0]].map(|part| sizes(part).into_iter().map(|(_, size)| size).collect::<Vec<_>>()));
                assert_eq!(drawn(&shown.tab(&tab).unwrap().root), drawn(root), "as the window had it");
            }
        }
    }

    /// However it was split, by whom, and with what the app doesn't know.
    #[test]
    fn a_layout_that_is_only_shown_is_not_changed() {
        let pane = |n: usize| json!({ "pane": format!("w1:p{n}") });
        let split = |split: &str, ratio: f64, first: Value, second: Value| json!({ "split": split, "ratio": ratio, "first": first, "second": second });
        let with = |mut part: Value, app: Value| { part["app"] = app; part };
        for layout in [
            pane(1),
            split("right", 0.3, pane(1), split("right", 0.123_456, pane(2), pane(3))),
            split("right", 0.7, split("right", 0.001, pane(1), pane(2)), split("down", 0.4, pane(3), split("right", 0.5, pane(4), pane(5)))),
            split("down", 0.25, split("down", 0.333_333, pane(1), split("down", 0.999, pane(2), pane(3))), pane(4)),
            with(split("right", 0.3, pane(1), split("down", 0.6, pane(2), with(pane(3), json!({ "hidden": true, "later": [1] })))), json!({ "px": [320, null] })),
            split("down", 0.5, pane(1), with(split("down", 0.2, pane(2), pane(3)), json!({ "gap": 4.0, "tint": "red" }))),
        ] {
            let panes: serde_json::Map<_, _> = (1..=5).filter(|n| layout.to_string().contains(&format!("w1:p{n}\""))).map(|n| (format!("w1:p{n}"), json!({ "terminal": format!("t{n}"), "number": n }))).collect();
            let document = json!({ "schema": 1, "next_ws": 2, "workspaces": [{ "id": "w1", "cwd": "/code", "next_tab": 2, "next_pane": 6, "tabs": [{ "id": "w1:t1", "root": "w1:p1", "layout": layout, "panes": panes }] }] });
            let mut shared = Shared::default();
            shared.read(Layout::read(document).unwrap(), 1);
            for machine in [None, Some("devbox")] {
                let mut model = Model::default();
                shared.show(&mut model, machine, &Elsewhere::default());
                assert_eq!(model.tabs().map(|tab| shared.arranged(&tab.id, &tab.root, machine)).collect::<Vec<_>>(), [None], "{layout}");
            }
            assert!(shared.is_saved());
        }
    }

    /// Somebody else wrote first: a close ends what was there when a person did it, and nothing new.
    /// A border that is dragged in a tab where not every pane is seen: those keep their place beside the same panes.
    #[test]
    fn a_tab_keeps_the_panes_that_are_not_seen() {
        let leaf = |pane: &str| Box::new(Tree::leaf(pane.to_owned()));
        let both = |split: Split, ratio: f32, first: Box<Tree>, second: Box<Tree>| Box::new(Tree::Split { split, ratio, first, second, extra: Extra::new() });
        let all = |ratio: f32| *both(Split::Right, ratio, both(Split::Down, 0.3, leaf("w1:p1"), leaf("w1:p2")), both(Split::Down, 0.5, leaf("w1:p3"), both(Split::Right, 0.25, leaf("w1:p4"), leaf("w1:p5"))));
        for unseen in [vec!["w1:p2"], vec!["w1:p4"], vec!["w1:p1", "w1:p5"], vec!["w1:p4", "w1:p5"]] {
            let (old, moved) = (all(0.5), all(0.7));
            let mut tab = apollo_layout::Tab { id: "w1:t1".into(), layout: moved.clone(), name: None, automatic: false, asked_for: None, root: "w1:p1".into(), panes: Default::default(), extra: Extra::new() };
            for pane in old.panes() { tab.panes.insert(pane.to_owned(), Pane::new(pane.to_owned())); }
            let seen = |tree: &Tree| tree.clone().retain(&mut |pane| !unseen.contains(&pane)).unwrap();
            let node = root(&tab, &seen(&moved), &str::to_owned);
            assert_eq!(with_unseen(&node, &old, None), Some(moved.clone()), "{unseen:?}");
        }
    }

    /// Before the core had it, after it, and when it never went out: nothing ends that nobody asked for now.
    #[test]
    fn a_close_is_not_written_again_after_the_line_was_lost() {
        let close = || Intent::Close { what: What::Tab("w1:t2".into()), layout: None, named: None, by: me(), now_ms: 2 };
        for (case, arrives, waits) in [("before the core had it", false, false), ("after the core had it", true, false), ("never sent", false, true)] {
            let mut day = Day::new();
            day.start(space("storefront"));
            day.start(Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None });
            let (saved, version) = day.shared.write().unwrap();
            day.shared.written(saved.clone(), version + 1);
            if waits { day.shared.act(Intent::Rename { what: What::Workspace("w1".into()), name: Some("Shop".into()) }).unwrap(); day.shared.write().unwrap(); }
            day.shared.act(close()).unwrap();
            let sent = if waits { None } else { day.shared.write() };
            // Either the core says that it can't be reached, or the next answer does.
            if waits { day.shared.not_written(); day.shared.give_up("away"); } else { day.shared.line_lost(); }
            assert!(day.shared.has_lost(), "{case}");
            let (now, at) = if arrives { (sent.unwrap().0, version + 2) } else { (saved, version + 1) };
            let found = day.shared.found(&now, at);
            if found.is_none() { day.shared.read(now, at); }
            assert_eq!(found.map(|follows| follows.ends), arrives.then(|| vec!["t2".to_owned()]), "{case}");
            assert_eq!((day.shared.take_unclosed(), day.shared.has_lost()), (!arrives, false), "{case}");
            assert_eq!(day.shared.layout().terminals().contains("t2"), !arrives, "{case}");
            // What ends nothing is still written.
            let next = day.shared.write().map(|(layout, _)| (layout.closing.is_empty(), layout.workspaces[0].name.clone()));
            assert_eq!(next, waits.then(|| (true, Some("Shop".into()))), "{case}");
        }
    }

    /// A close that stood behind another write when the line went: what the core has is read before anything is written.
    #[test]
    fn a_close_that_was_not_sent_is_dropped_with_the_line_too() {
        for (case, answer) in [("its reply is lost", false), ("its reply comes late, after the line was back", true)] {
            let mut day = Day::new();
            day.start(space("storefront"));
            day.start(Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None });
            let (saved, version) = day.shared.write().unwrap();
            day.shared.written(saved, version + 1);
            day.shared.act(Intent::Rename { what: What::Workspace("w1".into()), name: Some("Shop".into()) }).unwrap();
            let (renamed, _) = day.shared.write().unwrap();
            day.shared.act(Intent::Close { what: What::Tab("w1:t2".into()), layout: None, named: None, by: me(), now_ms: 2 }).unwrap();
            day.shared.line_lost();
            if answer {
                day.shared.written(renamed.clone(), version + 2);
                assert_eq!(day.shared.write(), None, "{case}: read first");
                assert!(!day.shared.read(renamed, version + 2) || day.shared.layout().terminals().contains("t2"));
            } else if day.shared.found(&renamed, version + 2).is_none() { day.shared.read(renamed, version + 2); }
            assert!(day.shared.take_unclosed() && day.shared.is_saved() && day.shared.layout().terminals().contains("t2"), "{case}");
        }
    }

    /// A name for a joined space that waits while somebody takes that part out, or joins it with another one.
    #[test]
    fn a_name_for_a_mark_is_written_only_while_the_space_has_that_mark() {
        let mark = |id: &str, name: &str, named_ms: u64| Some(apollo_layout::Group { id: id.into(), name: Some(name.into()), named_ms, extra: Default::default() });
        let (one, other) = ("g-0000000000000001", "g-0000000000000002");
        let set = |group: Option<apollo_layout::Group>| Intent::Group { workspace: "w1".into(), group };
        for (theirs, mine, is) in [
            (set(None), set(mark(one, "Market", 9)), None), (set(mark(other, "Docs", 5)), set(mark(one, "Market", 9)), Some((other, "Docs"))),
            (set(mark(other, "Docs", 5)), set(None), Some((other, "Docs"))), (set(mark(one, "Store", 5)), set(mark(one, "Market", 9)), Some((one, "Market"))),
        ] {
            let mut day = Day::new();
            day.start(space("storefront"));
            day.shared.act(set(mark(one, "Shop", 1))).unwrap();
            let (saved, version) = day.shared.write().unwrap();
            day.shared.written(saved.clone(), version + 1);
            day.shared.act(mine).unwrap();
            day.shared.write().unwrap();
            day.shared.read(saved.apply(&theirs).unwrap().layout, version + 2);
            assert_eq!(day.shared.layout().workspaces[0].group().map(|group| (group.id, group.name.unwrap())), is.map(|(id, name)| (id.to_owned(), name.to_owned())));
        }
    }

    #[test]
    fn a_close_done_again_is_refused_when_anything_new_is_in_it() {
        let empty = || Box::new(Pane { terminal: None, ..Pane::default() });
        let beside = |pane: &str| Spot::Beside { pane: pane.into(), split: Split::Right, ratio: 0.5, before: false };
        let tab = || Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None };
        let begin = |to: Spot| Intent::Begin { op: "theirs".into(), content: empty(), to, by: me(), now_ms: 1 };
        let files = |root: &str, to: Spot| Intent::Show { content: Box::new(mod_pane("files", json!({ "root": root }))), to };
        let close = |what: What| Intent::Close { what, layout: None, named: None, by: me(), now_ms: 2 };
        let ended = |terminal: &str| Intent::Ended { terminal: terminal.into(), kept: true, layout: None, by: me(), now_ms: 2 };
        // t1 and t2 beside each other, t3 in a tab of its own.
        let closed = |before: &[Intent], what: What, theirs: &[Intent]| {
            let mut day = Day::new();
            let first = day.start(space("storefront"));
            day.beside(&first, Axis::Row);
            day.start(tab());
            for act in before { day.shared.act(act.clone()).unwrap(); }
            let (saved, version) = day.shared.write().unwrap();
            day.shared.written(saved.clone(), version + 1);
            let (told, hears) = async_channel::bounded(1);
            day.shared.act_and_tell(close(what), Some(told)).unwrap();
            day.shared.write().unwrap();
            day.shared.read(theirs.iter().fold(saved, |layout, act| layout.apply(act).unwrap().layout), version + 2);
            let refused = matches!(hears.try_recv(), Ok(Err(_)));
            assert_eq!(refused, day.shared.is_saved());
            assert_eq!(refused, day.shared.layout().closing.is_empty() && !day.shared.layout().pending.values().any(|p| p.closed), "a start is not ended either");
            !refused
        };
        let (one, all, pane) = (|| What::Tab("w1:t1".into()), || What::Workspace("w1".into()), || What::Pane("w1:p1".into()));
        for (theirs, in_tab, in_pane) in [
            (begin(beside("w1:p1")), true, false),
            (begin(Spot::Again { pane: "w1:p1".into() }), true, true),
            (begin(tab()), false, false),
            (files("src", beside("w1:p1")), true, false),
            (files("src", tab()), false, false),
        ] {
            let done = [one(), all(), pane()].map(|what| closed(&[], what, std::slice::from_ref(&theirs)));
            assert_eq!(done, [!in_tab, false, !in_pane], "{theirs:?}");
        }
        // It was there already, or is no more.
        for known in [begin(beside("w1:p1")), begin(tab()), files("src", beside("w1:p1"))] { assert!(closed(std::slice::from_ref(&known), all(), &[ended("t3")]), "{known:?}"); }
        for theirs in [vec![], vec![ended("t1")], vec![ended("t2"), ended("t3")]] { assert!(closed(&[], all(), &theirs) && closed(&[], one(), &theirs), "{theirs:?}"); }
        assert!(!closed(&[], one(), &[ended("t1"), ended("t2")]), "nothing is left to close");
        // Two windows opened a tab without a program, with the same id: only the own one closes.
        let mut day = Day::new();
        day.start(space("storefront"));
        let (saved, version) = day.shared.write().unwrap();
        day.shared.written(saved.clone(), version + 1);
        day.shared.act(files("mine", tab())).unwrap();
        day.shared.act(close(What::Tab("w1:t2".into()))).unwrap();
        day.shared.read(saved.apply(&files("theirs", tab())).unwrap().layout, version + 2);
        assert!(day.shared.layout().panes().any(|(.., pane)| pane.app.as_ref().is_some_and(|app| app["props"]["root"] == "theirs")), "{:?}", day.shared.layout());
    }

    /// What came to a pane after it moved stays beside it.
    #[test]
    fn a_pane_that_moved_does_not_move_again() {
        for arrived in [true, false] {
            let mut day = Day::new();
            let a = day.start(space("storefront"));
            let b = day.beside(&a, Axis::Row);
            let (before, version) = day.shared.write().unwrap();
            day.shared.written(before.clone(), version + 1);
            let to = Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None };
            day.shared.act(Intent::MovePane { pane: b.clone(), to }).unwrap();
            let (sent, _) = day.shared.write().unwrap();
            day.shared.not_written();
            let to = Spot::Beside { pane: b.clone(), split: Split::Right, ratio: 0.5, before: false };
            let theirs = if arrived { &sent } else { &before }.apply(&Intent::Adopt { terminal: "theirs".into(), content: Box::new(Pane::new("theirs".into())), to }).unwrap().layout;
            day.shared.read(theirs, version + 2);
            let tabs: Vec<_> = day.shared.layout().workspaces[0].tabs.iter().map(|t| t.panes.len()).collect();
            assert_eq!(tabs, if arrived { [1, 2] } else { [2, 1] });
        }
    }

    /// Somebody else closed the tab that this window puts into another one: nothing of that write arrived, so
    /// what was done in the same one is done again.
    #[test]
    fn a_tab_that_was_closed_meanwhile_did_not_go_into_the_other_one() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        day.start(Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None });
        let (before, version) = day.shared.write().unwrap();
        day.shared.written(before.clone(), version + 1);
        day.shared.act(Intent::MergeTab { tab: "w1:t2".into(), into: What::Tab("w1:t1".into()), split: Split::Down, ratio: 0.5, before: false }).unwrap();
        day.shared.act(Intent::Swap { one: a.clone(), other: b.clone() }).unwrap();
        day.shared.write().unwrap();
        let theirs = before.apply(&Intent::Close { what: What::Tab("w1:t2".into()), layout: None, named: None, by: me(), now_ms: 2 }).unwrap().layout;
        day.shared.read(theirs, version + 2);
        assert_eq!(day.shared.layout().workspaces[0].tabs[0].layout.panes(), [b.as_str(), a.as_str()], "the swap is not lost");
    }

    /// What only the app knows of a row or column is still there after a step in it.
    #[test]
    fn a_step_keeps_the_gap_of_what_it_goes_through() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        let c = day.beside(&b, Axis::Column);
        let gaps = |day: &Day| { let root = &day.model(None).spaces[0].tabs[0].root; (root.gap, root.children()[1].gap) };
        let mut root = day.model(None).spaces[0].tabs[0].root.clone();
        root.gap = Some(4.0);
        root.children_mut().unwrap()[1].gap = Some(9.0);
        let look = day.shared.arranged("w1:t1", &root, None).unwrap();
        day.shared.act(look).unwrap();
        assert_eq!(gaps(&day), (Some(4.0), Some(9.0)));
        day.shared.act(Intent::StepPane { pane: c.clone(), to: apollo_layout::Side::Up, unseen: Vec::new() }).unwrap();
        assert_eq!(day.shared.layout().workspaces[0].tabs[0].layout.panes(), [a.as_str(), c.as_str(), b.as_str()]);
        assert_eq!(gaps(&day), (Some(4.0), Some(9.0)));
    }

    /// A tab that went into another one, or a pane that went a step, and no answer: it is done once.
    #[test]
    fn a_tab_that_went_into_a_tab_and_a_step_are_not_done_twice() {
        for arrived in [true, false] {
            let mut day = Day::new();
            let a = day.start(space("storefront"));
            let b = day.start(Spot::NewTab { workspace: "w1".into(), name: Some("Cart tests".into()), automatic: false, asked_for: None, at: None });
            let c = day.beside(&b, Axis::Column);
            let d = day.beside(&c, Axis::Row);
            let (before, version) = day.shared.write().unwrap();
            day.shared.written(before.clone(), version + 1);
            let (told, hears) = async_channel::bounded(2);
            day.shared.act_and_tell(Intent::MergeTab { tab: "w1:t2".into(), into: What::Pane(a.clone()), split: Split::Right, ratio: 0.5, before: false }, Some(told.clone())).unwrap();
            day.shared.act_and_tell(Intent::StepPane { pane: a.clone(), to: apollo_layout::Side::Right, unseen: Vec::new() }, Some(told)).unwrap();
            let wanted = day.shared.layout().workspaces[0].clone();
            assert_eq!((wanted.tabs.len(), wanted.tabs[0].layout.panes()), (1, vec![a.as_str(), b.as_str(), c.as_str(), d.as_str()]));
            let (sent, _) = day.shared.write().unwrap();
            day.shared.not_written();
            let now = if arrived { sent } else { before };
            if day.shared.found(&now, version + 2).is_none() {
                day.shared.read(now, version + 2);
                let (layout, version) = day.shared.write().unwrap();
                day.shared.written(layout, version + 1);
            }
            assert_eq!(day.shared.layout().workspaces[0], wanted, "{arrived}");
            assert_eq!((hears.try_recv(), hears.try_recv(), day.shared.is_saved()), (Ok(Ok(())), Ok(Ok(())), true), "{arrived}");
        }
    }

    /// The answer to a write is lost, and somebody else writes before this window looks. Its mark says
    /// that it is there, also for what no other sign tells; after many writes that is gone.
    #[test]
    fn what_arrived_without_an_answer_is_not_done_twice_when_others_wrote_after_it() {
        let name = |name: &str| Intent::Rename { what: What::Workspace("w1".into()), name: Some(name.into()) };
        let files = Intent::Show { content: Box::new(mod_pane("files", Value::Null)), to: Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None } };
        for (arrived, later) in [(true, 1), (true, 40), (false, 1)] {
            let mut day = Day::new();
            let a = day.start(space("storefront"));
            let b = day.beside(&a, Axis::Row);
            let (before, version) = day.shared.write().unwrap();
            day.shared.written(before.clone(), version + 1);
            let (told, hears) = async_channel::bounded(1);
            day.shared.act(Intent::Swap { one: a.clone(), other: b.clone() }).unwrap();
            day.shared.act_and_tell(files.clone(), Some(told)).unwrap();
            let (sent, _) = day.shared.write().unwrap();
            day.shared.not_written();
            // Not sent yet.
            day.shared.act(Intent::Rename { what: What::Pane(a.clone()), name: Some("logs".into()) }).unwrap();
            let mut theirs = if arrived { &sent } else { &before }.apply(&name("shop")).unwrap().layout;
            for n in 0..later { theirs.mark(n); }
            let follows = day.shared.found(&theirs, version + 2);
            assert_eq!(follows.is_some(), arrived && later == 1);
            if follows.is_none() { day.shared.read(theirs, version + 2); }
            let shown = &day.shared.layout().workspaces[0];
            assert_eq!(shown.tabs.iter().map(|t| t.layout.panes().join(" ")).collect::<Vec<_>>(), [format!("{b} {a}"), "w1:p3".into()], "{arrived} {later}");
            assert_eq!((shown.name.as_deref(), shown.tabs[0].panes[&a].label.as_deref(), day.shared.waiting.len()), (Some("shop"), Some("logs"), if arrived { 1 } else { 3 }));
            assert_eq!(hears.try_recv().is_ok_and(|told| told.is_ok()), arrived);
        }
    }

    /// A pane that moved in its own tab: nothing but the mark says so, and the other client moved it on.
    #[test]
    fn what_somebody_changed_after_a_write_without_an_answer_stays() {
        let mut day = Day::new();
        let a = day.start(space("storefront"));
        let b = day.beside(&a, Axis::Row);
        let c = day.beside(&b, Axis::Row);
        let (layout, version) = day.shared.write().unwrap();
        day.shared.written(layout, version + 1);
        let beside = |pane: &str, to: &str| Intent::MovePane { pane: pane.into(), to: Spot::Beside { pane: to.into(), split: split(Axis::Row), ratio: 0.5, before: true } };
        day.shared.act(beside(&c, &a)).unwrap();
        day.shared.act(Intent::Close { what: What::Pane(b.clone()), layout: None, named: None, by: me(), now_ms: 2 }).unwrap();
        let (sent, _) = day.shared.write().unwrap();
        day.shared.not_written();
        let mut theirs = sent.apply(&beside(&a, &c)).unwrap().layout;
        theirs.mark(1);
        let follows = day.shared.found(&theirs, version + 2).unwrap();
        assert_eq!((follows.ends, day.shared.is_saved(), day.shared.version), (vec!["t2".to_owned()], true, version + 2));
        assert_eq!(day.shared.layout().workspaces[0].tabs[0].layout.panes(), [a.as_str(), c.as_str()]);
        assert_eq!(day.shared.layout(), &theirs);
    }

    /// The same, but so many wrote after it that nobody knows: the move isn't made over what they did.
    #[test]
    fn a_move_that_may_be_there_already_is_not_made_again_after_many_writes() {
        let before_a = Intent::MovePane { pane: "w1:p2".into(), to: Spot::Beside { pane: "w1:p1".into(), split: split(Axis::Row), ratio: 0.5, before: true } };
        let swap = Intent::Swap { one: "w1:p1".into(), other: "w1:p2".into() };
        for (act, later, order) in [(&before_a, 40, ["w1:p1", "w1:p2"]), (&before_a, 1, ["w1:p2", "w1:p1"]), (&swap, 40, ["w1:p1", "w1:p2"]), (&swap, 1, ["w1:p2", "w1:p1"])] {
            let mut day = Day::new();
            let a = day.start(space("storefront"));
            day.beside(&a, Axis::Row);
            let (before, version) = day.shared.write().unwrap();
            day.shared.written(before.clone(), version + 1);
            let (told, hears) = async_channel::bounded(1);
            day.shared.act_and_tell(act.clone(), Some(told)).unwrap();
            // However often it is tried, it is one write.
            let first = day.shared.write().unwrap();
            for _ in 0..3 {
                day.shared.not_written();
                assert_eq!(day.shared.write().as_ref(), Some(&first));
            }
            assert_eq!(day.shared.sent.len(), 1);
            day.shared.not_written();
            let mut theirs = before;
            for n in 0..later { theirs.mark(n); }
            assert!(day.shared.found(&theirs, version + 1 + later).is_none());
            day.shared.read(theirs, version + 1 + later);
            assert_eq!(day.shared.layout().workspaces[0].tabs[0].layout.panes(), order, "{later}");
            assert_eq!(hears.try_recv().is_ok_and(|told| told.is_err()), later == 40);
        }
    }
}
