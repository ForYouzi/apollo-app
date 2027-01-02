//! One space with parts on several machines. Each part is a space in the layout of its own machine, and they
//! share a mark (`apollo_layout::Group`). So a program is started, closed and repaired only where it runs.
use super::*;
use crate::brand::NAME;
use crate::mirror::local;
use apollo_layout::{Group, Intent, Source, What};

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

    /// Each to the layout that it is for.
    fn share_all(&mut self, writes: Vec<(String, Intent)>) {
        for (machine, intent) in writes { self.shared_too((!machine.is_empty()).then_some(machine.as_str()), intent); }
    }

    /// A part that was away, or that an older client renamed, gets the name that counts.
    pub(super) fn agree_on_names(&mut self) {
        let now_ms = self.time(None);
        // Also by the time of a name that was seen on one that is away: the last one that a person gave counts. Only what was
        // just read is written, and only there does a name without a time count, which an older client gives.
        // A name that only the file from before the start has is written when its machine is back and says it itself.
        let writes = self.with_sources(|names, from| {
            let read: Vec<(Group, Option<&String>)> = names.iter().zip(from).filter(|(name, _)| self.documents[*name].seen.is_none())
                .flat_map(|(_, source)| &source.layout.workspaces).filter_map(|space| Some((space.group()?, space.name.as_ref()))).collect();
            let is_read = |intent: &Intent| matches!(intent, Intent::Group { group: Some(new), .. } if read.iter().any(|(group, name)| group.id == new.id && (group.name == new.name || *name == new.name.as_ref())));
            named(names, apollo_layout::late_names(from, now_ms).into_iter().filter(|(_, intent)| is_read(intent)).collect())
        });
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
            self.can_be_a_part(space.machine.as_deref())?;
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

/// What ends when spaces close. Each is an address, with its machine.
#[derive(Default)]
pub(super) struct Closing {
    now: Vec<String>,
    /// Programs on a machine that is away: helpers of what ends now. Core ends them when it is back.
    later: Vec<String>,
    /// What closing can't reach.
    pub(super) stays: Vec<String>,
    /// Programs that are only just being started, by what the layout calls that.
    starts: Vec<String>,
    /// How many of the helpers that end are not done.
    undone: usize,
}

impl Closing {
    fn all(&self) -> impl Iterator<Item = &String> { [&self.now, &self.later, &self.starts].into_iter().flatten() }

    fn is_more_than(&self, named: Option<&HashSet<String>>) -> bool { named.is_some_and(|named| self.all().any(|one| !named.contains(one))) }

    /// Each program is named, but for the plain case: all of it ends now, on one machine, with no helper that is not done,
    /// and the person was not asked before.
    fn each(&self, changed: bool) -> bool {
        let machines: HashSet<_> = self.now.iter().map(|t| shared::on(t)).collect();
        changed || self.undone > 0 || machines.len() > 1 || !self.later.is_empty() || !self.stays.is_empty()
    }

    /// Says that helpers that are not done end with these. None: there are none.
    fn also(&self) -> Option<String> {
        match self.undone {
            0 => None,
            1 => Some("1 agent started here is not done and ends too.".into()),
            n => Some(format!("{n} agents started here are not done and end too.")),
        }
    }
}

impl AppWindow {
    pub(super) fn is_there(&self, machine: Option<&str>) -> bool { self.documents.get(machine.unwrap_or("")).is_some_and(|slot| slot.available) }

    /// What ends with these, each with its helpers. A helper on a machine that is away doesn't end now.
    pub(super) fn what_ends(&self, ends: Vec<String>, stays: Vec<String>, starts: Vec<String>) -> Closing {
        let own = ends.len();
        let mut ends = self.kill_targets(ends);
        ends[own..].sort();
        let undone = ends[own..].iter().filter(|t| matches!(self.model.status(t), Some("working" | "blocked"))).count();
        let (helpers, later): (Vec<_>, _) = ends.split_off(own).into_iter().partition(|t| self.is_there(shared::on(t)));
        ends.extend(helpers);
        Closing { now: ends, later, stays: self.kill_targets(stays), starts, undone }
    }

    /// What closing a tab, a pane or one program does now: these are the programs in it.
    pub(super) fn closing_programs(&self, programs: Vec<String>, tab: Option<&str>) -> Closing {
        let (ends, stays) = programs.into_iter().partition(|t| self.is_there(shared::on(t)));
        self.what_ends(ends, stays, tab.map(|tab| self.starts_in(tab, What::Tab)).unwrap_or_default())
    }

    fn starts_in(&self, id: &str, what: fn(String) -> What) -> Vec<String> {
        let machine = shared::on(id);
        let ops = self.documents.get(machine.unwrap_or("")).map(|slot| slot.shared.starts_in(&what(local(id, machine).to_owned()))).unwrap_or_default();
        ops.into_iter().map(|op| crate::mirror::qualify(&op, machine)).collect()
    }

    /// What closing these parts does now.
    pub(super) fn closing_of(&self, parts: &[String], all: bool) -> Closing {
        let (here, away): (Vec<_>, Vec<_>) = parts.iter().filter_map(|id| self.model.space(id)).partition(|space| self.is_there(space.machine.as_deref()));
        // By where they run, not by where they are seen. All of a space is also what its tabs show of other machines.
        let inside = |spaces: &[&model::Space]| spaces.iter().flat_map(|space| self.programs_in(&space.id)).collect::<Vec<_>>();
        let (mut ends, mut stays) = (inside(&here), inside(&away));
        for (_, address) in here.iter().filter(|_| all).flat_map(|space| self.from_elsewhere_in(&space.tabs)) {
            let list = if self.is_there(shared::on(&address)) { &mut ends } else { &mut stays };
            if !list.contains(&address) { list.push(address); }
        }
        self.what_ends(ends, stays, here.iter().flat_map(|space| self.starts_in(&space.id, What::Workspace)).collect())
    }

    /// Asks a person before a tab, a pane or a program ends with helpers that are not done, or with something that
    /// the question before (`named`) didn't name. Whether it asks: then nothing ends now.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn asks_first(&mut self, title: &str, command: &str, mut args: Value, given: &Value, ends: &Closing, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<bool, String> {
        let changed = ends.is_more_than(agreed(given).as_ref());
        if !person { return if changed { Err(format!("{command}: something would end that is not in named")) } else { Ok(false) }; }
        if !changed && (given["confirmed"] == true || ends.undone == 0) { return Ok(false); }
        args["confirmed"] = true.into();
        self.ask_what_ends(title.to_owned(), ends.also().unwrap_or_default(), command, args, ends, ends.each(changed), changed, window, cx);
        Ok(true)
    }

    /// Somebody put something else there before it was written: it asks again, and closes if nothing is in it any more.
    pub(super) fn ask_again(&mut self, what: What, machine: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let id = |id: &str| crate::mirror::qualify(id, machine);
        let (command, target, id) = match &what {
            What::Workspace(space) => ("space.close", "id", id(space)),
            What::Tab(tab) => ("tab.close", "id", id(tab)),
            What::Pane(pane) => ("pane.close", "pane", self.seen_at(&id(pane)).unwrap_or_else(|| id(pane))),
            What::Detached(_) => return,
        };
        self.dispatch(command, &json!({ target: id, "confirmed": true, "named": [] }), true, window, cx);
    }

    /// `space.close`: with an id only that part, with `all` every part of it. What a person was asked about
    /// is in `named`: when something else would end by now, it asks again.
    pub(super) fn close_space(&mut self, args: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let (id, given) = (Self::owned(args, "id"), args["id"].is_null());
        let id = id.or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space to close")?;
        let space = self.model.space(&id).ok_or_else(|| format!("no space {id:?}"))?.clone();
        let whole: Vec<String> = self.model.parts(&id).iter().map(|part| part.id.clone()).collect();
        // A key or the palette means the space as it stands there. One on a single machine is all of it.
        let all = args["all"].as_bool().unwrap_or(person && given) || whole.len() == 1;
        let parts = if all { whole.clone() } else { vec![id.clone()] };
        let reached: Vec<String> = parts.iter().filter(|id| self.is_there(shared::on(id))).cloned().collect();
        // It says why it can't.
        if reached.is_empty() { self.require_document(space.machine.as_deref())?; }
        let (ends, named) = (self.closing_of(&parts, all), agreed(args));
        let changed = ends.is_more_than(named.as_ref());
        if args["confirmed"] != true || changed {
            if !person { return Err("space.close ends its terminals: pass confirmed: true".into()); }
            self.ask_to_close(&id, all, &parts, whole.len() > 1, &ends, changed, window, cx);
            return Ok(());
        }
        for part in &reached {
            let mut addresses = self.programs_in(part);
            if all { addresses.extend(self.model.space(part).map(|space| self.from_elsewhere_in(&space.tabs)).unwrap_or_default().into_iter().map(|(_, address)| address).filter(|address| self.is_there(shared::on(address)))); }
            self.end_when_written(addresses, person);
            self.close_part(part, all.then_some(&reached), named.as_ref());
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_to_close(&mut self, id: &str, all: bool, parts: &[String], joined: bool, ends: &Closing, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.model.space(id) else { return };
        let name = self.model.space_name(space, &home());
        let tabs: Vec<_> = parts.iter().filter_map(|id| self.model.space(id)).flat_map(|space| &space.tabs).collect();
        // What runs here and is seen in a tab elsewhere counts, and not the other way round when only this part closes.
        let seen: Vec<_> = tabs.iter().flat_map(|tab| model::addresses(&tab.root)).collect();
        let panes = tabs.iter().flat_map(|tab| tab.root.panes()).filter(|pane| all || !self.is_shown_from_elsewhere(&pane.id)).count()
            + parts.iter().flat_map(|part| self.programs_in(part)).filter(|address| !seen.contains(address)).count();
        let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        let mut detail = format!("{name} \u{2014} {}, {}", many(tabs.len(), "tab"), many(panes, "terminal"));
        if let Some(also) = ends.also() { detail += &format!(". {also}"); }
        let each = joined || ends.each(changed);
        let title = match space.machine.as_deref() {
            _ if !each => "Close space?".to_owned(),
            _ if all => format!("Close {name}?"),
            machine => format!("Close {name} on {}?", machine.map_or_else(|| "this computer".to_owned(), machines::label)),
        };
        self.ask_what_ends(title, detail, "space.close", json!({ "id": id, "all": all, "confirmed": true }), ends, each, changed, window, cx);
    }

    /// The question before something ends. The answer says what it is for. `each`: with the name of each program.
    #[allow(clippy::too_many_arguments)]
    fn ask_what_ends(&mut self, title: String, detail: String, command: &str, mut args: Value, ends: &Closing, each: bool, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        args["named"] = json!(ends.all().collect::<Vec<_>>());
        let mut props = json!({ "title": title, "detail": detail, "command": { "name": command, "args": args }, "changed": changed });
        let mut high = 0;
        if each {
            let groups = groups_of(ends);
            high = 124 + groups.iter().map(|group| 36 + 26 * group["programs"].as_array().map_or(0, Vec::len)).sum::<usize>() + if ends.starts.is_empty() { 0 } else { 26 } + if changed { 32 } else { 0 };
            (props["groups"], props["starts"]) = (json!(groups), ends.starts.len().into());
        }
        let mut spec = json!({ "mod": "confirm", "kind": "dialog", "width": if high > 0 { 520 } else { 380 }, "props": props });
        if high > 0 { spec["height"] = high.min(640).into(); }
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }
}

/// What a question says of each program.
pub(super) fn groups_of(ends: &Closing) -> Vec<Value> {
    let mut away: Vec<_> = ends.later.iter().filter_map(|t| shared::on(t)).map(machines::label).collect();
    away.sort();
    away.dedup();
    let group = |any: bool, title: String, tone: &str, all: &[String]| any.then(|| json!({ "title": title, "tone": tone, "programs": all }));
    [
        group(!ends.now.is_empty() || !ends.starts.is_empty(), "These end now".into(), "blocked", &ends.now),
        group(!ends.later.is_empty(), format!("These end when {} is back: their starter closes", away.join(" and ")), "working", &ends.later),
        group(!ends.stays.is_empty(), "These run on".into(), "foreground", &ends.stays),
    ].into_iter().flatten().collect()
}

/// What the question to the person named, if it was one.
pub(super) fn agreed(args: &Value) -> Option<HashSet<String>> {
    args["named"].as_array().map(|all| all.iter().filter_map(|one| one.as_str().map(str::to_owned)).collect())
}

/// By the names of the machines.
fn named(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> {
    writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect()
}
