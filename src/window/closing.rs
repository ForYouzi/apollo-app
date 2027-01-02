//! Closing. What a pane, a tab, a space or a worktree ends and what runs on is worked out in one place. That is
//! the plan: the question to a person shows it, the answer is held against it, and so is each close again when its
//! layout is written and another window was faster. When anything is different by then, a person is asked again and
//! a script gets an error. Each way to close comes through here.
use super::{shared::on, *};
use crate::mirror::{local, qualify};
use crate::shared::Closed;
use apollo_layout::{Intent, What};

/// What closes. The ids are as the window has them.
pub(super) enum Closes {
    /// A pane with the program that is seen in it.
    Pane(String),
    /// A tab with what is seen in it. `keep`: its agents run on.
    Tab { id: String, keep: bool },
    /// These parts of spaces with what belongs to them, wherever that is seen.
    Parts(Vec<String>),
    Program(String),
}

/// What ends and what doesn't. Each is an address, with its machine.
#[derive(Default)]
pub(super) struct Closing {
    /// What is closed itself, then the helpers that end with it.
    now: Vec<String>,
    /// How many of `now` are closed themselves.
    own: usize,
    /// Programs on a machine that is away: helpers of what ends now. Core ends them when it is back.
    later: Vec<String>,
    /// What runs on: its machine is away, it is an agent that is kept, or it belongs somewhere else.
    pub(super) stays: Vec<String>,
    /// Programs that are only just being started, by what the layout calls that.
    starts: Vec<String>,
    /// How many of the helpers that end are not done.
    undone: usize,
    /// Where the person sees those that are not seen in what closes.
    places: HashMap<String, String>,
    /// The parts of spaces that close.
    parts: Vec<String>,
}

#[derive(Clone, Copy, PartialEq)]
enum Fate { Ends, Later, Stays }

/// One program in a plan, as the person saw it. The name only when somebody gave it: the others change while it works.
/// `kind`: that of an agent. Another command in the same shell is no other program.
#[derive(Clone, PartialEq)]
struct Planned { fate: Fate, kind: Option<String>, pid: Option<u64>, name: Option<String>, place: Option<String> }

/// What a close does, from the question until it is written. All addresses have the id of their machine.
pub(super) struct Plan {
    /// The command and its arguments, to ask once more the same way.
    command: &'static str,
    args: Value,
    programs: HashMap<String, Planned>,
    starts: HashSet<String>,
    /// Each part that closes, with the mark of the space that it is in.
    parts: HashMap<String, Option<String>>,
    /// Who did it is asked again. Else it is a script, or a dialog of its own.
    asks: bool,
    /// Closes on their way to the layouts.
    left: usize,
    /// Why a part of it did not close.
    failed: Option<String>,
    answer: Value,
    reply: Option<std::sync::mpsc::Sender<Value>>,
}

/// What may end now: for a script without a list, all.
struct Agreed { plan: u64, limit: Option<HashSet<String>> }

impl Closing {
    fn all(&self) -> impl Iterator<Item = &String> { [&self.now, &self.later, &self.starts].into_iter().flatten() }

    /// Without those that end with them.
    pub(super) fn own(&self) -> &[String] { &self.now[..self.own] }

    /// Each program is named, but for the plain case: all of it ends now, on one machine, seen in what closes, with no
    /// helper that is not done, and the person was not asked before.
    fn each(&self, changed: bool) -> bool {
        let machines: HashSet<_> = self.now.iter().map(|t| on(t)).collect();
        changed || self.undone > 0 || machines.len() > 1 || !self.later.is_empty() || !self.stays.is_empty() || !self.starts.is_empty() || !self.places.is_empty()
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

    /// What closing this does now. An error: nobody can say, so nothing closes.
    pub(super) fn closing(&self, what: &Closes) -> Result<Closing, String> {
        let there = |address: &String| self.is_there(on(address));
        let (mut ends, mut stays, mut starts, mut inside) = (Vec::new(), Vec::new(), Vec::new(), HashSet::new());
        match what {
            Closes::Pane(pane) => {
                let program: Vec<_> = self.model.address_of(pane).into_iter().collect();
                (ends, stays) = program.into_iter().partition(there);
                stays.extend(self.nameless(|_, _, id| id == local(pane, on(pane)), on(pane)));
                starts = self.starts_in(&self.at_home(pane), What::Pane);
                inside.insert(pane.clone());
            }
            Closes::Tab { id, keep } => {
                let tab = self.model.tab(id).ok_or_else(|| format!("no tab {id:?}"))?;
                self.can_say_all(|_, tab| tab.id == local(id, on(id)), on(id))?;
                // Nobody knows yet whether that is an agent.
                if *keep && !self.starts_in(id, What::Tab).is_empty() { return Err("Nothing was closed: something in it is only just starting, and it can be an agent. Try again in a moment.".into()); }
                let kept: HashSet<String> = if *keep { self.agent_panes(id).iter().filter_map(|pane| self.model.address_of(pane)).collect() } else { HashSet::new() };
                (ends, stays) = model::addresses(&tab.root).into_iter().partition(|address| there(address) && !kept.contains(address));
                // What was moved into another tab stays there.
                stays.extend(self.unseen_in(id).iter().filter_map(|home| self.terminal_at(home)));
                stays.extend(self.nameless(|_, tab, _| tab == local(id, on(id)), on(id)));
                starts = self.starts_in(id, What::Tab);
                inside.extend(tab.root.panes().iter().map(|pane| pane.id.clone()));
            }
            Closes::Parts(parts) => {
                for part in parts {
                    self.can_say_all(|space, _| space.id == local(part, on(part)), on(part))?;
                    let list = if self.is_there(on(part)) { &mut ends } else { &mut stays };
                    list.extend(self.programs_in(part));
                    stays.extend(self.nameless(|space, _, _| space == local(part, on(part)), on(part)));
                }
                let reached: Vec<_> = parts.iter().filter(|part| self.is_there(on(part))).filter_map(|part| self.model.space(part)).collect();
                // What belongs to another space and is only seen in this one goes back to its own tab.
                for (_, address) in reached.iter().flat_map(|space| self.from_elsewhere_in(&space.tabs)) {
                    if !ends.contains(&address) && !stays.contains(&address) { stays.push(address); }
                }
                starts = reached.iter().flat_map(|space| self.starts_in(&space.id, What::Workspace)).collect();
                inside.extend(parts.iter().filter_map(|part| self.model.space(part)).flat_map(|space| &space.tabs).flat_map(|tab| tab.root.panes()).map(|pane| pane.id.clone()));
            }
            Closes::Program(address) => ends.push(address.clone()),
        }
        // A popup or helper of one window of Apollo TUI only loses its pane.
        stays.extend(ends.extract_if(.., |address| crate::apc::of_apollo_tui(address, &self.live)));
        let mut found = self.what_ends(ends, stays, starts);
        if matches!(what, Closes::Program(_)) { return Ok(found); }
        let places = found.now.iter().chain(&found.later).chain(&found.stays).filter(|address| self.model.pane_of(address).is_some_and(|pane| !inside.contains(&pane)));
        if let Closes::Parts(parts) = what { found.parts.clone_from(parts); }
        found.places = places.filter_map(|address| Some((address.clone(), self.place_of(address)?))).collect();
        Ok(found)
    }

    /// These end, each with its helpers, and those run on. A helper on a machine that is away doesn't end now.
    pub(super) fn what_ends(&self, ends: Vec<String>, stays: Vec<String>, starts: Vec<String>) -> Closing {
        let own = ends.len();
        let mut ends = self.kill_targets(ends);
        ends[own..].sort();
        let undone = ends[own..].iter().filter(|t| matches!(self.model.status(t), Some("working" | "blocked"))).count();
        let (helpers, later): (Vec<_>, _) = ends.split_off(own).into_iter().partition(|t| self.is_there(on(t)));
        ends.extend(helpers);
        let mut stays = self.kill_targets(stays);
        stays.retain(|t| !ends.contains(t) && !later.contains(t));
        Closing { now: ends, own, later, stays, starts, undone, places: HashMap::new(), parts: Vec::new() }
    }

    /// What a tab shows of a machine that was never read has no name here, so nobody can say what would happen to it.
    fn can_say_all(&self, inside: impl Fn(&apollo_layout::Space, &apollo_layout::Tab) -> bool, machine: Option<&str>) -> Result<(), String> {
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return Ok(()) };
        for (space, tab, _, pane) in slot.seen.as_ref().unwrap_or(slot.shared.layout()).panes() {
            let Some(shows) = pane.shows().filter(|_| inside(space, tab)) else { continue };
            let Some(name) = self.machine_names.get(&shows.core) else { continue };
            if self.documents.get(name).is_some_and(|slot| !slot.known && slot.seen.is_none()) {
                return Err(format!("Nothing was closed: it shows a program of {}, which could not be read yet, so nobody can say which one.", machines::label(name)));
            }
        }
        Ok(())
    }

    /// What is shown there of machines that are not in the list: nobody can say more of it than that it runs on.
    fn nameless(&self, inside: impl Fn(&str, &str, &str) -> bool, machine: Option<&str>) -> Vec<String> {
        let Some(slot) = self.documents.get(machine.unwrap_or("")) else { return Vec::new() };
        let here = crate::mirror_sync::computer(&self.core);
        slot.shared.layout().panes().filter(|(space, tab, id, _)| inside(&space.id, &tab.id, id)).filter_map(|(.., pane)| pane.shows())
            .filter(|shows| shows.core != here && !self.machine_names.contains_key(&shows.core) && !self.documents.contains_key(&shows.core)).map(|shows| format!("{NAMELESS}{}", shows.view)).collect()
    }

    fn starts_in(&self, id: &str, what: fn(String) -> What) -> Vec<String> {
        let machine = on(id);
        let ops = self.documents.get(machine.unwrap_or("")).map(|slot| slot.shared.starts_in(&what(local(id, machine).to_owned()))).unwrap_or_default();
        ops.into_iter().map(|op| qualify(&op, machine)).collect()
    }

    fn planned(&self, ends: &Closing) -> HashMap<String, Planned> {
        [(Fate::Ends, &ends.now), (Fate::Later, &ends.later), (Fate::Stays, &ends.stays)].into_iter().flat_map(|(fate, all)| all.iter().map(move |address| (fate, address))).map(|(fate, address)| (self.sure_address(address), Planned {
            fate, kind: self.agent_kind(address), pid: self.live.get(address).and_then(|r| r["pid"].as_u64()),
            name: Some(self.names_of(address)).filter(|names| names.given).map(|names| names.short), place: ends.places.get(address).cloned(),
        })).collect()
    }

    /// Each part with the mark that it has now.
    fn marks_of(&self, parts: &[String]) -> HashMap<String, Option<String>> {
        parts.iter().map(|part| (self.sure_address(part), self.mark_in(on(part).unwrap_or(""), local(part, on(part))))).collect()
    }

    /// Whether this is something else than what the question showed, or more than the list of a script allows.
    fn is_other(&self, ends: &Closing, given: &Value) -> bool {
        let starts: HashSet<_> = ends.starts.iter().map(|op| self.sure_address(op)).collect();
        let fits = |plan: &Plan| plan.programs == self.planned(ends) && plan.starts == starts && plan.parts == self.marks_of(&ends.parts);
        if let Some(plan) = given["plan"].as_str() && !plan.parse().ok().and_then(|plan: u64| self.plans.get(&plan)).is_some_and(fits) { return true; }
        let Some(named) = given["named"].as_array() else { return false };
        let named: HashSet<_> = named.iter().filter_map(|one| Some(self.sure_address(one.as_str()?))).collect();
        ends.all().any(|one| !named.contains(&self.sure_address(one)))
    }

    fn keep_plan(&mut self, command: &'static str, args: Value, ends: &Closing, asks: bool) -> u64 {
        self.plans_made += 1;
        self.forget_old_plans();
        let (programs, starts) = (self.planned(ends), ends.starts.iter().map(|op| self.sure_address(op)).collect());
        let parts = self.marks_of(&ends.parts);
        self.plans.insert(self.plans_made, Plan { command, args, programs, starts, parts, asks, left: 0, failed: None, answer: json!({ "ok": true }), reply: None });
        self.plans_made
    }

    /// Asks a person before something ends, when there is more to say than what they see (`asks`), or when it is not what
    /// the question before said. None: nothing closes now, as it asked, or as a layout has to be written first. `each`:
    /// with the name of each program also in the plain case.
    #[allow(clippy::too_many_arguments)]
    fn agrees(&mut self, title: &str, detail: Option<String>, command: &'static str, args: Value, given: &Value, ends: &Closing, (asks, each): (bool, bool), person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<Option<Agreed>, String> {
        let changed = self.is_other(ends, given);
        if let Some(plan) = given["plan"].as_str().and_then(|plan| plan.parse().ok()) { self.plans.remove(&plan); }
        if !person && changed { return Err(format!("{command}: something else would end now than what was agreed")); }
        let plan = self.keep_plan(command, args.clone(), ends, person);
        if person && (changed || given["confirmed"] != true && asks) {
            self.ask_what_ends(title.to_owned(), detail.unwrap_or_else(|| ends.also().unwrap_or_default()), plan, ends, each || ends.each(changed), changed, window, cx);
            return Ok(None);
        }
        // Behind another write it would be closed by what is known now: it waits, and is looked at again then.
        let machines: HashSet<String> = ends.now.iter().chain(&ends.stays).chain(Self::arg(&args, "id").or(Self::arg(&args, "pane")).map(str::to_owned).as_ref()).map(|id| on(id).map_or_else(String::new, |machine| self.named(machine).unwrap_or_else(|| machine.to_owned()))).collect();
        if command != "terminal.kill" && machines.iter().any(|machine| self.is_busy(machine)) {
            let mut args = args;
            // The same key once more while the first waits.
            if person && self.closes_wait.iter().any(|close| close.command == command && (&close.args["id"], &close.args["pane"]) == (&args["id"], &args["pane"])) { self.plans.remove(&plan); return Ok(None); }
            (args["confirmed"], args["plan"]) = (true.into(), plan.to_string().into());
            if !given["named"].is_null() { args["named"] = given["named"].clone(); }
            self.closes_wait.push(WaitingClose { machines, command, args, person, reply: self.close_reply.take() });
            return Ok(None);
        }
        let limit = (person || given["named"].is_array()).then(|| ends.all().map(|one| self.sure_address(one)).collect());
        Ok(Some(Agreed { plan, limit }))
    }

    fn is_busy(&self, machine: &str) -> bool { self.documents.get(machine).is_some_and(|slot| slot.available && (slot.pending.is_some() || !slot.shared.is_saved())) }

    /// Closes that waited until their layouts were written.
    pub(super) fn close_waiting(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let now: Vec<_> = { let all = std::mem::take(&mut self.closes_wait); let (now, later) = all.into_iter().partition(|close| !close.machines.iter().any(|machine| self.is_busy(machine))); self.closes_wait = later; now };
        for WaitingClose { command, args, person, reply, .. } in now {
            self.close_reply = reply;
            let before = self.reply.take();
            // By the names that the machines have now.
            let mut args = args;
            let gone = ["id", "pane"].into_iter().any(|key| { let Some(sure) = Self::owned(&args, key) else { return false }; let now = self.named_address(&sure); let gone = now.is_none(); args[key] = now.into(); gone });
            if gone { self.fail("its machine is gone"); } else { self.dispatch(command, &args, person, window, cx); }
            let answer = std::mem::replace(&mut self.reply, before);
            let why = answer.as_ref().and_then(|answer| answer["error"].as_str()).map(str::to_owned);
            if let Some(reply) = self.close_reply.take() { let _ = reply.send(answer.unwrap_or_else(|| json!({ "ok": true }))); }
            else if let Some(why) = why.filter(|_| person) { self.command_error(command, &why, window, cx); }
            self.sync(window, cx);
        }
    }

    /// What became of the closes of plans in the layout of a machine.
    pub(super) fn follow_closes(&mut self, machine: Option<&str>, all: Vec<(u64, What, Closed)>, window: &mut Window, cx: &mut Context<Self>) {
        for (id, what, closed) in all {
            let Some(plan) = self.plans.get_mut(&id) else { continue };
            plan.left = plan.left.saturating_sub(1);
            match closed {
                Closed::Written => self.plan_is_done(id),
                Closed::Lost => self.end_plan(id, "it was not written, and nothing ended there"),
                Closed::Overtaken => self.close_again(id, what, machine, window, cx),
            }
        }
    }

    /// One close of it came to nothing. What closes on other machines goes on.
    fn end_plan(&mut self, id: u64, why: &str) {
        if let Some(plan) = self.plans.get_mut(&id) { plan.failed.get_or_insert_with(|| format!("it did not close: {why}")); }
        self.plan_is_done(id);
    }

    /// Questions that nobody answered are forgotten after a while.
    fn forget_old_plans(&mut self) { let (from, waits) = (self.plans_made.saturating_sub(50), self.closes_wait.iter().filter_map(|close| close.args["plan"].as_str()?.parse().ok()).collect::<HashSet<u64>>()); self.plans.retain(|id, plan| *id > from || plan.left > 0 || waits.contains(id)); }

    /// Those whose closes end no agent.
    pub(super) fn plans_that_keep(&self) -> HashSet<u64> { self.plans.iter().filter(|(_, plan)| plan.args["keep_agents"] == true).map(|(id, _)| *id).collect() }

    /// Another window wrote first, or an agent can be there by now. What closes there is worked out again: the same as before closes now, anything else is asked
    /// again, or is an error for a script.
    fn close_again(&mut self, id: u64, what: What, machine: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let there = |id: &str| qualify(id, machine);
        let keep = self.plans[&id].args["keep_agents"] == true;
        let (command, key, target) = match &what {
            What::Workspace(space) => ("space.close", "id", there(space)),
            What::Tab(tab) => ("tab.close", "id", there(tab)),
            What::Pane(pane) => ("pane.close", "pane", self.seen_at(&there(pane)).unwrap_or_else(|| there(pane))),
            What::Detached(_) => return,
        };
        let closes = match &what { What::Workspace(_) => Closes::Parts(vec![target.clone()]), What::Tab(_) => Closes::Tab { id: target.clone(), keep }, _ => Closes::Pane(target.clone()) };
        let is_there = match &what { What::Workspace(_) => self.model.space(&target).is_some(), What::Tab(_) => self.model.tab(&target).is_some(), _ => self.model.tab_of(&target).is_some() };
        // Somebody else closed it, or moved all of it away.
        if !is_there { return self.end_plan(id, "it is not there any more"); }
        // By itself it is a space of its own now, and nobody asked to close that one.
        if let What::Workspace(space) = &what && self.plans[&id].parts.get(&self.sure_address(&target)) != Some(&self.mark_in(machine.unwrap_or(""), space)) {
            if self.plans[&id].asks { self.layout_notice("Not closed", &format!("The part on {} was taken out of the space, or joined with another one, meanwhile. Nothing ended there.", machine.map_or_else(|| "this computer".to_owned(), machines::label)), window, cx); }
            return self.end_plan(id, "it is in another space now");
        }
        let same = self.closing(&closes).is_ok_and(|ends| {
            let plan = &self.plans[&id];
            let as_planned = |(address, now): (&String, &Planned)| plan.programs.get(address).is_some_and(|was| (was.fate, &was.kind, was.pid, &was.name) == (now.fate, &now.kind, now.pid, &now.name));
            self.planned(&ends).iter().all(as_planned) && ends.starts.iter().all(|op| plan.starts.contains(&self.sure_address(op)))
        });
        // One pane of a tab whose agents are kept: an agent in it runs on, in its own tab, and so does one that is not as it
        // was. It is not asked about by itself, as a close of a pane keeps nothing.
        if keep && matches!(what, What::Pane(_)) && let Some(address) = self.terminal_at(&self.at_home(&target)).filter(|address| !same || self.can_be_kept(address)) {
            if self.plans[&id].asks { self.layout_notice(&format!("{} runs on", self.names_of(&address).short), "It is not as it was, or an agent can be in it by now, so it was kept. It has a tab of its own.", window, cx); }
            let plan = self.plans.get_mut(&id).unwrap();
            match plan.answer["runs_on"].as_array_mut() { Some(all) => all.push(address.into()), None => plan.answer["runs_on"] = json!([address]) }
            return self.plan_is_done(id);
        }
        if same {
            let limit: HashSet<String> = { let plan = &self.plans[&id]; plan.programs.iter().filter(|(_, one)| one.fate != Fate::Stays).map(|(address, _)| address.clone()).chain(plan.starts.iter().cloned()).collect() };
            let of: fn(String) -> What = match &what { What::Workspace(_) => What::Workspace, What::Tab(_) => What::Tab, _ => What::Pane };
            let home = if matches!(what, What::Pane(_)) { self.at_home(&target) } else { target };
            self.share_close_of(&home, of, Some(&limit), Some(id));
            if let Some(why) = self.close_refused.take() { self.end_plan(id, &why); }
            return;
        }
        let asks = self.plans[&id].asks;
        self.end_plan(id, "another window changed it meanwhile");
        if !asks { return; }
        let mut args = json!({ key: target, "confirmed": true, "named": [] });
        if keep { args["keep_agents"] = true.into(); }
        self.dispatch(command, &args, true, window, cx);
    }

    /// `space.close`: with an id only that part, with `all` every part of it.
    pub(super) fn close_space(&mut self, args: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let (id, given) = (Self::owned(args, "id"), args["id"].is_null());
        let id = id.or_else(|| self.model.active_space().map(|space| space.id.clone())).ok_or("no space to close")?;
        let space = self.model.space(&id).ok_or_else(|| format!("no space {id:?}"))?;
        let (machine, name) = (space.machine.clone(), self.model.space_name(space, &home()));
        let whole: Vec<String> = self.model.parts(&id).iter().map(|part| part.id.clone()).collect();
        // A key or the palette means the space as it stands there. One on a single machine is all of it.
        let all = args["all"].as_bool().unwrap_or(person && given) || whole.len() == 1;
        let parts = if all { whole.clone() } else { vec![id.clone()] };
        // It says why it can't.
        if !parts.iter().any(|part| self.is_there(on(part))) { self.require_document(machine.as_deref())?; }
        let ends = self.closing(&Closes::Parts(parts.clone()))?;
        if args["confirmed"] != true && !person { return Err("space.close ends its terminals: pass confirmed: true".into()); }
        let tabs: Vec<_> = parts.iter().filter_map(|id| self.model.space(id)).flat_map(|space| &space.tabs).collect();
        let many = |n: usize, one: &str| format!("{n} {one}{}", if n == 1 { "" } else { "s" });
        // A pane of a mod counts as one, too.
        let mods = tabs.iter().flat_map(|tab| tab.root.panes()).filter(|pane| pane.terminal().is_none()).count();
        let mut detail = format!("{name} \u{2014} {}, {}", many(tabs.len(), "tab"), many(ends.own + mods, "terminal"));
        if let Some(also) = ends.also() { detail += &format!(". {also}"); }
        let each = whole.len() > 1 || ends.each(self.is_other(&ends, args));
        let title = match machine.as_deref() {
            _ if !each => "Close space?".to_owned(),
            _ if all => format!("Close {name}?"),
            machine => format!("Close {name} on {}?", machine.map_or_else(|| "this computer".to_owned(), machines::label)),
        };
        let question = json!({ "id": self.sure_address(&id), "all": all, "confirmed": true });
        let Some(agreed) = self.agrees(&title, Some(detail), "space.close", question, args, &ends, (true, each), person, window, cx)? else { return Ok(()) };
        self.close_parts(&parts, &ends, &agreed, person);
        self.closed(&ends, &agreed, args, person, window, cx)
    }

    /// Closes these parts, as far as they can be reached.
    fn close_parts(&mut self, parts: &[String], ends: &Closing, agreed: &Agreed, person: bool) {
        self.end_when_written(ends.own().to_vec(), person);
        for part in parts.iter().filter(|part| self.is_there(on(part))).cloned().collect::<Vec<_>>() { self.close_part(&part, agreed); }
    }

    /// `worktree.remove`: its spaces close, and nothing that belongs to others. None: a layout has to be written first. What it
    /// ends, and where it says what became of it.
    pub(super) fn close_for_worktree(&mut self, parts: &[String], at: &str, args: &Value, person: bool) -> Result<Option<WorktreeClose>, String> {
        let ends = self.closing(&Closes::Parts(parts.to_vec()))?;
        let is_about = |plan: &str| plan.parse().ok().and_then(|plan: u64| self.plans.get(&plan)).is_some_and(|plan| plan.args["worktree"] == at);
        if args["plan"].as_str().is_some_and(|plan| !is_about(plan)) || self.is_other(&ends, args) { return Err("Nothing was removed: it is not what was shown any more.".into()); }
        if parts.iter().any(|part| self.is_busy(on(part).unwrap_or(""))) { return Ok(None); }
        if let Some(plan) = args["plan"].as_str().and_then(|plan| plan.parse().ok()) { self.plans.remove(&plan); }
        if parts.is_empty() { return Ok(Some(WorktreeClose::default())); }
        let plan = self.keep_plan("space.close", json!({ "worktree": at }), &ends, false);
        let agreed = Agreed { plan, limit: Some(ends.all().map(|one| self.sure_address(one)).collect()) };
        let (reply, hears) = std::sync::mpsc::channel();
        self.close_reply = Some(reply);
        self.close_parts(parts, &ends, &agreed, person);
        let answer = self.answer_of(&ends);
        self.start_plan(plan, answer.clone());
        match self.close_refused.take() { Some(why) => Err(why), None => Ok(Some(WorktreeClose { ending: ends.now, hears: Some(hears), answer })) }
    }

    /// What closing these would do, for a dialog of its own: the plan for the answer, and each program in words.
    pub(super) fn closing_told(&mut self, parts: &[String], at: &str) -> Result<Value, String> {
        let ends = self.closing(&Closes::Parts(parts.to_vec()))?;
        let about = self.about(&ends);
        let says: Vec<String> = groups_of(&ends).iter().map(|group| {
            let names = group["programs"].as_array().into_iter().flatten().filter_map(Value::as_str).map(|address| {
                let one = &about[address];
                [Some(one["name"].as_str().unwrap_or(address).to_owned()), one["place"].as_str().map(|place| format!("in {place}")), one["machine"].as_str().map(|machine| format!("on {machine}"))].into_iter().flatten().collect::<Vec<_>>().join(" ")
            }).collect::<Vec<_>>();
            let more = if group["tone"] == "blocked" && !ends.starts.is_empty() { vec![format!("{} just starting", ends.starts.len())] } else { vec![] };
            format!("{}: {}", group["title"].as_str().unwrap_or_default(), names.into_iter().chain(more).collect::<Vec<_>>().join(", "))
        }).collect();
        let named: Vec<String> = ends.all().map(|one| self.sure_address(one)).collect();
        let plan = self.keep_plan("space.close", json!({ "worktree": at }), &ends, false);
        Ok(json!({ "named": named, "plan": plan.to_string(), "says": says }))
    }

    /// `tab.close`.
    pub(super) fn close_tab_command(&mut self, id: &str, args: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        // By the tabs alone: `space_of` finds the space of a pane or container, too.
        let space = self.model.spaces.iter().find(|space| space.tab(id).is_some()).ok_or_else(|| format!("no tab {id:?}"))?;
        let (keep, name) = (args["keep_agents"] == true, self.model.space_name(space, &home()));
        // The last one that a person sees of a space takes all with it that they have of it.
        let last = self.model.tabs_of(&space.id).len() == 1;
        let hosts = !self.from_elsewhere_in(&space.tabs).is_empty();
        if last && !keep && !hosts && self.model.parts(&space.id).len() == 1 && !self.is_seen_elsewhere(space) {
            let mut given = args.clone();
            given["id"] = space.id.as_str().into();
            return self.close_space(&given, person, window, cx);
        }
        let ends = self.closing(&Closes::Tab { id: id.to_owned(), keep })?;
        let mut question = json!({ "id": self.sure_address(id), "confirmed": true });
        let (mut title, mut detail, mut asks) = ("Close tab?", None, last || ends.undone > 0 || !ends.later.is_empty() || !ends.stays.is_empty());
        if keep {
            question["keep_agents"] = true.into();
            // Who keeps the agents knows that the others end, but not that the space goes.
            asks = last && !ends.now.is_empty();
            if asks && !person && args["confirmed"] != true { return Err("the last tab takes its space with it, and what is no agent there ends: pass confirmed: true".into()); }
            title = "Close space?";
            detail = Some(format!("{name} \u{2014} {} {}, its agents keep running", ends.now.len(), if ends.now.len() == 1 { "pane ends" } else { "panes end" }));
        }
        let Some(agreed) = self.agrees(title, detail, "tab.close", question, args, &ends, (asks, last || hosts), person, window, cx)? else { return Ok(()) };
        if keep {
            self.close_tab_and_keep_agents(id, &agreed, person);
        } else {
            let tab = self.model.tab(id).cloned();
            self.model.remove_tab(id);
            self.end_when_written(ends.own().to_vec(), person);
            if let Some(tab) = tab { self.close_tab(&tab, &agreed); }
        }
        self.closed(&ends, &agreed, args, person, window, cx)
    }

    /// `pane.close`, for one that is not alone in its tab.
    pub(super) fn close_pane_command(&mut self, pane: &str, args: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let ends = self.closing(&Closes::Pane(pane.to_owned()))?;
        let asks = ends.undone > 0 || !ends.later.is_empty() || !ends.stays.is_empty();
        let question = json!({ "pane": self.sure_address(pane), "confirmed": true });
        let Some(agreed) = self.agrees("Close pane?", None, "pane.close", question, args, &ends, (asks, false), person, window, cx)? else { return Ok(()) };
        self.model.remove_pane(pane);
        self.end_when_written(ends.own().to_vec(), person);
        self.close_pane(pane, Some(&agreed));
        self.closed(&ends, &agreed, args, person, window, cx)
    }

    /// `terminal.kill`.
    pub(super) fn kill_command(&mut self, terminal: &str, args: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let ends = self.closing(&Closes::Program(terminal.to_owned()))?;
        let asks = ends.undone > 0 || !ends.later.is_empty();
        let question = json!({ "terminal": self.sure_address(terminal), "confirmed": true });
        if let Some(agreed) = self.agrees("End agent?", None, "terminal.kill", question, args, &ends, (asks, false), person, window, cx)? {
            self.plans.remove(&agreed.plan);
            self.kill_tree(terminal, person, cx);
        }
        Ok(())
    }

    /// It is done here, and on its way. A script hears what it could not see, once it is written, and a person what no question said.
    fn closed(&mut self, ends: &Closing, agreed: &Agreed, given: &Value, person: bool, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        if let Some(why) = self.close_refused.take() { self.end_plan(agreed.plan, &why); return Err(why); }
        let answer = self.answer_of(ends);
        self.start_plan(agreed.plan, answer.clone());
        if person { if given["plan"].is_null() { self.tell_runs_on(&ends.stays, window, cx); } } else { self.answer(Ok(answer)); }
        Ok(())
    }

    fn answer_of(&self, ends: &Closing) -> Value {
        let elsewhere: Vec<_> = ends.now.iter().filter(|address| ends.places.contains_key(*address)).collect();
        let mut answer = json!({ "ok": true });
        if !elsewhere.is_empty() { answer["ended_elsewhere"] = json!(elsewhere); }
        if !ends.later.is_empty() { answer["ends_later"] = json!(ends.later); }
        if !ends.stays.is_empty() { answer["runs_on"] = json!(ends.stays); }
        answer
    }

    /// Its closes are on their way. Without any it is done.
    fn start_plan(&mut self, id: u64, answer: Value) {
        let reply = self.close_reply.take();
        let Some(plan) = self.plans.get_mut(&id) else { return };
        (plan.answer, plan.reply) = (answer, reply);
        self.plan_is_done(id);
    }

    /// All closes of it are written, or none is left.
    fn plan_is_done(&mut self, id: u64) {
        if self.plans.get(&id).is_none_or(|plan| plan.left > 0) { return; }
        let plan = self.plans.remove(&id).unwrap();
        if let Some(reply) = plan.reply { let _ = reply.send(plan.failed.map_or(plan.answer, |why| json!({ "error": why }))); }
    }

    /// One more close of this plan waits to be written.
    pub(super) fn plan_goes(&mut self, id: u64) { if let Some(plan) = self.plans.get_mut(&id) { plan.left += 1; } }

    /// What closing took only the place of: its machine is away. For a person who was not asked.
    fn tell_runs_on(&mut self, addresses: &[String], window: &mut Window, cx: &mut Context<Self>) {
        let mut away: std::collections::BTreeMap<Option<&str>, Vec<String>> = Default::default();
        for address in addresses.iter().filter(|address| !self.is_there(on(address))) { away.entry(on(address)).or_default().push(self.names_of(address).short); }
        for (machine, names) in away {
            let machine = machine.map_or_else(|| "This computer".to_owned(), machines::label);
            let what = match names.len() { 1 => format!("{} runs on", names[0]), n => format!("{} and {} more run on", names[0], n - 1) };
            self.layout_notice(&what, &format!("{machine} is away, so nothing could be ended there. {} there when {machine} is back.", if names.len() == 1 { "It has a tab of its own" } else { "They have tabs of their own" }), window, cx);
        }
    }

    /// What a question says of each program, as it was when it asked.
    fn about(&self, ends: &Closing) -> Value {
        let name = |address: &str| if address.starts_with(NAMELESS) { "A program of a machine that is not in your list".to_owned() } else { self.names_of(address).short };
        Value::Object(ends.now.iter().chain(&ends.later).chain(&ends.stays).map(|address| (address.clone(), json!({
            "name": name(address), "program": self.program(address), "status": self.model.status(address),
            "machine": if address.starts_with(NAMELESS) { Some("Elsewhere".to_owned()) } else { on(address).map(machines::label) }, "away": !self.is_there(on(address)), "place": ends.places.get(address),
        }))).collect())
    }

    /// The question before something ends. The answer says which plan it is for. `each`: with the name of each program.
    #[allow(clippy::too_many_arguments)]
    fn ask_what_ends(&mut self, title: String, detail: String, plan: u64, ends: &Closing, each: bool, changed: bool, window: &mut Window, cx: &mut Context<Self>) {
        let (command, mut args) = (self.plans[&plan].command, self.plans[&plan].args.clone());
        (args["named"], args["plan"]) = (json!(ends.all().map(|one| self.sure_address(one)).collect::<Vec<_>>()), plan.to_string().into());
        let mut props = json!({ "title": title, "detail": detail, "command": { "name": command, "args": args }, "changed": changed });
        let mut high = 0;
        if each {
            let groups = groups_of(ends);
            high = 124 + groups.iter().map(|group| 36 + 26 * group["programs"].as_array().map_or(0, Vec::len)).sum::<usize>() + if ends.starts.is_empty() { 0 } else { 26 } + if changed { 32 } else { 0 };
            (props["groups"], props["about"], props["starts"]) = (json!(groups), self.about(ends), ends.starts.len().into());
        }
        let mut spec = json!({ "mod": "confirm", "kind": "dialog", "width": if high > 0 { 520 } else { 380 }, "props": props });
        if high > 0 { spec["height"] = high.min(640).into(); }
        self.open_overlay(mods::new_overlay_id(), spec, window, cx);
    }

    /// The programs of this part end. What it only shows of others is seen in its own tab again, as nothing shows it any more.
    fn close_part(&mut self, part: &str, agreed: &Agreed) {
        // Once its real pane is gone, nothing here says any more where it was seen.
        let views = self.views_of(part);
        self.share_close_of(part, What::Workspace, agreed.limit.as_ref(), Some(agreed.plan));
        if self.close_refused.is_some() { return; }
        for (pane, real) in views { self.hide_view_of(&pane, real); }
    }

    /// Closes a tab with all that a person sees in it, and nothing else: a program that has its real pane there and is seen in
    /// another tab runs on. `tab`: as it was before the window took it away.
    fn close_tab(&mut self, tab: &model::Tab, agreed: &Agreed) {
        let unseen = self.unseen_in(&tab.id);
        let alone: Vec<String> = tab.root.panes().iter().map(|pane| pane.id.clone()).filter(|pane| !unseen.is_empty() || self.is_shown_from_elsewhere(pane)).collect();
        for pane in alone { self.close_pane(&pane, Some(agreed)); }
        self.close_rest(&tab.id, &unseen, agreed);
    }

    /// What is left of a tab, if nothing in it is seen elsewhere. The last pane that went may have taken it along.
    fn close_rest(&mut self, tab: &str, unseen: &[String], agreed: &Agreed) {
        let machine = on(tab);
        let left = self.documents.get(machine.unwrap_or("")).is_some_and(|slot| slot.shared.layout().workspaces.iter().flat_map(|s| &s.tabs).any(|t| t.id == local(tab, machine)));
        if left && unseen.is_empty() { self.share_close_of(tab, What::Tab, agreed.limit.as_ref(), Some(agreed.plan)); }
    }

    /// Closes one pane. A program of another machine ends there first. When that is away, it runs on and only its place here goes.
    fn close_pane(&mut self, pane: &str, agreed: Option<&Agreed>) {
        let (limit, plan) = (agreed.and_then(|agreed| agreed.limit.as_ref()), agreed.map(|agreed| agreed.plan));
        let Some(real) = self.real_of(pane) else { return self.share_close_of(pane, What::Pane, limit, plan) };
        if self.is_there(on(&real.pane)) { self.share_close_of(&real.pane, What::Pane, limit, plan); }
        self.hide_view_of(pane, real);
    }

    /// The tab goes, and what runs in it ends, but for the agents. That is one write: nothing in
    /// between can end one of them.
    fn close_tab_and_keep_agents(&mut self, tab: &str, agreed: &Agreed, person: bool) {
        let (kept, unseen) = (self.agent_panes(tab), self.unseen_in(tab));
        let agents: Vec<_> = kept.iter().filter_map(|p| self.model.address_of(p)).collect();
        // By itself closes what a layout of another machine has, and all of them when something else has its place in this tab.
        let alone: Vec<_> = self.model.tab(tab).into_iter().flat_map(|tab| tab.root.panes()).map(|pane| pane.id.clone())
            .filter(|pane| !kept.contains(pane) && (!unseen.is_empty() || self.is_shown_from_elsewhere(pane))).collect();
        let (mut ends, _) = self.model.remove_tab(tab);
        ends.retain(|t| !agents.contains(t) && self.is_there(on(t)));
        self.end_when_written(ends, person);
        for pane in &kept { self.detach(pane); }
        for pane in &alone { self.close_pane(pane, Some(agreed)); }
        self.close_rest(tab, &unseen, agreed);
    }

    /// The close of a layout, with what may end in it. None: all.
    pub(super) fn close_intent(&self, machine: Option<&str>, what: What, limit: Option<&HashSet<String>>) -> Intent {
        let named = limit.map(|all| {
            let sure = machine.map(|machine| self.sure(machine));
            // It doesn't say which of them are only starting, and the layout knows each by one name only.
            let here: Vec<_> = all.iter().filter(|one| on(one) == sure.as_deref()).map(|one| local(one, sure.as_deref()).to_owned()).collect();
            apollo_layout::Named { programs: here.clone(), starts: here }
        });
        let layout = match &what {
            What::Pane(pane) => self.documents.get(machine.unwrap_or("")).and_then(|slot| slot.shared.without(pane)),
            _ => None,
        };
        Intent::Close { what, layout, named, by: self.writer(), now_ms: self.time(machine) }
    }
}

/// How a program is called that is shown here and that nobody here can name, before the id of its view.
const NAMELESS: &str = "?";

/// A close that waits until the layouts of these machines are written.
pub(super) struct WaitingClose { machines: HashSet<String>, command: &'static str, args: Value, person: bool, reply: Option<std::sync::mpsc::Sender<Value>> }

/// What a worktree's spaces end, and what became of it once it is written.
#[derive(Default)]
pub(super) struct WorktreeClose { pub ending: Vec<String>, pub hears: Option<std::sync::mpsc::Receiver<Value>>, pub answer: Value }

/// What a question says of each program.
pub(super) fn groups_of(ends: &Closing) -> Vec<Value> {
    let mut away: Vec<_> = ends.later.iter().filter_map(|t| on(t)).map(machines::label).collect();
    away.sort();
    away.dedup();
    let group = |any: bool, title: String, tone: &str, all: &[String]| any.then(|| json!({ "title": title, "tone": tone, "programs": all }));
    [
        group(!ends.now.is_empty() || !ends.starts.is_empty(), "These end now".into(), "blocked", &ends.now),
        group(!ends.later.is_empty(), format!("These end when {} is back: their starter closes", away.join(" and ")), "working", &ends.later),
        group(!ends.stays.is_empty(), "These run on".into(), "foreground", &ends.stays),
    ].into_iter().flatten().collect()
}
