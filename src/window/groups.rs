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
        let (steps, holds) = match self.join_steps(args) { Ok(steps) => steps, Err(why) => return json!({ "error": why }) };
        let reply = reply.take();
        cx.spawn_in(window, async move |this, cx| {
            let (mut done, mut out, mut written_at) = (Ok(()), Vec::new(), holds);
            for step in steps {
                let named = step.named;
                let at = Joins { machine: step.machine.clone(), workspace: step.workspace.clone(), group: step.group.clone() };
                let had = step.had.clone();
                let (told, written) = async_channel::bounded(1);
                let begun = this.update_in(cx, |this, window, cx| { let begun = this.join_step(step, told); this.sync(window, cx); begun }).unwrap_or_else(|_| Err("the window closed".into()));
                let result = match begun { Ok(()) => written.recv().await.unwrap_or_else(|_| Err(crate::shared::NotWritten::Never("the window closed".into()))).map_err(|why| why.to_string()), Err(why) => Err(why) };
                // What did not get there is not written later either.
                let result = result.map_err(|why| {
                    let sent = this.update(cx, |this, _| this.forget_mark(&at)).unwrap_or_default();
                    if sent { format!("{why}. It was sent, so it is not known whether {} has it: look there when it is back", if at.machine.is_empty() { "this computer".to_owned() } else { this.update(cx, |this, _| this.named(&at.machine)).ok().flatten().map_or_else(|| "that machine".to_owned(), |name| machines::label(&name)) }) } else { why }
                });
                let (is_in, left) = this.update(cx, |this, _| (this.has_mark(&at), this.named(&at.machine).or(at.machine.is_empty().then(String::new)).is_some_and(|name| this.is_there((!name.is_empty()).then_some(name.as_str())) && this.mark_in(&name, &at.workspace) != had))).unwrap_or_default();
                match result {
                    Ok(()) if is_in => if named { written_at.push(at); },
                    // The two that were named decide.
                    result if named => { done = Err(result.err().unwrap_or_else(|| "another window changed it meanwhile".into())); break; }
                    // Another part that was taken out meanwhile stays out.
                    _ if left => {}
                    Ok(()) => out.push((at, "another window changed it".to_owned())),
                    Err(why) => out.push((at, why)),
                }
                // Each answer can also say that somebody wrote after it.
                if !this.update(cx, |this, _| written_at.iter().all(|at| this.has_mark(at))).unwrap_or_default() { done = Err("another window changed it meanwhile".into()); break; }
            }
            let _ = this.update_in(cx, |this, window, cx| {
                let out: Vec<_> = out.iter().map(|(at, why)| json!({ "space": this.named_address(&crate::mirror::qualify(&at.workspace, (!at.machine.is_empty()).then_some(at.machine.as_str()))), "why": why })).collect();
                let mut answer = done.map_or_else(|why| json!({ "error": format!("They are not joined: {why}.") }), |()| json!({ "ok": true }));
                if answer["error"].is_null() && !out.is_empty() { answer["not_joined"] = out.into(); }
                match (reply, answer["error"].as_str(), answer["not_joined"].as_array()) {
                    (Some(reply), ..) => { let _ = reply.send(answer); }
                    (None, Some(why), _) => this.command_error("space.join", why, window, cx),
                    (None, None, Some(out)) => {
                        let parts: Vec<_> = out.iter().map(|one| format!("{}: {}", one["space"].as_str().and_then(shared::on).map_or_else(|| "This computer".to_owned(), machines::label), one["why"].as_str().unwrap_or_default())).collect();
                        this.layout_notice("Joined, but not all of it", &format!("{}.", parts.join(". ")), window, cx);
                    }
                    _ => {}
                }
            });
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

    /// Whether that space has this mark now.
    pub(super) fn has_mark(&self, at: &Joins) -> bool {
        let machine = if at.machine.is_empty() { Some(String::new()) } else { self.named(&at.machine) };
        machine.is_some_and(|machine| self.mark_in(&machine, &at.workspace).as_ref() == Some(&at.group.id))
    }

    /// A mark that did not get there is given up. Whether it was sent, so that nobody knows.
    fn forget_mark(&mut self, at: &Joins) -> bool {
        let machine = if at.machine.is_empty() { Some(String::new()) } else { self.named(&at.machine) };
        let Some(slot) = machine.as_ref().and_then(|machine| self.documents.get_mut(machine)) else { return false };
        let sent = slot.shared.forget_mark(&at.workspace, &at.group.id).unwrap_or(false);
        self.show_layouts(machine.as_deref().filter(|machine| !machine.is_empty()));
        sent
    }

    /// A new part whose space gets its mark only now: when that is written.
    pub(super) fn part_waits(&mut self, launch: &TerminalLaunch) -> Option<(Joins, async_channel::Receiver<crate::shared::Written>)> {
        let LaunchTarget::Space { group: Some(joins), .. } = &launch.target else { return None };
        let joins = Joins::clone(joins);
        let machine = self.named(&joins.machine).filter(|_| !joins.machine.is_empty());
        if self.documents.get(machine.as_deref().unwrap_or(""))?.shared.is_saved() { return None; }
        let (told, marked) = async_channel::bounded(1);
        let intent = Intent::Mark { workspace: joins.workspace.clone(), group: joins.group.clone() };
        // What it says is heard there.
        let _ = self.share_and_tell(machine.as_deref(), intent, Some(told));
        Some((joins, marked))
    }

    /// What was just read says how a space is called, or its folder and programs do. One that is away can have another name by now.
    pub(super) fn fresh_name(&self, id: &str) -> Option<String> {
        let mut space = self.model.space(id)?.clone();
        if let Some(group) = &space.group {
            space.name = self.with_fresh(|_, from| apollo_layout::joined(from).into_iter().find(|one| one.group.as_ref() == Some(group)).and_then(|one| one.name)).unwrap_or_default();
        }
        Some(self.model.space_name(&space, &home()))
    }

    pub(super) fn mark_in(&self, machine: &str, workspace: &str) -> Option<String> {
        self.documents.get(machine)?.shared.layout().workspaces.iter().find(|space| space.id == workspace)?.group().map(|group| group.id)
    }

    fn join_steps(&self, args: &Value) -> Result<(Vec<JoinStep>, Vec<Joins>), String> {
        let one = Self::owned(args, "id").or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space to join")?;
        let other = Self::arg(args, "with").ok_or("space.join needs with: the id of a space on another machine")?.to_owned();
        for id in [&one, &other] {
            let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
            self.can_be_a_part(space.machine.as_deref())?;
            // All parts of both get the mark and the name.
            for part in self.model.parts(id) { self.require_document(part.machine.as_deref())?; }
        }
        // Nobody named it: it keeps the name that it shows.
        let name = self.fresh_name(&one);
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
            Some(((!named, !stays), JoinStep { machine: if machine.is_empty() { machine } else { self.sure(&machine) }, workspace, group, had, named }))
        }).collect();
        steps.sort_by_key(|(order, _)| *order);
        let steps: Vec<_> = steps.into_iter().map(|(_, step)| step).collect();
        // One that has the mark and the name already is not written, and has to keep them.
        let group = steps.first().map(|step| step.group.clone());
        let holds = [&one, &other].into_iter().map(|id| (shared::on(id).map(|machine| self.sure(machine)).unwrap_or_default(), local(id, shared::on(id)).to_owned()))
            .filter(|(machine, workspace)| !steps.iter().any(|step| (&step.machine, &step.workspace) == (machine, workspace)))
            .filter_map(|(machine, workspace)| Some(Joins { machine, workspace, group: group.clone()? })).collect();
        Ok((steps, holds))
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
        if let LaunchTarget::Space { group: of, .. } = &mut launch.target {
            *of = Some(Box::new(Joins { machine: from.as_deref().map(|machine| self.sure(machine)).unwrap_or_default(), workspace: local(&space, from.as_deref()).to_owned(), group }));
        }
        Ok(launch)
    }

    /// The mark of a space, which it gets now if it has none. Alone it changes nothing for anybody. `named`: another machine
    /// gets a part, so one that nobody named keeps the name that it shows.
    pub(super) fn mark(&mut self, id: &str, named: bool) -> Result<Group, String> {
        let space = self.model.space(id).ok_or_else(|| format!("no space {id:?}"))?;
        self.can_be_a_part(space.machine.as_deref())?;
        // Of one that is away nobody knows whether it is still in there.
        self.require_document(space.machine.as_deref())?;
        if self.documents.get(space.machine.as_deref().unwrap_or("")).is_some_and(|slot| slot.seen.is_some()) { return Err("its machine was not read yet: try again in a moment".into()); }
        let workspace = local(id, space.machine.as_deref()).to_owned();
        let there = self.documents.get(space.machine.as_deref().unwrap_or("")).and_then(|slot| slot.shared.layout().workspaces.iter().find(|one| one.id == workspace));
        let has = there.ok_or_else(|| format!("the layout has no space {id:?}"))?.group();
        if let Some(group) = has.clone().filter(|group| !named || group.name.is_some()) { return Ok(group); }
        let (machine, name) = (space.machine.clone(), self.fresh_name(id).unwrap_or_default());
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

/// A space and the mark that it has to have for a new part of it. The machine by its id.
#[derive(Clone)]
pub(super) struct Joins { machine: String, workspace: String, pub(super) group: Group }

/// What a join writes for one part. The machine by its id, and the mark that the part had.
struct JoinStep { machine: String, workspace: String, group: Group, had: Option<String>, named: bool }

/// By the names of the machines.
fn named(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> {
    writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect()
}
