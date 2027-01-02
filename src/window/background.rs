//! Agents in the background: they run without a pane, and no agent here has them as its child. The
//! layout keeps those whose pane somebody took away (`detached`), here or in Apollo TUI. An agent that
//! a script started belongs to them, too.
use super::{agent_names::Child, shared::on, *};
use crate::mirror::{local, qualify};
use apollo_layout::{Detached, Intent, Spot, What};

impl AppWindow {
    /// What the layout keeps of a program that lost its pane and runs on.
    pub(super) fn detached(&self, address: &str) -> Option<&Detached> {
        let machine = on(address);
        self.documents.get(machine.unwrap_or(""))?.shared.layout().detached.iter().find(|d| d.terminal == local(address, machine))
    }

    /// Whether it is in the background, or would be if an agent that is listed hadn't started it.
    pub(super) fn is_unplaced(&self, address: &str) -> bool {
        let Some(record) = self.live.get(address).filter(|r| r["state"] != "finished") else { return false };
        if self.model.pane_of(address).is_some() || self.closing_terminals.contains_key(address) { return false; }
        // Its agent may have ended, and left a shell: a person has to find that, too.
        if self.detached(address).is_some() { return true; }
        // A command of the person's own over the tab ends with that view. A block of the layout around
        // the tabs shows it.
        if matches!(&self.popup, shell_run::Popup::Shows(shown) if self.named_address(shown).as_deref() == Some(address)) || record["labels"][crate::mirror_sync::POPUP].is_string() { return false; }
        if self.chrome.terminals().iter().any(|n| n.terminal() == Some(address)) { return false; }
        // One that is about to get a pane has a label that says so.
        let coming = ["apollo.pane", "apollo.space"].iter().any(|name| record["labels"][name].as_str().is_some_and(|v| !v.is_empty()));
        // One whose starter just ended may be about to end with it.
        let ending = record["parent"].is_string() && record["die_with_parent"] == true && !self.starter_is_gone(address);
        self.model.status(address).is_some() && !self.has_starter(address) && !ending && !coming && !crate::apc::of_apollo_tui(address, &self.live)
    }

    /// Who started it runs here: that one hears how it is going.
    pub(super) fn has_starter(&self, address: &str) -> bool {
        self.live.get(address).and_then(|r| r["parent"].as_str()).is_some_and(|parent| self.live.contains_key(parent))
    }

    /// The agents in the background, each with those it started that have no pane.
    pub(super) fn background_agents(&self) -> Vec<(String, Vec<Child>)> {
        let mut all: Vec<_> = self.live.keys().filter(|a| self.is_unplaced(a)).map(|a| (self.has_starter(a), self.live[a]["created_ms"].as_u64(), a.clone())).collect();
        all.sort();
        let mut listed: HashSet<String> = HashSet::new();
        if all.iter().any(|(started, ..)| *started) {
            for agent in self.model.all_addresses().iter().filter(|a| self.model.status(a).is_some()) { listed.extend(self.child_agents(agent).into_iter().map(|c| c.address)); }
        }
        let mut found = Vec::new();
        for (_, _, address) in all {
            if listed.contains(&address) { continue; }
            let children = self.child_agents(&address);
            listed.extend(children.iter().map(|c| c.address.clone()));
            found.push((address, children));
        }
        found
    }

    /// The space that one in the background came from, while it is there. Else one without an id,
    /// called after the folder of the agent.
    fn came_from(&self, address: &str) -> model::Space {
        let was = self.detached(address);
        let id = was.and_then(|d| d.workspace.as_deref()).map(|id| qualify(id, on(address)));
        if let Some(space) = id.and_then(|id| self.model.space(&id)) { return space.clone(); }
        let folder = was.and_then(|d| d.cwd.clone()).or_else(|| self.cwds.get(address).cloned())
            .or_else(|| self.live.get(address)?["cwd"].as_str().map(str::to_owned));
        let name = self.model.names.get(address).map(|names| names.folder.clone()).unwrap_or_default();
        model::Space { id: String::new(), name, folder: folder.unwrap_or_default(), machine: on(address).map(str::to_owned), group: None, elsewhere: false, tabs: vec![], active: None }
    }

    pub(super) fn came_from_name(&self, address: &str) -> String { self.model.space_name(&self.came_from(address), &home()) }

    /// As `agents()` lists them, at its end.
    pub(super) fn background_json(&self, home: &str, shown: Option<&str>) -> Vec<Value> {
        self.background_agents().into_iter().flat_map(|(address, children)| {
            let (orphan, was) = (self.starter_is_gone(&address), self.detached(&address));
            // It stays with the space that it worked for.
            let home_space = self.home_of_orphan(&address).cloned();
            let (stays, space) = (home_space.is_some(), home_space.unwrap_or_else(|| self.came_from(&address)));
            let mut first = self.agent_json(&address, &space, home);
            if orphan { first["starter_closed"] = true.into(); }
            // Nobody else hears that it is done.
            if !self.has_starter(&address) { first["status"] = self.model.status(&address).into(); }
            if first["status"].is_null() { first["status"] = "idle".into(); }
            first["pane_name"] = was.and_then(|d| d.label.as_deref()).filter(|name| !name.is_empty()).into();
            first["tab_name"] = was.and_then(|d| d.tab_name.as_deref()).unwrap_or_default().into();
            let children: Vec<_> = children.iter().map(|Child { address, starter, depth }| {
                let mut child = self.agent_json(address, &space, home);
                (child["starter"], child["depth"]) = (json!(starter), json!(depth));
                child
            }).collect();
            std::iter::once(first).chain(children).map(move |mut agent| { agent["background"] = (!stays).into(); agent })
        }).map(|mut agent| {
            agent["focused"] = (agent["address"].as_str() == shown).into();
            agent
        }).collect()
    }

    /// Takes the pane of an agent away. It runs on.
    pub(super) fn send_to_background(&mut self, terminal: &str) -> Result<(), String> {
        if self.is_unplaced(terminal) { return Ok(()); }
        if self.model.status(terminal).is_none() { return Err(format!("no agent runs in {terminal} now")); }
        let Some(pane) = self.model.pane_of(terminal) else { return Err(format!("{terminal} has no pane: it is with the agent that started it")) };
        if crate::apc::of_apollo_tui(terminal, &self.live) { return Err(OF_APOLLO_TUI.into()); }
        let machine = on(&pane).map(str::to_owned);
        self.require_document(machine.as_deref())?;
        if self.is_shown_from_elsewhere(&pane) {
            self.require_document(on(terminal))?;
            self.model.remove_pane(&pane);
            self.detach(&pane);
            return Ok(());
        }
        let tab = self.model.tab_of(&pane).map(|t| local(&t.id, machine.as_deref()).to_owned()).unwrap_or_default();
        let layout = self.documents.get(machine.as_deref().unwrap_or("")).and_then(|slot| slot.shared.without(local(&pane, machine.as_deref())));
        self.model.remove_pane(&pane);
        self.detach(&pane);
        if let Some(layout) = layout { self.shared_too(machine.as_deref(), Intent::Arrange { tab, layout }); }
        Ok(())
    }

    fn detach(&mut self, pane: &str) {
        let home = self.at_home(pane);
        self.hide_view(pane);
        let machine = on(&home).map(str::to_owned);
        let now_ms = self.time(machine.as_deref());
        self.shared_too(machine.as_deref(), Intent::Detach { pane: local(&home, machine.as_deref()).to_owned(), now_ms });
    }

    /// The panes of a tab whose agents a person keeps, also one that is stopped behind its shell. One
    /// that isn't known yet can be an agent. And a shell with an agent that it started, which would end with it.
    pub(super) fn agent_panes(&self, tab: &str) -> Vec<String> {
        let panes = self.model.tab(tab).map(|t| t.root.terminals()).unwrap_or_default();
        let is_agent = |t: &str| self.live.get(t).is_none_or(|r| r["suspended"] == true) || self.model.status(t).is_some();
        let starts_one = |t: &str| self.kill_targets(vec![t.to_owned()]).iter().skip(1).any(|t| self.model.status(t).is_some());
        panes.into_iter().filter(|p| p.terminal().is_some_and(|t| is_agent(t) || starts_one(t)) && !p.terminal().is_some_and(|t| crate::apc::of_apollo_tui(t, &self.live)))
            .map(|p| p.id.clone()).collect()
    }

    /// The tab goes, and what runs in it ends, but for the agents. That is one write: nothing in
    /// between can end one of them.
    pub(super) fn close_tab_and_keep_agents(&mut self, tab: &str, limit: Option<&HashSet<String>>, person: bool) {
        let (kept, unseen) = (self.agent_panes(tab), self.unseen_in(tab));
        let agents: Vec<_> = kept.iter().filter_map(|p| self.model.address_of(p)).collect();
        // By itself closes what a layout of another machine has, and all of them when something else has its place in this tab.
        let alone: Vec<_> = self.model.tab(tab).into_iter().flat_map(|tab| tab.root.panes()).map(|pane| pane.id.clone())
            .filter(|pane| !kept.contains(pane) && (!unseen.is_empty() || self.is_shown_from_elsewhere(pane))).collect();
        let (mut ends, _) = self.model.remove_tab(tab);
        ends.retain(|t| !agents.contains(t) && self.is_there(on(t)));
        self.end_when_written(ends, person);
        for pane in &kept { self.detach(pane); }
        for pane in &alone { self.close_pane(pane, limit); }
        if !unseen.is_empty() { return; }
        // The last pane that went took it along, unless something else is in it.
        let machine = on(tab);
        let left = self.documents.get(machine.unwrap_or("")).is_some_and(|slot| slot.shared.layout().workspaces.iter().flat_map(|s| &s.tabs).any(|t| t.id == local(tab, machine)));
        if left { self.share_close_of(tab, What::Tab, limit); }
    }

    /// Where one in the background goes when it gets a tab again: back into its space, else into the one
    /// that is shown or the first on its machine, else into a new one. None: it isn't there.
    pub(super) fn way_back(&self, address: &str, automatic: &str) -> Option<Spot> {
        if !self.is_unplaced(address) { return None; }
        let machine = on(address);
        let there = |space: &&model::Space| space.machine.as_deref() == machine;
        let from = self.came_from(address);
        let Some(space) = self.model.space(&from.id).or_else(|| self.model.active_space().filter(there)).or_else(|| self.model.spaces.iter().find(there)) else {
            return Some(Spot::NewWorkspace { cwd: from.folder, name: None, tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None });
        };
        let was = self.detached(address).map(|d| d.tab_name.clone().unwrap_or_default());
        // A name that the tab got from its program goes on following that. Its old tab may still be there.
        let name = was.unwrap_or_else(|| automatic.to_owned());
        let name = if space.tabs.iter().any(|t| t.name == name) && name != automatic { "" } else { &name };
        Some(self.new_tab_spot(&space.id, name, name == automatic, true))
    }
}
