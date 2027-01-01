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
            Source { core, layout: slot.seen.as_ref().unwrap_or(slot.shared.layout()), fresh: slot.available, now_ms: slot.clock.now_ms() }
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
                return Err(format!("{} is a device of your {NAME} Network: its spaces stay apart.", machines::label(machine)));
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

    /// The name of a space that has nothing on this machine yet.
    pub(super) fn first_time_on(&self, machine: &str, space: Option<&str>) -> Option<String> {
        let space = space.map_or_else(|| self.model.active_space(), |id| self.model.space(id))?;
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
        if self.model.space(&space).is_none() { return Err(format!("no space {space:?}")); }
        if let Some(part) = self.part_on(&space, machine) { return self.prepare_tab(Some(part), name, folder, argv, task, focus, window); }
        if self.model.apart.contains(machine) { return Err(format!("{} is a device of your {NAME} Network: its spaces stay apart.", machines::label(machine))); }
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
}

impl AppWindow {
    pub(super) fn is_there(&self, machine: Option<&str>) -> bool { self.documents.get(machine.unwrap_or("")).is_some_and(|slot| slot.available) }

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
        // With the helpers that end with each: on a machine that is away none of them does.
        let stays = self.kill_targets(stays);
        let (now, later): (Vec<_>, Vec<_>) = self.kill_targets(ends).into_iter().partition(|t| self.is_there(shared::on(t)));
        let starts = here.iter().flat_map(|space| {
            let machine = space.machine.as_deref();
            let ops = self.documents.get(machine.unwrap_or("")).map(|slot| slot.shared.starts_in(local(&space.id, machine))).unwrap_or_default();
            ops.into_iter().map(move |op| crate::mirror::qualify(&op, machine))
        }).collect();
        Closing { now, later, stays, starts }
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
        let ends = self.closing_of(&parts, all);
        let named: Option<HashSet<String>> = args["named"].as_array().map(|all| all.iter().filter_map(|one| one.as_str().map(str::to_owned)).collect());
        let changed = named.as_ref().is_some_and(|named| [&ends.now, &ends.later, &ends.starts].into_iter().flatten().any(|one| !named.contains(one)));
        if args["confirmed"] != true || changed {
            if !person { return Err("space.close ends its terminals: pass confirmed: true".into()); }
            self.ask_to_close(&id, all, &parts, whole.len() > 1, &ends, changed, window, cx);
            return Ok(());
        }
        for part in reached {
            let machine = shared::on(&part).map(str::to_owned);
            // The same once more when it is written: somebody can start something in between.
            let starts = ends.starts.iter().filter(|one| shared::on(one) == machine.as_deref()).map(|one| local(one, machine.as_deref()).to_owned()).collect();
            let mut addresses = self.programs_in(&part);
            if all { addresses.extend(self.model.space(&part).map(|space| self.from_elsewhere_in(&space.tabs)).unwrap_or_default().into_iter().map(|(_, address)| address).filter(|address| self.is_there(shared::on(address)))); }
            self.closing(addresses, person);
            self.close_part(&part, all, named.as_ref(), starts);
        }
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    fn ask_to_close(&mut self, id: &str, all: bool, parts: &[String], joined: bool, ends: &Closing, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.model.space(id) else { return };
        let name = self.model.space_name(space, &home());
        let place = |machine: Option<&str>| machine.map_or_else(|| "this computer".to_owned(), machines::label);
        let tabs: Vec<_> = parts.iter().filter_map(|id| self.model.space(id)).flat_map(|space| &space.tabs).collect();
        let panes: usize = tabs.iter().map(|tab| tab.root.panes().len()).sum();
        let mut detail = format!("{name} \u{2014} {} tabs, {panes} terminals", tabs.len());
        if let Some(also) = self.not_done(tabs.iter().flat_map(|tab| model::addresses(&tab.root)).collect()) { detail += &format!(". {also}"); }
        let named: Vec<_> = [&ends.now, &ends.later, &ends.starts].into_iter().flatten().collect();
        let command = json!({ "name": "space.close", "args": { "id": id, "all": all, "confirmed": true, "named": named } });
        let mut props = json!({ "title": "Close space?", "detail": detail, "command": command });
        let mut high = 0;
        // Where not everything ends now, or on more than one machine, each is named.
        if joined || !ends.later.is_empty() || !ends.stays.is_empty() {
            props["title"] = if all { format!("Close {name}?") } else { format!("Close {name} on {}?", place(space.machine.as_deref())) }.into();
            let away: Vec<String> = { let mut names: Vec<_> = ends.later.iter().filter_map(|t| shared::on(t)).map(machines::label).collect(); names.sort(); names.dedup(); names };
            let group = |title: String, tone: &str, all: &[String]| (!all.is_empty()).then(|| json!({ "title": title, "tone": tone, "programs": all }));
            let groups: Vec<_> = [
                group("These end now".into(), "blocked", &ends.now),
                group(format!("These end when {} is back: their starter closes", away.join(" and ")), "working", &ends.later),
                group("These run on".into(), "foreground", &ends.stays),
            ].into_iter().flatten().collect();
            let rows = |n: usize| if n > MOST { MOST + 1 } else { n };
            high = 124 + groups.iter().map(|group| 36 + 26 * rows(group["programs"].as_array().map_or(0, Vec::len))).sum::<usize>() + if ends.starts.is_empty() { 0 } else { 26 } + if changed { 32 } else { 0 };
            (props["groups"], props["starts"], props["most"]) = (json!(groups), ends.starts.len().into(), MOST.into());
        }
        props["changed"] = changed.into();
        let mut spec = json!({ "mod": "confirm", "kind": "dialog", "width": if high > 0 { 520 } else { 380 }, "props": props });
        if high > 0 { spec["height"] = high.min(640).into(); }
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }
}

/// So many of each kind does the question name.
const MOST: usize = 8;

/// By the names of the machines.
fn named(names: &[String], writes: Vec<(usize, Intent)>) -> Vec<(String, Intent)> {
    writes.into_iter().map(|(at, intent)| (names[at].clone(), intent)).collect()
}
