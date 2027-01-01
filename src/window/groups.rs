//! One space with parts on several machines. Each part is a space in the layout of its own machine, and they
//! share a mark (`apollo_layout::Group`). So a program is started, closed and repaired only where it runs.
use super::*;
use crate::mirror::local;
use apollo_layout::{Group, Intent, Source};

impl AppWindow {
    /// The layouts in the order that every client has: this computer, then the machines as core lists them.
    /// With the name of each (empty: this computer).
    fn with_sources<T>(&self, then: impl FnOnce(&[String], &[Source]) -> T) -> T {
        let names: Vec<String> = std::iter::once(String::new()).chain(self.model.machines.iter().filter(|name| !self.model.apart.contains(*name)).cloned())
            .filter(|name| self.documents.contains_key(name)).collect();
        let cores: Vec<String> = names.iter().map(|name| if name.is_empty() { crate::mirror_sync::computer(&self.core).to_owned() } else { self.sure(name) }).collect();
        let sources: Vec<Source> = names.iter().zip(&cores).map(|(name, core)| {
            let slot = &self.documents[name];
            Source { core, layout: slot.shared.layout(), fresh: slot.available, now_ms: slot.clock.now_ms() }
        }).collect();
        then(&names, &sources)
    }

    /// Each to the layout that it is for.
    fn share_all(&mut self, writes: Vec<(String, Intent)>) {
        for (machine, intent) in writes { self.shared_too((!machine.is_empty()).then_some(machine.as_str()), intent); }
    }

    /// A part that was away, or that an older client renamed, gets the name that counts.
    pub(super) fn agree_on_names(&mut self) {
        let now_ms = self.time(None);
        let writes = self.with_sources(|names, from| named(names, apollo_layout::late_names(from, now_ms)));
        self.share_all(writes);
    }

    /// A part that is away can still have an old one.
    pub(super) fn one_name_for_all_parts(&mut self) {
        if self.model.spaces.iter().all(|space| space.group.is_none()) { return; }
        let names: HashMap<String, String> = self.with_sources(|_, from| apollo_layout::joined(from).into_iter().filter_map(|space| Some((space.group?, space.name.unwrap_or_default()))).collect());
        for space in &mut self.model.spaces {
            if let Some(name) = space.group.as_ref().and_then(|group| names.get(group)) { space.name.clone_from(name); }
        }
    }

    /// All parts of a space get the name; one that is away gets it when it is back.
    pub(super) fn rename_space(&mut self, id: &str, name: &str) {
        let Some(group) = self.model.space(id).and_then(|space| space.group.clone()) else {
            if let Some(space) = self.model.space_mut(id) { space.name = name.to_owned(); }
            return self.share_name(id, apollo_layout::What::Workspace, name);
        };
        let now_ms = self.time(None);
        let writes = self.with_sources(|names, from| named(names, apollo_layout::rename(from, &group, (!name.is_empty()).then_some(name), now_ms)));
        self.share_all(writes);
    }

    /// `space.join`: two spaces on different machines become one.
    pub(super) fn join_spaces(&mut self, args: &Value) -> Result<Value, String> {
        let one = Self::owned(args, "id").or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space to join")?;
        let other = Self::arg(args, "with").ok_or("space.join needs with: the id of a space on another machine")?.to_owned();
        for id in [&one, &other] {
            let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
            if let Some(machine) = space.machine.as_ref().filter(|machine| self.model.apart.contains(*machine)) {
                return Err(format!("{} is a device of your Apollo Network: its spaces stay apart.", machines::label(machine)));
            }
            self.require_document(space.machine.as_deref())?;
        }
        // Nobody named it: it keeps the name that it shows.
        let name = self.model.space(&one).map(|space| self.model.space_name(space, &home()));
        let (now_ms, random) = (self.time(None), crate::shared::random());
        let writes = self.with_sources(|names, from| {
            let at = |id: &str| names.iter().position(|name| *name == shared::on(id).unwrap_or_default());
            let (first, second) = at(&one).zip(at(&other)).ok_or("That machine is not in the list.")?;
            let (one, other) = ((first, local(&one, shared::on(&one))), (second, local(&other, shared::on(&other))));
            apollo_layout::join(from, one, other, name.as_deref(), random, now_ms).map(|writes| named(names, writes)).map_err(|why| match why {
                apollo_layout::Refused::Invalid(why) if why.contains("same machine") => "Both have a part on the same machine. Move the tabs of one into the other instead.".into(),
                why => why.to_string(),
            })
        })?;
        self.share_all(writes);
        Ok(json!({ "ok": true }))
    }

    /// `space.leave`: this part is a space of its own again.
    pub(super) fn leave_space(&mut self, args: &Value) -> Result<Value, String> {
        let id = Self::owned(args, "id").or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space")?;
        let space = self.model.space(&id).ok_or_else(|| format!("no space {id:?}"))?;
        if self.model.parts(&id).len() < 2 { return Err(format!("{} has no parts on other machines", self.model.space_name(space, &home()))); }
        let machine = space.machine.clone();
        self.share(machine.as_deref(), Intent::Group { workspace: local(&id, machine.as_deref()).to_owned(), group: None })?;
        Ok(json!({ "ok": true }))
    }

    /// The part of a space on this machine (empty: this computer).
    pub(super) fn part_on(&self, space: &str, machine: &str) -> Option<String> {
        self.model.parts(space).into_iter().find(|part| part.machine.as_deref().unwrap_or_default() == machine).map(|part| part.id.clone())
    }

    /// A new tab of a space on this machine: in its part there, or in a new part.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn prepare_on(&mut self, machine: &str, space: Option<String>, name: &str, folder: Option<String>, argv: Option<Vec<String>>, task: Option<&str>, focus: bool, window: &Window) -> Result<TerminalLaunch, String> {
        let on = (!machine.is_empty()).then(|| machine.to_owned());
        let Some(space) = space.or_else(|| self.model.active_space().map(|space| space.id.clone())) else {
            return Ok(self.prepare_space("", folder, Some(name), argv, task, on, focus, window));
        };
        if self.model.space(&space).is_none() { return Err(format!("no space {space:?}")); }
        if let Some(part) = self.part_on(&space, machine) { return self.prepare_tab(Some(part), name, folder, argv, task, focus, window); }
        if self.model.apart.contains(machine) { return Err(format!("{} is a device of your Apollo Network: its spaces stay apart.", machines::label(machine))); }
        self.require_document(on.as_deref())?;
        let group = self.mark(&space)?;
        let mut launch = self.prepare_space(group.name.as_deref().unwrap_or_default(), folder, Some(name), argv, task, on, focus, window);
        if let LaunchTarget::Space { group: of, .. } = &mut launch.target { *of = Some(Box::new(group)); }
        Ok(launch)
    }

    /// The mark of a space, which it gets now if it has none. Alone it changes nothing for anybody.
    fn mark(&mut self, id: &str) -> Result<Group, String> {
        let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
        let (machine, name) = (space.machine.clone(), self.model.space_name(space, &home()));
        let group = Group { id: format!("g-{:016x}", crate::shared::random()), name: Some(name), named_ms: self.time(None), extra: Default::default() };
        self.share(machine.as_deref(), Intent::Mark { workspace: local(id, machine.as_deref()).to_owned(), group })?
            .group.ok_or_else(|| "a newer Apollo wrote this space: update this one".into())
    }
}

/// By the names of the machines.
fn named(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> {
    writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect()
}
