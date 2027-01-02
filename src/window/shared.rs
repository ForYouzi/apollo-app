//! What a person does to spaces, tabs and panes goes into the layout that every window and Apollo
//! TUI share. The window does it in its own model first, which knows what is in front afterwards,
//! then here, and shows what the layout has then.
use super::*;
use crate::{mirror::{local, qualify}, mirror_sync, shared::mod_pane};
use apollo_layout::{Intent, Made, Pane, Spot, What};

/// While a border is dragged, others see it this often.
const DRAG_WRITES: Duration = Duration::from_millis(100);
/// How long after a repair the next one may come.
const REPAIR_PAUSE: Duration = Duration::from_secs(5);

/// The machine of an id or address; None: this one.
pub(super) fn on(id: &str) -> Option<&str> { id.split_once('/').map(|(machine, _)| machine) }

impl AppWindow {
    /// A test put spaces into the model by hand: the layouts of their machines have them too.
    #[cfg(test)]
    pub(super) fn seed_layouts(&mut self) {
        for (machine, slot) in &mut self.documents {
            let machine = (!machine.is_empty()).then_some(machine.as_str());
            if slot.known && !slot.seeded && !slot.shared.layout().workspaces.is_empty() { continue; }
            if !slot.shared.shows(&self.model, machine) {
                slot.shared = crate::shared::Shared::of(&self.model, machine, slot.shared.version);
                let document = (machine.unwrap_or_default().to_owned(), apollo_layout::DOCUMENT.to_owned());
                crate::apc::TEST_DOCUMENTS.lock().unwrap().insert(document, (slot.shared.version, json!(slot.shared.layout())));
                (slot.known, slot.seeded) = (true, true);
            }
            if slot.available && !slot.connected { (slot.connected, slot.dirty) = (true, false); }
        }
    }

    /// A machine in calls that wait: its id, which core takes for its name. Another one can get the name
    /// meanwhile.
    pub(super) fn sure(&self, machine: &str) -> String {
        self.machine_names.iter().find(|(_, name)| *name == machine).map_or(machine, |(id, _)| id).to_owned()
    }

    /// The name that a machine has now. None: it is gone.
    pub(super) fn named(&self, sure: &str) -> Option<String> {
        self.machine_names.get(sure).cloned().or_else(|| self.documents.contains_key(sure).then(|| sure.to_owned()))
    }

    /// An address in calls that wait: with the id of its machine.
    pub(super) fn sure_address(&self, address: &str) -> String {
        on(address).map_or_else(|| address.to_owned(), |machine| qualify(local(address, Some(machine)), Some(&self.sure(machine))))
    }

    /// What such an address is called now. None: its machine is gone.
    pub(super) fn named_address(&self, sure: &str) -> Option<String> {
        let Some(machine) = on(sure) else { return Some(sure.to_owned()) };
        Some(qualify(local(sure, Some(machine)), Some(&self.named(machine)?)))
    }

    pub(super) fn share(&mut self, machine: Option<&str>, intent: Intent) -> Result<Made, String> {
        self.share_and_tell(machine, intent, None)
    }

    /// `told` hears when it is written. The ids are those of the layout, without the machine.
    pub(super) fn share_and_tell(&mut self, machine: Option<&str>, intent: Intent, told: Option<crate::shared::Tell>) -> Result<Made, String> {
        self.require_document(machine)?;
        let Some(slot) = self.documents.get_mut(machine.unwrap_or("")) else { return Err("This machine has no layout.".into()) };
        let made = slot.shared.act_and_tell(intent, told);
        // Also when it was refused: the window showed it done already.
        self.show_layouts(machine);
        made.map_err(|e| e.to_string())
    }

    /// For what can only fail when its place is gone, which the window shows then.
    pub(super) fn shared_too(&mut self, machine: Option<&str>, intent: Intent) {
        if let Err(e) = self.share(machine, intent) { logs::debug!("a change of the layout did not count: {}", logs::why(&std::io::Error::other(e))); }
    }

    /// The time for the layout of a machine: by the clock of its core.
    pub(super) fn time(&self, machine: Option<&str>) -> u64 {
        self.documents.get(machine.unwrap_or("")).map_or_else(model::now_ms, |slot| slot.clock.now_ms())
    }

    pub(super) fn writer(&self) -> apollo_layout::Writer { mirror_sync::writer(&self.core) }

    /// The tree of a tab was changed here.
    pub(super) fn share_tab(&mut self, tab: &str) {
        let machine = on(tab).map(str::to_owned);
        let Some(root) = self.model.tab(tab).map(|t| t.root.clone()) else { return };
        let Some(slot) = self.documents.get(machine.as_deref().unwrap_or("")) else { return };
        if let Some(intent) = slot.shared.arranged(tab, &root, machine.as_deref()) { self.shared_too(machine.as_deref(), intent); }
    }

    /// A pane went beside another one of its tab, as it did in the window.
    pub(super) fn share_move(&mut self, pane: &str, target: &str, edge: crate::layout::Edge) {
        let machine = on(pane).map(str::to_owned);
        let (Some(tab), Some(slot)) = (self.model.tab_of(pane), self.documents.get(machine.as_deref().unwrap_or(""))) else { return };
        for intent in slot.shared.moved(&tab.id, &tab.root, pane, target, edge, machine.as_deref()) { self.shared_too(machine.as_deref(), intent); }
    }

    /// Two panes of a tab trade places, as they did in the window.
    pub(super) fn share_swap(&mut self, one: &str, other: &str) {
        let machine = on(one).map(str::to_owned);
        let id = |id: &str| local(id, machine.as_deref()).to_owned();
        let tab = self.model.tab_of(one).map(|tab| (tab.id.clone(), tab.root.clone()));
        self.shared_too(machine.as_deref(), Intent::Swap { one: id(one), other: id(other) });
        // What the app knows of a pane goes with it, and a size stays with its place.
        let slot = self.documents.get(machine.as_deref().unwrap_or(""));
        let rest = slot.zip(tab).and_then(|(slot, (tab, root))| slot.shared.arranged(&tab, &root, machine.as_deref()));
        if let Some(rest) = rest { self.shared_too(machine.as_deref(), rest); }
    }

    pub(super) fn share_name(&mut self, id: &str, what: fn(String) -> What, name: &str) {
        let machine = on(id).map(str::to_owned);
        let what = what(local(id, machine.as_deref()).to_owned());
        self.shared_too(machine.as_deref(), Intent::Rename { what, name: (!name.is_empty()).then(|| name.to_owned()) });
    }

    /// What ends with these. The layout says what doesn't: its labels may still be on their way.
    pub(super) fn kill_targets(&self, doomed: Vec<String>) -> Vec<String> {
        kill_targets(doomed, &self.live, |address| {
            let machine = on(address);
            let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return self.model.pane_of(address).is_some() };
            let (layout, op) = (slot.shared.layout(), self.live[address]["labels"][apollo_layout::OP_LABEL].as_str());
            self.model.pane_of(address).is_some() || layout.terminals().contains(local(address, machine)) || op.is_some_and(|op| layout.pending.contains_key(op))
        })
    }

    /// Its programs end when that is written.
    pub(super) fn share_close(&mut self, id: &str, what: fn(String) -> What) { self.share_close_of(id, what, None, None); }

    /// `limit`: what may end, by the ids of the machines. With anything else there, nothing does.
    /// `plan`: that one hears what becomes of it.
    pub(super) fn share_close_of(&mut self, id: &str, what: fn(String) -> What, limit: Option<&HashSet<String>>, plan: Option<u64>) {
        let machine = on(id).map(str::to_owned);
        let what = what(local(id, machine.as_deref()).to_owned());
        // A popup or helper of one window of Apollo TUI only loses its pane.
        let private = self.private_panes(machine.as_deref(), &what);
        let alone = !private.is_empty();
        for pane in private { self.shared_too(machine.as_deref(), Intent::Release { pane }); }
        // That was all of it.
        if alone && self.documents.get(machine.as_deref().unwrap_or("")).is_some_and(|slot| !slot.shared.is_in_it(&what)) { return; }
        let close = self.close_intent(machine.as_deref(), what, limit);
        let close = self.require_document(machine.as_deref()).and_then(|()| {
            let slot = self.documents.get_mut(machine.as_deref().unwrap_or("")).ok_or("its machine is gone")?;
            slot.shared.close(close, plan).map_err(|why| why.to_string())
        });
        self.show_layouts(machine.as_deref());
        if close == Ok(true) && let Some(plan) = plan { self.plan_goes(plan); }
        if let Err(why) = close {
            self.still_open(machine.as_deref());
            self.close_refused.get_or_insert(format!("it did not close: {why}"));
        }
    }

    fn private_panes(&self, machine: Option<&str>, what: &What) -> Vec<String> {
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return Vec::new() };
        let inside = |space: &str, tab: &str, pane: &str| match what { What::Workspace(id) => id == space, What::Tab(id) => id == tab, What::Pane(id) => id == pane, What::Detached(_) => false };
        let private = |pane: &Pane| pane.terminal.as_ref().is_some_and(|t| crate::apc::of_apollo_tui(&qualify(t, machine), &self.live));
        slot.shared.layout().panes().filter(|(space, tab, id, pane)| inside(&space.id, &tab.id, id) && private(pane)).map(|(_, _, id, _)| id.to_owned()).collect()
    }

    /// Where a new tab goes: after the one that is shown, or at the end.
    pub(super) fn new_tab_spot(&self, space: &str, name: &str, automatic: bool, focus: bool) -> Spot {
        let at = self.model.space(space).filter(|_| focus).and_then(|s| s.tabs.iter().position(|t| Some(&t.id) == s.active.as_ref())).map(|at| at + 1);
        Spot::NewTab { workspace: local(space, on(space)).to_owned(), name: (!name.is_empty()).then(|| name.to_owned()), automatic, asked_for: None, at }
    }

    pub(super) fn beside(target: &str, axis: Axis, ratio: f32) -> Spot {
        Spot::Beside { pane: local(target, on(target)).to_owned(), split: crate::shared::split(axis), ratio, before: false }
    }

    /// Shows what was just made, or leaves what is in front.
    pub(super) fn go_to_made(&mut self, made: &Made, machine: Option<&str>, focus: bool) -> (String, String, String) {
        let id = |id: &Option<String>| id.as_deref().map(|id| qualify(id, machine)).unwrap_or_default();
        let (space, tab, pane) = (id(&made.workspace), id(&made.tab), id(&made.pane));
        if focus {
            self.model.select_tab(&tab);
            if let Some(tab) = self.model.tab_mut(&tab) {
                tab.zoomed = None;
                tab.focus(&pane);
            }
        }
        (space, tab, pane)
    }

    /// A pane for a mod.
    pub(super) fn share_mod(&mut self, machine: Option<&str>, name: &str, props: Value, to: Spot) -> Result<Made, String> {
        self.share(machine, Intent::Show { content: Box::new(mod_pane(name, props)), to })
    }

    /// A program that runs already gets a pane. `told` hears when that is written.
    pub(super) fn share_adopted(&mut self, address: &str, cwd: Option<String>, to: Spot, told: Option<crate::shared::Tell>) -> Result<Made, String> {
        let machine = on(address).map(str::to_owned);
        let terminal = local(address, machine.as_deref()).to_owned();
        let mut content = Pane::new(terminal.clone());
        content.cwd = cwd.filter(|cwd| !cwd.is_empty());
        self.share_and_tell(machine.as_deref(), Intent::Adopt { terminal, content: Box::new(content), to }, told)
    }

    /// Whether the last change of this machine may be written now. A border that is dragged waits a little.
    pub(super) fn may_write(&mut self, machine: &str, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.drag.is_none() { return true; }
        let Some(slot) = self.documents.get_mut(machine) else { return false };
        if slot.wrote.is_none_or(|at| at.elapsed() >= DRAG_WRITES) { return true; }
        if !std::mem::replace(&mut slot.waits, true) {
            let machine = machine.to_owned();
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(DRAG_WRITES).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    if let Some(slot) = this.documents.get_mut(&machine) { slot.waits = false; }
                    this.flush_documents(false, window, cx);
                });
            }).detach();
        }
        false
    }

    /// What was closed here can be there all the same: it was taken back, or somebody else has something
    /// in it, too.
    pub(super) fn still_open(&mut self, machine: Option<&str>) {
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return };
        let there = slot.shared.layout().terminals();
        self.closing_terminals.retain(|address, _| on(address) != machine || !there.contains(local(address, machine)));
    }

    /// The layout is written: its terminals get their labels, and those that were closed end.
    pub(super) fn follow_write(&mut self, machine: &str, follows: crate::shared::Follows, cx: &mut Context<Self>) {
        if follows == Default::default() { return; }
        let on = (!machine.is_empty()).then_some(machine);
        self.closing_terminals.extend(follows.ends.iter().map(|t| (qualify(t, on), false)));
        let (there, machine, sure) = (self.core.clone(), machine.to_owned(), self.sure(machine));
        cx.spawn(async move |this, cx| {
            let (named, ends, at) = (follows.ends.clone(), follows.ends, sure.clone());
            // Off the UI thread: a kill waits for the program to go, and for slow machines.
            let gone = cx.background_executor().spawn(async move {
                let _ = mirror_sync::label(&there, &at, follows.labels);
                mirror_sync::end(&there, &at, ends)
            }).await;
            let _ = this.update(cx, |this, _| {
                let was = (!machine.is_empty()).then_some(machine.as_str());
                for terminal in &named { this.closing_terminals.remove(&qualify(terminal, was)); }
                let Some(machine) = this.named(&sure) else { return };
                let on = (!machine.is_empty()).then_some(machine.as_str());
                for terminal in named {
                    let address = qualify(&terminal, on);
                    // The live snapshot may still predate the kill's reply.
                    if gone.contains(&terminal) && this.live.contains_key(&address) { this.closing_terminals.insert(address, true); }
                }
                if !gone.is_empty() { this.shared_too(on, Intent::Gone { terminals: gone }); }
            });
        }).detach();
    }

    /// When a core came back, or something was left half done, the layout and its terminals are
    /// brought together again.
    pub(super) fn mend(&mut self, cx: &mut Context<Self>) {
        if self.draining || !self.listed_once { return; }
        let (core, agents) = (self.core.clone(), settings::get().restore_agents);
        for (machine, slot) in &mut self.documents {
            if !slot.available || slot.mending || slot.mended.is_some_and(|at| at.elapsed() < REPAIR_PAUSE) || !slot.shared.is_saved() { continue; }
            // What this window itself is about to say of its programs is not missing yet.
            let soon = slot.wrote.is_some_and(|at| at.elapsed() < REPAIR_PAUSE) || self.changing_terminals.iter().any(|address| on(address).unwrap_or("") == machine);
            let on = (!machine.is_empty()).then_some(machine.as_str());
            let resting = slot.resting(|terminal| self.live.get(&qualify(terminal, on)).is_some_and(|record| record["pid"].is_u64()));
            let layout = slot.shared.layout();
            if mirror_sync::fits(layout, &core, machine, &slot.clock, &self.live, &resting) && (soon || mirror_sync::kept(layout, machine, &slot.clock, &self.live)) { continue; }
            slot.mending = true;
            // As `sure`, which can't be asked here.
            let machine = self.machine_names.iter().find(|(_, name)| *name == machine).map_or(machine, |(id, _)| id).clone();
            let (core, clock) = (core.clone(), slot.clock.clone());
            cx.spawn(async move |this, cx| {
                let (at, rests) = (machine.clone(), resting.clone());
                let done = cx.background_executor().spawn(async move { mirror_sync::repair(&core, &at, &clock, &rests, agents) }).await;
                if let Err(e) = &done { logs::error!("cannot bring the layout of {} and its terminals together: {}", logs::machine(&machine), logs::why(e.as_ref())); }
                let _ = this.update(cx, |this, _| {
                    let Some(slot) = this.named(&machine).and_then(|name| this.documents.get_mut(&name)) else { return };
                    (slot.mending, slot.mended, slot.dirty) = (false, Some(Instant::now()), true);
                    if let Ok(failed) = done { slot.failed(&resting, failed); }
                });
            }).detach();
        }
    }
}
