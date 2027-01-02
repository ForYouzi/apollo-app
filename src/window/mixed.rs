//! Tabs with panes of several machines. A program keeps its real pane in the layout of its own machine, where it is started,
//! named, ended and repaired. That pane says in which other tab it is seen, and a pane without a program stands there
//! (`apollo_layout::shown`). A person only sees that one, and a command names it: here the real one is found.
use super::{shared::on, *};
use crate::{mirror::{local, qualify}, shared::{Elsewhere, Showing}};
use apollo_layout::{Intent, Pane, Shown, Spot, What};

/// A real pane that is seen in another tab.
#[derive(Clone, PartialEq)]
pub(super) struct Real { pub pane: String, view: String }

/// What everything together shows: by machine, and for each pane that shows a program its real one.
#[derive(Default)]
pub(super) struct Mixed {
    elsewhere: BTreeMap<String, Elsewhere>,
    real: HashMap<String, Real>,
    /// Programs that are being started to be seen in a tab of another machine: that one by its id, and the view.
    starts: HashMap<String, (String, String)>,
    tidy: Tidy,
}

/// Two looks at all layouts tell what a client left that died between two writes.
#[derive(Default)]
struct Tidy { first: Vec<Look>, now: BTreeMap<String, Option<Look>>, runs: bool }

#[derive(Clone)]
struct Look { machine: String, core: String, layout: apollo_layout::Layout, now_ms: u64 }

const TIDY: Duration = Duration::from_secs(60);

fn on_machine(name: &str) -> Option<&str> { (!name.is_empty()).then_some(name) }

impl AppWindow {
    /// The layout of a machine is another one now. What others show of it can change with it.
    pub(super) fn show_layouts(&mut self, machine: Option<&str>) {
        let (elsewhere, real) = self.with_sources(|names, from| {
            let mut all: BTreeMap<String, Elsewhere> = BTreeMap::new();
            let mut real = HashMap::new();
            let pane = |(at, id): &(usize, String)| from[*at].layout.panes().find(|(_, _, one, _)| one == id).map(|(.., pane)| pane);
            for (home, seen) in apollo_layout::shown_panes(from) {
                let (Some(program), Some(view)) = (pane(&home), pane(&seen).and_then(Pane::shows)) else { continue };
                let (runs, shows) = (on_machine(&names[home.0]), on_machine(&names[seen.0]));
                let showing = Showing { address: qualify(program.terminal.as_deref().unwrap_or_default(), runs), title: program.label.clone().filter(|name| !name.is_empty()), number: program.number };
                all.entry(names[seen.0].clone()).or_default().shows.insert(seen.1.clone(), showing);
                all.entry(names[home.0].clone()).or_default().unseen.insert(home.1.clone());
                real.insert(qualify(&seen.1, shows), Real { pane: qualify(&home.1, runs), view: view.view });
            }
            for (at, source) in from.iter().enumerate() {
                let of = all.entry(names[at].clone()).or_default();
                // Nobody names it yet, or any more. One of a machine that is not in the list here says so instead.
                let void = source.layout.panes().filter(|(_, _, id, pane)| !of.shows.contains_key(*id) && pane.shows().is_some_and(|shows| from.iter().any(|source| source.core == shows.core)));
                let void: Vec<String> = void.map(|(_, _, id, _)| id.to_owned()).collect();
                of.unseen.extend(void);
            }
            (all, real)
        });
        let none = Elsewhere::default();
        let shown: Vec<String> = self.documents.keys().filter(|name| on_machine(name) == machine || elsewhere.get(*name).unwrap_or(&none) != self.mixed.elsewhere.get(*name).unwrap_or(&none)).cloned().collect();
        for name in shown {
            let slot = &self.documents[&name];
            let seen = slot.seen.clone().map(crate::shared::Shared::only_to_show);
            seen.as_ref().unwrap_or(&slot.shared).show(&mut self.model, on_machine(&name), elsewhere.get(&name).unwrap_or(&none));
        }
        (self.mixed.elsewhere, self.mixed.real) = (elsewhere, real);
    }

    /// The pane where a program has its name and its end: for one that is seen in a tab of another machine the real one there.
    pub(super) fn at_home(&self, pane: &str) -> String { self.mixed.real.get(pane).map_or_else(|| pane.to_owned(), |real| real.pane.clone()) }

    pub(super) fn is_shown_from_elsewhere(&self, pane: &str) -> bool { self.mixed.real.contains_key(pane) }

    /// The pane that showed a program goes. When the machine of its tab is away, a later look tidies it.
    pub(super) fn hide_view(&mut self, pane: &str) {
        if let Some(real) = self.mixed.real.get(pane).cloned() { self.hide_view_of(pane, real); }
    }

    /// Where a real pane is seen, if that is in another tab.
    pub(super) fn seen_at(&self, home: &str) -> Option<String> { self.mixed.real.iter().find(|(_, real)| real.pane == home).map(|(seen, _)| seen.clone()) }

    /// The programs that run in a space, by the layout of its machine: also those that are seen in other tabs.
    pub(super) fn programs_in(&self, space: &str) -> Vec<String> {
        let machine = on(space);
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return Vec::new() };
        let layout = slot.seen.as_ref().unwrap_or(slot.shared.layout());
        layout.panes().filter(|(at, ..)| at.id == local(space, machine)).filter_map(|(.., pane)| pane.terminal.as_deref()).map(|t| qualify(t, machine)).filter(|t| !crate::apc::of_apollo_tui(t, &self.live)).collect()
    }

    /// What is seen in a tab or space and runs on another machine than its layout: pane and program.
    pub(super) fn from_elsewhere_in(&self, tabs: &[model::Tab]) -> Vec<(String, String)> {
        tabs.iter().flat_map(|tab| tab.root.panes()).filter(|pane| self.mixed.real.contains_key(&pane.id)).filter_map(|pane| Some((pane.id.clone(), pane.terminal()?.to_owned()))).collect()
    }

    /// The panes of a tab that are seen in tabs of other machines.
    pub(super) fn unseen_in(&self, tab: &str) -> Vec<String> {
        let machine = on(tab);
        let Some(unseen) = self.mixed.elsewhere.get(machine.unwrap_or("")).map(|one| &one.unseen) else { return Vec::new() };
        let layout = self.documents[machine.unwrap_or("")].shared.layout();
        layout.panes().filter(|(_, at, id, pane)| at.id == local(tab, machine) && pane.terminal.is_some() && unseen.contains(*id)).map(|(_, _, id, _)| qualify(id, machine)).collect()
    }

    /// Closes one pane. A program of another machine ends there first. When that is away, it runs on and only its place here goes.
    /// `named`: what the question to the person said that ends, on all machines.
    pub(super) fn close_pane(&mut self, pane: &str, named: Option<&HashSet<String>>) {
        let Some(real) = self.mixed.real.get(pane).cloned() else { return self.share_close_of(pane, What::Pane, named) };
        if self.is_there(on(&real.pane)) { self.share_close_of(&real.pane, What::Pane, named); }
        self.hide_view_of(pane, real);
    }

    fn hide_view_of(&mut self, pane: &str, real: Real) {
        if self.is_there(on(pane)) { self.shared_too(on(pane).map(str::to_owned).as_deref(), Intent::Hide { view: real.view }); }
    }

    /// Closes a tab with all that a person sees in it, and nothing else: a program that has its real pane there and is seen in
    /// another tab runs on. `tab`: as it was before the window took it away.
    pub(super) fn close_tab(&mut self, tab: &model::Tab, named: Option<&HashSet<String>>) {
        let unseen = self.unseen_in(&tab.id);
        let alone: Vec<String> = tab.root.panes().iter().map(|pane| pane.id.clone()).filter(|pane| !unseen.is_empty() || self.is_shown_from_elsewhere(pane)).collect();
        for pane in alone { self.close_pane(&pane, named); }
        if unseen.is_empty() { self.share_close_of(&tab.id, What::Tab, named); }
    }

    /// Closes what runs in a part of a space, wherever it is seen. `all`: the parts that close, when that is all of it, and
    /// with it what its tabs show of other machines. Without it a tab that shows such a program stays, with that.
    pub(super) fn close_part(&mut self, part: &str, all: Option<&Vec<String>>, named: Option<&HashSet<String>>) {
        let machine = on(part).map(str::to_owned);
        let tabs = self.model.space(part).map(|space| space.tabs.clone()).unwrap_or_default();
        let others = self.from_elsewhere_in(&tabs);
        // What is in one of the parts ends with that: then all of it, or nothing when something else is there by now.
        if let Some(parts) = all { for (pane, _) in &others { if !self.is_home_in(pane, parts) { self.close_pane(pane, named); } } }
        let seen: Vec<String> = self.documents.get(machine.as_deref().unwrap_or("")).map(|slot| slot.shared.layout().panes().filter(|(space, ..)| space.id == local(part, machine.as_deref())).map(|(_, _, id, _)| qualify(id, machine.as_deref())).collect()).unwrap_or_default();
        // Once its real pane is gone, nothing here says any more where it was seen.
        let views: Vec<(String, Real)> = self.mixed.real.iter().filter(|(_, real)| seen.contains(&real.pane)).map(|(pane, real)| (pane.clone(), real.clone())).collect();
        if all.is_some() || others.is_empty() {
            self.share_close_of(part, What::Workspace, named);
        } else {
            for home in &seen { if self.terminal_at(home).is_some() { self.share_close_of(home, What::Pane, named); } }
        }
        for (pane, real) in views { self.hide_view_of(&pane, real); }
    }

    fn is_home_in(&self, pane: &str, spaces: &[String]) -> bool {
        let home = self.at_home(pane);
        let machine = on(&home);
        self.documents.get(machine.unwrap_or("")).is_some_and(|slot| slot.shared.layout().panes().any(|(space, _, id, _)| id == local(&home, machine) && spaces.contains(&qualify(&space.id, machine))))
    }

    /// Whether something of this space is only seen in a tab of another machine. It doesn't close with the last tab here.
    pub(super) fn is_seen_elsewhere(&self, space: &model::Space) -> bool {
        let seen: HashSet<_> = space.tabs.iter().flat_map(|tab| model::addresses(&tab.root)).collect();
        self.programs_in(&space.id).iter().any(|address| !seen.contains(address) && self.model.pane_of(address).is_some())
    }

    /// The folder of the space where a pane has its real place.
    pub(super) fn folder_at(&self, home: &str) -> Option<String> {
        let machine = on(home);
        self.documents.get(machine.unwrap_or(""))?.shared.layout().panes().find(|(_, _, id, _)| *id == local(home, machine)).map(|(space, ..)| space.cwd.clone())
    }

    fn terminal_at(&self, home: &str) -> Option<String> {
        let machine = on(home);
        let layout = self.documents.get(machine.unwrap_or(""))?.shared.layout();
        layout.panes().find(|(_, _, id, _)| *id == local(home, machine)).and_then(|(.., pane)| pane.terminal.as_deref().map(|t| qualify(t, machine)))
    }

    /// Why programs on these two machines can't be seen in one tab now, for a person.
    pub(super) fn why_not_together(&self, machines: [Option<&str>; 2]) -> Option<String> {
        if machines[0] == machines[1] { return None; }
        let machines = machines.into_iter().map(|machine| machine.unwrap_or(""));
        for machine in machines {
            if self.model.apart.contains(machine) { return Some(format!("{} is a device of your {} Network: its panes stay there.", machines::label(machine), crate::brand::NAME)); }
            if let Some(why) = self.is_away(on_machine(machine)) { return Some(why); }
        }
        None
    }

    fn is_away(&self, machine: Option<&str>) -> Option<String> {
        (!self.is_there(machine)).then(|| format!("{} is away: nothing can be moved there or from there now.", machine.map_or_else(|| "This computer".into(), machines::label)))
    }

    /// Why a pane can't go to the layout of this machine now, for a person.
    pub(super) fn why_not_move(&self, pane: &str, to: Option<&str>) -> Option<String> {
        let home = self.at_home(pane);
        let (here, runs) = (on(pane), on(&home));
        // Within one layout only that is written, wherever its program runs.
        if to == here { return self.is_away(here); }
        if self.terminal_at(&home).is_none() { return Some("A pane without a program stays on its machine.".into()); }
        self.why_not_together([runs, to]).or_else(|| self.why_not_together([runs, here]))
    }

    /// A pane goes to a place in the layout of `to`, and its program is seen there from then on.
    pub(super) fn show_pane(&mut self, pane: &str, to: Option<&str>, spot: Spot) -> Result<String, String> {
        let home = self.at_home(pane);
        let address = self.terminal_at(&home).ok_or("a pane without a program stays on its machine")?;
        if let Some(why) = self.why_not_together([on(&home), to]) { return Err(why); }
        if let Some(why) = self.why_not_together([on(&home), on(pane)]) { return Err(why); }
        let random = crate::shared::random();
        let writes = if on(&home) == to {
            // Back to the machine where it runs, to a place of its own there.
            let machine = to.map_or_else(String::new, str::to_owned);
            let real = self.mixed.real.get(pane).cloned().ok_or("it is there already")?;
            let id = local(&home, to).to_owned();
            // In another space it is seen at home again by that alone. The layout knows nothing of a view that it lost.
            self.share(to, Intent::MovePane { pane: id.clone(), to: spot })?;
            self.shared_too(to, Intent::SeenHome { pane: id, view: real.view.clone() });
            debug_assert!(machine.is_empty() || to.is_some());
            self.hide_view_of(pane, real);
            Vec::new()
        } else {
            self.with_sources(|names, from| {
                let at = |machine: Option<&str>| names.iter().position(|name| on_machine(name) == machine);
                let (runs, into) = at(on(&home)).zip(at(to)).ok_or("That machine is not in the list.")?;
                apollo_layout::show(from, (runs, local(&home, on(&home))), (into, spot), random).map(|writes| by_name(names, writes)).map_err(|e| e.to_string())
            })?
        };
        self.share_each(writes)?;
        self.model.pane_of(&address).ok_or_else(|| "its place is gone".into())
    }

    /// A pane that is seen in a tab of another machine is seen in its own place again, in a tab of its own.
    pub(super) fn bring_home(&mut self, pane: &str) -> Result<String, String> {
        let home = self.at_home(pane);
        let machine = on(&home).map(str::to_owned);
        if let Some(why) = self.why_not_together([machine.as_deref(), on(pane)]) { return Err(why); }
        let layout = self.documents[machine.as_deref().unwrap_or("")].shared.layout();
        let id = local(&home, machine.as_deref());
        let (space, tab) = layout.panes().find(|(_, _, one, _)| *one == id).map(|(space, tab, ..)| (space.id.clone(), tab.panes.len())).ok_or("its place is gone")?;
        // Beside others it would only go to them.
        if tab > 1 { return self.show_pane(pane, machine.as_deref(), Spot::NewTab { workspace: space, name: None, automatic: false, asked_for: None, at: None }); }
        let address = self.terminal_at(&home).ok_or("its program is gone")?;
        let writes = self.with_sources(|names, from| {
            let at = names.iter().position(|name| on_machine(name) == machine.as_deref()).ok_or("That machine is not in the list.")?;
            apollo_layout::unshow(from, (at, local(&home, machine.as_deref()))).map(|writes| by_name(names, writes)).map_err(|e| e.to_string())
        })?;
        self.share_each(writes)?;
        self.model.pane_of(&address).ok_or_else(|| "its place is gone".into())
    }

    /// What has its real pane in this tab and is seen elsewhere: its machine, program, and where.
    pub(super) fn seen_from(&self, tab: &str) -> Vec<(Option<String>, String, Shown)> {
        let machine = on(tab);
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return Vec::new() };
        slot.shared.layout().panes().filter(|(_, at, ..)| at.id == local(tab, machine)).filter_map(|(.., pane)| Some((machine.map(str::to_owned), pane.terminal.clone()?, pane.shown()?))).collect()
    }

    /// Their tab went to another space: that alone would bring them back out of the tabs where they are seen.
    pub(super) fn still_seen(&mut self, moved: Vec<(Option<String>, String, Shown)>) {
        for (machine, terminal, shown) in moved { self.shared_too(machine.as_deref(), Intent::SeenIn { terminal, shown }); }
    }

    /// A whole tab of one machine goes into a tab of another one. What only this window can show stays.
    pub(super) fn show_tab_in(&mut self, tab: &str, into: &str, what: What, (axis, before): (Axis, bool)) -> Result<(), String> {
        let random = crate::shared::random();
        let (from_machine, to_machine) = (on(tab).map(str::to_owned), on(into).map(str::to_owned));
        let all: Vec<_> = self.model.tab(tab).map(|tab| model::addresses(&tab.root)).unwrap_or_default();
        for machine in all.iter().map(|address| on(address)).chain([from_machine.as_deref()]) {
            if let Some(why) = self.why_not_together([machine, to_machine.as_deref()]) { return Err(why); }
        }
        let writes = self.with_sources(|names, from| {
            let at = |machine: Option<&str>| names.iter().position(|name| on_machine(name) == machine);
            let (here, there) = at(from_machine.as_deref()).zip(at(to_machine.as_deref())).ok_or("That machine is not in the list.")?;
            apollo_layout::show_tab(from, (here, local(tab, from_machine.as_deref())), (there, what), (crate::shared::split(axis), 0.5, before), random).map(|writes| by_name(names, writes)).map_err(|e| e.to_string())
        })?;
        self.share_each(writes)
    }

    /// The first one says whether it can be done. The others only tidy, and what stays undone a later look finds.
    fn share_each(&mut self, writes: Vec<(String, Intent)>) -> Result<(), String> {
        for (i, (machine, intent)) in writes.into_iter().enumerate() {
            if i == 0 { self.share(on_machine(&machine), intent)?; } else { self.shared_too(on_machine(&machine), intent); }
        }
        Ok(())
    }

    /// A program is about to start beside one that is seen in a tab of another machine: on that one's machine, and seen in this
    /// tab at once. The place here first, which nobody sees yet, and then its real one, which names it.
    pub(super) fn place_beside_shown(&mut self, target: &str, runs: Option<&str>, spot: Spot, content: &mut Pane) -> Result<Option<(String, Spot)>, String> {
        let Some(real) = self.mixed.real.get(target).cloned() else { return Ok(None) };
        let tab = on(target).map(str::to_owned);
        let view = apollo_layout::view_id(crate::shared::random());
        let core = |this: &Self, machine: Option<&str>| machine.map_or_else(|| crate::mirror_sync::computer(&this.core).to_owned(), |machine| this.sure(machine));
        let showing = Pane::showing(&core(self, runs), &view, self.time(tab.as_deref()));
        self.share(tab.as_deref(), Intent::Show { content: Box::new(showing), to: spot })?;
        content.extra.insert("shown".into(), json!(Shown::new(&core(self, tab.as_deref()), &view, self.time(runs))));
        let layout = self.documents[runs.unwrap_or("")].shared.layout();
        let workspace = layout.panes().find(|(_, _, id, _)| *id == local(&real.pane, runs)).map(|(space, ..)| space.id.clone()).ok_or("the pane that is split is gone")?;
        Ok(Some((view, Spot::NewTab { workspace, name: None, automatic: false, asked_for: None, at: None })))
    }

    pub(super) fn starts_seen_elsewhere(&mut self, op: &str, target: &str, view: String) {
        let machine = on(target).map_or_else(String::new, |machine| self.sure(machine));
        self.mixed.starts.insert(op.to_owned(), (machine, view));
    }

    pub(super) fn start_is_over(&mut self, op: &str) { self.mixed.starts.remove(op); }

    /// A start came to nothing: the place that waited for it goes.
    pub(super) fn start_failed(&mut self, op: &str) {
        let Some((sure, view)) = self.mixed.starts.remove(op) else { return };
        let Some(machine) = (if sure.is_empty() { Some(sure) } else { self.named(&sure) }) else { return };
        self.shared_too(on_machine(&machine), Intent::Hide { view });
    }

    /// Where a new program is seen: in the place that was made for it, or in a tab of another machine.
    pub(super) fn go_to_start(&mut self, made: &apollo_layout::Made, machine: Option<&str>, address: &str, focus: bool) -> (String, String, String) {
        let seen = self.model.pane_of(address).filter(|pane| self.is_shown_from_elsewhere(pane));
        let Some(pane) = seen else { return self.go_to_made(made, machine, focus) };
        let (space, tab) = (self.model.space_of(&pane).map(|space| space.id.clone()).unwrap_or_default(), self.model.tab_of(&pane).map(|tab| tab.id.clone()).unwrap_or_default());
        if focus { self.show_pane_in_front(&pane); }
        (space, tab, pane)
    }

    pub(super) fn show_pane_in_front(&mut self, pane: &str) {
        let Some(tab) = self.model.tab_of(pane).map(|tab| tab.id.clone()) else { return };
        self.model.select_tab(&tab);
        if let Some(tab) = self.model.tab_mut(&tab) { tab.zoomed = None; tab.focus(pane); }
    }

    /// A space whose programs are all seen in tabs of other machines: one of those comes to the front.
    pub(super) fn show_elsewhere(&mut self, space: &str) -> bool {
        let Some(pane) = self.programs_in(space).iter().find_map(|address| self.model.pane_of(address)) else { return false };
        self.show_pane_in_front(&pane);
        true
    }

    /// A close that could not reach these took only their place away.
    pub(super) fn tell_runs_on(&mut self, addresses: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let Some(first) = addresses.first() else { return };
        let name = self.model.names.get(first).map(|names| names.short.clone()).filter(|name| !name.is_empty()).unwrap_or_else(|| first.clone());
        let what = match addresses.len() { 1 => format!("{name} runs on"), n => format!("{name} and {} more run on", n - 1) };
        let machine = on(first).map_or_else(|| "This computer".to_owned(), machines::label);
        self.layout_notice(&what, &format!("{machine} is away, so nothing could be ended there. It has a tab of its own there when {machine} is back."), window, cx);
    }

    /// A layout was read. Once all were, after all of the last time, what both looks found goes.
    pub(super) fn look_to_tidy(&mut self, machine: &str) {
        let Some(slot) = self.documents.get(machine) else { return };
        let core = if machine.is_empty() { crate::mirror_sync::computer(&self.core).to_owned() } else { self.sure(machine) };
        let look = Look { machine: machine.to_owned(), core, layout: slot.shared.layout().clone(), now_ms: slot.clock.now_ms() };
        let Some(waits) = self.mixed.tidy.now.get_mut(machine) else { return };
        *waits = Some(look);
        if self.mixed.tidy.now.values().any(Option::is_none) { return; }
        let now: Vec<Look> = std::mem::take(&mut self.mixed.tidy.now).into_values().flatten().collect();
        let first = std::mem::replace(&mut self.mixed.tidy.first, now.clone());
        fn sources(looks: &[Look]) -> Vec<apollo_layout::Source<'_>> { looks.iter().map(|look| apollo_layout::Source { core: &look.core, layout: &look.layout, fresh: true, now_ms: look.now_ms }).collect() }
        let writes: Vec<_> = apollo_layout::tidy(&sources(&first), &sources(&now)).into_iter().map(|(at, intent)| (now[at].machine.clone(), intent)).collect();
        for (machine, intent) in writes { self.shared_too(on_machine(&machine), intent); }
    }

    /// While some tab shows a program of another machine, all layouts are looked at once a minute.
    pub(super) fn tend_mixed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let any = |layout: &apollo_layout::Layout| layout.panes().any(|(.., pane)| pane.shows().is_some() || pane.shown().is_some());
        if self.mixed.tidy.runs || !self.documents.values().any(|slot| slot.available && any(slot.shared.layout())) { return; }
        self.mixed.tidy.runs = true;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(TIDY).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.mixed.tidy.runs = false;
                this.mixed.tidy.now = this.documents.iter().filter(|(name, slot)| slot.available && !this.model.apart.contains(*name)).map(|(name, _)| (name.clone(), None)).collect();
                this.flush_documents(true, window, cx);
                this.tend_mixed(window, cx);
            });
        }).detach();
    }
}

fn by_name(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> { writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect() }
