//! Helpers on another machine than the agent that started them. They have no pane, so no layout knows which space they
//! belong to: that is the one of their starter, and a label keeps it for when the starter is gone.
use super::{shared::on, *};
use apollo_layout::{Group, Spot};

/// The mark of the space that a program belongs to.
const GROUP: &str = "apollo.group";
/// Core ends a helper with its starter, also when its machine was away meanwhile. One that still runs this long after
/// that runs on: core here forgot about it in a restart.
const ENDS: Duration = Duration::from_secs(10);

const AGAIN: Duration = Duration::from_secs(60);

impl AppWindow {
    /// The space of the agent that started this one, or that one's starter. Else the one that its label says.
    fn home_of(&self, address: &str) -> Option<&model::Space> {
        let (mut at, mut seen) = (address, HashSet::new());
        while let Some(up) = self.live.get(at).and_then(|record| record["parent"].as_str()).filter(|up| seen.insert(*up)) {
            if let Some(space) = self.model.pane_of(up).and_then(|pane| self.model.space_of(&pane)) { return Some(space); }
            at = up;
        }
        let mark = self.live.get(address)?["labels"][GROUP].as_str()?;
        let mut parts = self.model.spaces.iter().filter(|space| space.group.as_deref() == Some(mark)).peekable();
        let first = parts.peek().copied();
        parts.find(|space| space.machine.as_deref() == on(address)).or(first)
    }

    /// The same as `home_of`, for the lists.
    pub(super) fn home_of_orphan(&self, address: &str) -> Option<&model::Space> { self.home_of(address).filter(|_| self.starter_is_gone(address)) }

    /// Its starter closed while one of the two machines was away, and nobody ends it any more: a person decides.
    pub(super) fn starter_is_gone(&self, address: &str) -> bool { self.orphans.get(address) == Some(&true) }

    /// Whether nothing that core knows says that its starter still is there. Of a machine that is away nobody can say that.
    fn lost_its_starter(&self, address: &str, record: &Value) -> bool {
        let Some(starter) = record["parent"].as_str().filter(|_| record["state"] == "live" && record["die_with_parent"] == true) else { return false };
        let connected = |machine: Option<&str>| self.documents.get(machine.unwrap_or("")).is_some_and(|slot| machine.is_none() || slot.connected);
        on(starter) != on(address) && connected(on(starter)) && connected(on(address)) && self.live.get(starter).is_none_or(|starter| starter["state"] != "live")
    }

    /// After each listing: helpers on other machines are told their space, and those without a starter are noticed.
    pub(super) fn tend_helpers(&mut self, cx: &mut Context<Self>) {
        let lost: HashSet<String> = self.live.iter().filter(|(address, record)| self.lost_its_starter(address, record)).map(|(address, _)| address.clone()).collect();
        self.orphans.retain(|address, _| lost.contains(address));
        for address in lost {
            if self.orphans.contains_key(&address) { continue; }
            self.orphans.insert(address.clone(), false);
            cx.spawn(async move |this, cx| {
                cx.background_executor().timer(ENDS).await;
                let _ = this.update(cx, |this, cx| {
                    let Some(gone) = this.orphans.get_mut(&address) else { return };
                    *gone = true;
                    this.publish(cx);
                    cx.notify();
                });
            }).detach();
        }
        let far: Vec<_> = self.live.iter().filter(|(address, record)| record["state"] == "live" && record["parent"].as_str().is_some_and(|starter| on(starter) != on(address) && self.live.contains_key(starter)))
            .filter(|(address, _)| self.model.pane_of(address).is_none() && on(address).is_none_or(|machine| !self.model.apart.contains(machine)))
            .filter_map(|(address, record)| Some((address.clone(), record["labels"][GROUP].as_str().map(str::to_owned), self.home_of(address)?.id.clone()))).collect();
        for (address, has, space) in far {
            let Ok(mark) = self.mark(&space, false) else { continue };
            if has.as_deref() == Some(&mark.id) || self.marked.get(&address) == Some(&mark.id) { continue; }
            self.marked.insert(address.clone(), mark.id.clone());
            let (core, sure) = (self.core.clone(), self.sure_address(&address));
            cx.spawn(async move |this, cx| {
                let told = cx.background_executor().spawn(async move { core.call("terminal.label", json!({ "terminal": sure, "labels": { GROUP: mark.id } })) }).await;
                let Err(e) = told else { return };
                logs::error!("cannot note the space of {}: {}", logs::terminal(&address), logs::why(e.as_ref()));
                // Once more with a later listing.
                cx.background_executor().timer(AGAIN).await;
                let _ = this.update(cx, |this, _| this.marked.remove(&address));
            }).detach();
        }
        self.marked.retain(|address, _| self.live.contains_key(address));
    }

    /// Where a helper gets a tab of its own: in the part that the space of its starter has on its machine, or in a new one.
    /// None: nobody knows a space of it, or it is one for which the nearest starter on its own machine says more.
    pub(super) fn home_spot(&mut self, address: &str, name: &str) -> Option<Spot> {
        let machine = on(address).unwrap_or_default().to_owned();
        let mark = match self.home_of(address).map(|space| space.id.clone()) {
            Some(space) => match self.part_on(&space, &machine) {
                Some(part) => return Some(self.new_tab_spot(&part, name, true, true)),
                None => self.mark(&space, true).ok()?,
            },
            // Its space closed everywhere. That name is gone, the mark is not.
            None => {
                let id = self.live.get(address).filter(|_| self.starter_is_gone(address))?["labels"][GROUP].as_str()?.to_owned();
                Group { id, name: None, named_ms: 0, extra: Default::default() }
            }
        };
        if self.model.apart.contains(&machine) { return None; }
        let cwd = self.cwds.get(address).cloned().or_else(|| self.live.get(address)?["cwd"].as_str().map(str::to_owned)).unwrap_or_default();
        Some(Spot::NewWorkspace { cwd, name: mark.name.clone(), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: Some(Box::new(mark)), at: None })
    }
}
