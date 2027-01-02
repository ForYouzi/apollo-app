//! One space with parts on several machines. Each part is a space in the layout of its own machine, and they
//! share a mark (`apollo_layout::Group`). So a program is started, closed and repaired only where it runs.
use super::*;
use crate::brand::NAME;
use crate::mirror::local;
use apollo_layout::{Group, Intent, Source};

impl AppWindow {
    /// The layouts in the order that every client has: this computer, then the machines as core lists them.
    /// With the name of each (empty: this computer).
    pub(super) fn with_sources<T>(&self, then: impl FnOnce(&[String], &[Source]) -> T) -> T {
        let names: Vec<String> = std::iter::once(String::new()).chain(self.model.machines.iter().filter(|name| !self.model.apart.contains(*name)).cloned())
            .filter(|name| self.documents.contains_key(name)).collect();
        let cores: Vec<String> = names.iter().map(|name| if name.is_empty() { crate::mirror_sync::computer(&self.core).to_owned() } else { self.sure(name) }).collect();
        let sources: Vec<Source> = names.iter().zip(&cores).map(|(name, core)| {
            let slot = &self.documents[name];
            Source { core, layout: slot.seen.as_ref().unwrap_or(slot.shared.layout()), fresh: slot.available && slot.seen.is_none(), now_ms: slot.clock.now_ms() }
        }).collect();
        then(&names, &sources)
    }

    /// Only those that were just read: what is written comes from these alone.
    fn with_fresh<T>(&self, then: impl FnOnce(&[String], &[Source]) -> T) -> T {
        self.with_sources(|names, from| {
            let (names, from): (Vec<_>, Vec<_>) = names.iter().cloned().zip(from.iter().copied()).filter(|(_, source)| source.fresh).unzip();
            then(&names, &from)
        })
    }

    /// Each to the layout that it is for.
    fn share_all(&mut self, writes: Vec<(String, Intent)>) {
        for (machine, intent) in writes { self.shared_too((!machine.is_empty()).then_some(machine.as_str()), intent); }
    }

    /// A part that was away, or that an older client renamed, gets the name that counts.
    pub(super) fn agree_on_names(&mut self) {
        let now_ms = self.time(None);
        // Only of what was just read: a time that was saved or is old decides nothing. A newer name on a machine that is
        // away counts when that is back and says it.
        let writes = self.with_fresh(|names, from| named(names, apollo_layout::late_names(from, now_ms)));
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
        let writes = self.with_fresh(|names, from| named(names, apollo_layout::rename(from, &group, (!name.is_empty()).then_some(name), now_ms)));
        self.share_all(writes);
    }

    /// `space.join`: two spaces on different machines become one. Each of both is written by itself, first the one whose mark
    /// stays: when another window took one out or joined it with something else meanwhile, the rest is not done.
    pub(super) fn join_spaces(&mut self, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let steps = match self.join_steps(args) { Ok(steps) => steps, Err(why) => return json!({ "error": why }) };
        let reply = reply.take();
        cx.spawn_in(window, async move |this, cx| {
            let mut done = Ok(());
            for (i, step) in steps.into_iter().enumerate() {
                let (told, written) = async_channel::bounded(1);
                let begun = this.update_in(cx, |this, window, cx| { let begun = this.join_step(step, told); this.sync(window, cx); begun }).unwrap_or_else(|_| Err("the window closed".into()));
                let result = match begun { Ok(()) => written.recv().await.unwrap_or_else(|_| Err(crate::shared::NotWritten::Never("the window closed".into()))).map_err(|why| why.to_string()), Err(why) => Err(why) };
                // The two that were named decide. Another part that is not in it any more stays out.
                if i < 2 && let Err(why) = result { done = Err(why); break; }
            }
            let answer = done.map_or_else(|why| json!({ "error": format!("They are not joined: {why}.") }), |()| json!({ "ok": true }));
            match (reply, answer["error"].as_str()) {
                (Some(reply), _) => { let _ = reply.send(answer); }
                (None, Some(why)) => { let _ = this.update_in(cx, |this, window, cx| this.command_error("space.join", why, window, cx)); }
                _ => {}
            }
        }).detach();
        json!({ "ok": true })
    }

    /// One part gets the mark, if it still has the one that it had when the person asked.
    fn join_step(&mut self, step: JoinStep, told: crate::shared::Tell) -> Result<(), String> {
        let machine = if step.machine.is_empty() { String::new() } else { self.named(&step.machine).ok_or("its machine is gone")? };
        let on = (!machine.is_empty()).then_some(machine.as_str());
        if self.mark_in(&machine, &step.workspace) != step.had { return Err("another window changed it meanwhile".into()); }
        self.share_and_tell(on, Intent::Group { workspace: step.workspace, group: Some(step.group) }, Some(told)).map(drop)
    }

    fn mark_in(&self, machine: &str, workspace: &str) -> Option<String> {
        self.documents.get(machine)?.shared.layout().workspaces.iter().find(|space| space.id == workspace)?.group().map(|group| group.id)
    }

    fn join_steps(&self, args: &Value) -> Result<Vec<JoinStep>, String> {
        let one = Self::owned(args, "id").or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space to join")?;
        let other = Self::arg(args, "with").ok_or("space.join needs with: the id of a space on another machine")?.to_owned();
        for id in [&one, &other] {
            let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
            self.can_be_a_part(space.machine.as_deref())?;
            // All parts of both get the mark and the name.
            for part in self.model.parts(id) { self.require_document(part.machine.as_deref())?; }
        }
        // Nobody named it: it keeps the name that it shows.
        let name = self.model.space(&one).map(|space| self.model.space_name(space, &home()));
        let (now_ms, random) = (self.time(None), crate::shared::random());
        let writes = self.with_fresh(|names, from| {
            let at = |id: &str| names.iter().position(|name| *name == shared::on(id).unwrap_or_default());
            let (first, second) = at(&one).zip(at(&other)).ok_or("That machine is not in the list.")?;
            let (one, other) = ((first, local(&one, shared::on(&one))), (second, local(&other, shared::on(&other))));
            apollo_layout::join(from, one, other, name.as_deref(), random, now_ms).map(|writes| named(names, writes)).map_err(|why| match why {
                apollo_layout::Refused::Invalid(why) if why.contains("same machine") => "Both have a part on the same machine. Move the tabs of one into the other instead.".into(),
                why => why.to_string(),
            })
        })?;
        let mut steps: Vec<_> = writes.into_iter().filter_map(|(machine, intent)| {
            let Intent::Group { workspace, group: Some(group) } = intent else { return None };
            let named = [&one, &other].into_iter().any(|id| (shared::on(id).unwrap_or_default(), local(id, shared::on(id))) == (machine.as_str(), workspace.as_str()));
            let had = self.mark_in(&machine, &workspace);
            let stays = had.as_ref() == Some(&group.id);
            Some(((!named, !stays), JoinStep { machine: if machine.is_empty() { machine } else { self.sure(&machine) }, workspace, group, had }))
        }).collect();
        steps.sort_by_key(|(order, _)| *order);
        Ok(steps.into_iter().map(|(_, step)| step).collect())
    }

    /// Not on a device of an Apollo Network.
    fn can_be_a_part(&self, machine: Option<&str>) -> Result<(), String> {
        match machine.filter(|machine| self.model.apart.contains(*machine)) {
            Some(machine) => Err(format!("{} is a device of your {NAME} Network: its spaces stay apart.", machines::label(machine))),
            None => Ok(()),
        }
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

    /// The name of a space that has nothing on this machine yet, and can have.
    pub(super) fn first_time_on(&self, machine: &str, space: Option<&str>) -> Option<String> {
        let space = space.map_or_else(|| self.model.active_space(), |id| self.model.space(id))?;
        if self.can_be_a_part(Some(machine)).and(self.can_be_a_part(space.machine.as_deref())).is_err() { return None; }
        self.part_on(&space.id, machine).is_none().then(|| self.model.space_name(space, &home()))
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
        let from = self.model.space(&space).ok_or_else(|| format!("no space {space:?}"))?.machine.clone();
        if let Some(part) = self.part_on(&space, machine) { return self.prepare_tab(Some(part), name, folder, argv, task, focus, window); }
        for machine in [on.as_deref(), from.as_deref()] { self.can_be_a_part(machine)?; }
        self.require_document(on.as_deref())?;
        let group = self.mark(&space, true)?;
        let folder = folder.map(|folder| Self::from_home(folder.trim(), on.as_deref()));
        let mut launch = self.prepare_space(group.name.as_deref().unwrap_or_default(), folder, Some(name), argv, task, on, focus, window);
        if let LaunchTarget::Space { group: of, .. } = &mut launch.target { *of = Some(Box::new(group)); }
        Ok(launch)
    }

    /// The mark of a space, which it gets now if it has none. Alone it changes nothing for anybody. `named`: another machine
    /// gets a part, so one that nobody named keeps the name that it shows.
    pub(super) fn mark(&mut self, id: &str, named: bool) -> Result<Group, String> {
        let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
        self.can_be_a_part(space.machine.as_deref())?;
        let workspace = local(id, space.machine.as_deref()).to_owned();
        let there = self.documents.get(space.machine.as_deref().unwrap_or("")).and_then(|slot| slot.shared.layout().workspaces.iter().find(|one| one.id == workspace));
        let has = there.ok_or_else(|| format!("the layout has no space {id:?}"))?.group();
        if let Some(group) = has.clone().filter(|group| !named || group.name.is_some()) { return Ok(group); }
        let (machine, name) = (space.machine.clone(), self.model.space_name(space, &home()));
        let group = Group { id: format!("g-{:016x}", crate::shared::random()), name: named.then_some(name), named_ms: self.time(machine.as_deref()), extra: Default::default() };
        if let Some(has) = has {
            let group = Group { id: has.id, ..group };
            self.share(machine.as_deref(), Intent::Group { workspace, group: Some(group.clone()) })?;
            return Ok(group);
        }
        self.share(machine.as_deref(), Intent::Mark { workspace, group })?
            .group.ok_or_else(|| format!("a newer {NAME} wrote this space: update this one"))
    }
}

/// What a join writes for one part. The machine by its id, and the mark that the part had.
struct JoinStep { machine: String, workspace: String, group: Group, had: Option<String> }

/// By the names of the machines.
fn named(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> {
    writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect()
}
