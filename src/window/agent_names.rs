//! What a person calls an agent, and which agents there are. Each machine's core keeps the names in a
//! document (names.rs), so one name means one agent there, in every window and in Apollo TUI. A name
//! shows while the kind of agent runs that it was given to, and is back when that one is.
use super::*;
use crate::{names, programs::same_agent};
use apollo_agents::names::{KIND_LABEL, NAME_LABEL, valid_name};

type Record = serde_json::Map<String, Value>;

/// After this long what core lists has every label that was written from here.
const SETTLED: Duration = Duration::from_secs(3);

/// The agent that core found in front, with its process. None: it knows none there, or it is an older core and can't
/// say; then the app's own table of programs does, which has more kinds.
fn found(record: &Record) -> Option<&Value> {
    let agent = record.get("agent").filter(|agent| agent["kind"].is_string())?;
    let front = record.get("foreground").map(|front| &front["pid"]).filter(|pid| pid.is_u64())?;
    // Never one from before. Windows has no groups; there core's word is all there is.
    let its = agent["pid"] == *front || agent["group"].is_null() || agent["group"] == *front;
    (its && !stopped(record)).then_some(agent)
}

/// With Ctrl+Z: the shell is in front, whatever is listed.
fn stopped(record: &Record) -> bool { record.get("suspended") == Some(&Value::Bool(true)) }

/// The kind of it.
pub(super) fn found_kind(record: &Record) -> Option<&str> { found(record)?["kind"].as_str() }

/// An agent runs in a terminal now: it reports how it is going, or it is one core or Apollo knows.
fn runs(record: &Record) -> bool {
    record.get("status").is_some_and(Value::is_string) || runs_known(record)
}

pub(super) fn runs_known(record: &Record) -> bool { !stopped(record) && (found(record).is_some() || crate::programs::runs_agent(&foreground(record))) }

/// What runs in front there. Never what the terminal was started with: that may have ended.
fn foreground(record: &Record) -> Vec<String> {
    let argv = record.get("foreground").and_then(|f| f["argv"].as_array());
    argv.into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)).collect()
}

/// The kind of agent that runs in a terminal now, or None: none does, or nothing tells which.
fn kind(record: &Record) -> Option<String> {
    let app = record.get("report").and_then(|r| r["app"].as_str()).or_else(|| found_kind(record));
    runs(record).then(|| crate::programs::agent_kind(app, &foreground(record)))?
}

fn label<'a>(record: &'a Record, name: &str) -> Option<&'a str> {
    record.get("labels")?.get(name)?.as_str().filter(|v| !v.is_empty())
}

/// The name on the labels of a terminal, for as long as the names of its machine aren't read.
fn labeled(record: &Record) -> Option<&str> {
    // Another program can write the label too: what nobody could type is no name.
    let name = label(record, NAME_LABEL).map(str::trim).filter(|name| valid_name(name).is_ok())?;
    same_agent(label(record, KIND_LABEL)?, &kind(record)?).then_some(name)
}

/// Whether a text looks like the address of a terminal (`t7`, `t2b`, `box/t7`), as core writes them.
fn is_address(said: &str) -> bool {
    let id = said.split_once('/').map_or(said, |(_, id)| id);
    id.strip_prefix('t').is_some_and(|n| n.starts_with(|c| matches!(c, '1'..='9')) && n.bytes().all(|b| b"0123456789bcdfghjkmnpqrstvwxyz".contains(&b)))
}

/// The machine of an address, empty for this one, and the terminal as its core calls it.
fn apart(address: &str) -> (&str, &str) { address.split_once('/').unwrap_or(("", address)) }

fn problem(e: &anyhow::Error) -> String {
    // Without a clear no from core, what was asked may have been done all the same.
    let unsure = matches!(crate::apc::error_kind(e), Some("unavailable")) || e.is::<logs::Known>();
    format!("{e:#}{}", if unsure { ". It may have been saved all the same" } else { "" })
}

/// The terminal that is in front, and its pane unless it is shown over the tab or in an agent block.
/// A pane with a mod has no terminal.
#[derive(Clone, PartialEq)]
pub(super) struct ShownView { terminal: Option<String>, pane: Option<String> }

impl ShownView {
    pub(super) fn is(&self, terminal: &str) -> bool { self.terminal.as_deref() == Some(terminal) }
}

/// An agent without a pane, the agent it stands below in a list, and how many agents are above it there.
pub(super) struct Child { pub(super) address: String, pub(super) starter: String, pub(super) depth: usize }

/// When what was in front went by itself, and what is in front since then.
pub(super) struct LeftView { at: Instant, pane: Option<String>, front: Option<ShownView> }

/// The form that the id of a core has. A machine can be called like one that is gone.
pub(super) fn is_core_id(machine: &str) -> bool { machine.len() == 32 && machine.bytes().all(|b| b.is_ascii_hexdigit()) }

impl AppWindow {
    /// The agent a command is about: the one it names, else the one shown.
    pub(super) fn agent_arg(&self, args: &Value, window: &Window, cx: &App) -> Option<String> {
        Self::owned(args, "terminal").or_else(|| self.over_tab()?.1).or_else(|| self.shown_child()).or_else(|| self.focused_terminal(window, cx).map(|t| t.address.clone()))
            .or_else(|| self.model.address_of(&self.model.focused_pane()?))
    }

    fn record(&self, terminal: &str) -> Option<&Record> {
        self.live.get(terminal)?.as_object()
    }

    pub(super) fn agent_name(&self, terminal: &str) -> Option<&str> {
        self.live.get(terminal)?["agent_name"].as_str()
    }

    pub(super) fn agent_kind(&self, terminal: &str) -> Option<String> {
        kind(self.record(terminal)?)
    }

    /// Whether an agent runs in a terminal now, or why there is none to name.
    pub(super) fn agent_runs(&self, terminal: Option<&str>) -> Result<(), String> {
        match terminal.and_then(|t| Some((t, self.record(t)?))) {
            None => Err("no agent to rename".into()),
            Some((terminal, record)) if !runs(record) => Err(format!("no agent runs in {terminal} now")),
            _ => Ok(()),
        }
    }

    /// The terminal a pane shows now: a swapped-in one, else its own.
    pub(super) fn terminal_in(&self, pane: &str) -> Option<String> {
        self.swapped.get(pane).cloned().or_else(|| self.model.address_of(pane))
    }

    /// The agent a pane shows now, for what is named in its header.
    pub(super) fn agent_in(&self, pane: &str) -> Option<String> {
        self.terminal_in(pane).filter(|t| self.record(t).is_some_and(runs))
    }

    /// What a tab without a name of its own is called: the agent in its focused pane. A named agent
    /// in another split doesn't lend its name to it.
    pub(super) fn tab_agent_name(&self, tab: &model::Tab) -> Option<&str> {
        let terminal = self.terminal_in(&tab.focused_pane()?)?;
        self.agent_name(&terminal).filter(|_| tab.name.is_empty() || tab.automatic)
    }

    /// The name of the agent that runs in a terminal now, from a record as `terminals()` lists it.
    pub(super) fn given_name(&self, address: &str, record: &Record) -> Option<String> {
        let (machine, terminal) = apart(address);
        let Some(slot) = self.names.get(machine).filter(|slot| slot.known) else { return labeled(record).map(str::to_owned) };
        slot.names.shown(terminal, kind(record).as_deref(), self.conversation(address, record), self.time(Some(machine))).map(str::to_owned)
    }

    /// What the hook of the agent in front said that it has open. What it said for another one says nothing.
    pub(super) fn conversation<'a>(&'a self, address: &str, record: &'a Record) -> Option<&'a str> {
        use apollo_agents::resume::{CONVERSATION_LABEL, PID_LABEL};
        let front = record.get("foreground")?["pid"].as_u64()?;
        if let Some(id) = found(record).and_then(|agent| agent["conversation"].as_str()) { return Some(id); }
        // Below npm's launcher the hook names another process: the pass that looks at them knows.
        if let Some((_, id)) = self.conversations.get(address).filter(|(pid, _)| u64::from(*pid) == front) { return Some(id); }
        if label(record, PID_LABEL)?.parse() != Ok(front) { return None; }
        label(record, CONVERSATION_LABEL)?.split_once('/').map(|(_, id)| id)
    }

    /// The names of this machine say something else now, or who runs there does.
    fn names_changed(&mut self, cx: &mut Context<Self>) {
        let given: HashMap<_, _> = self.live.iter().filter_map(|(a, r)| Some((a.clone(), self.given_name(a, r.as_object()?)))).collect();
        let mut changed = false;
        for (address, name) in &given {
            let name = json!(name);
            if self.live[address]["agent_name"] != name {
                self.live.get_mut(address).unwrap()["agent_name"] = name;
                changed = true;
            }
        }
        if !changed { return; }
        logs::know(&self.live);
        mods::publish_agent_names(&given.into_iter().map(|(address, name)| { let names = json!(self.names_of(&address)); (address, (name, names)) }).collect());
        self.publish(cx);
        self.refresh_snapshot_mods(cx);
        cx.notify();
    }

    /// Those of a machine that a name can belong to, the oldest first. What core doesn't know at the
    /// moment changes no name: one that is lost has its agent back in a moment.
    fn agents_on(&self, machine: &str) -> Vec<names::Agent> {
        let slot = &self.names[machine];
        let mut all: Vec<_> = self.live.iter().filter(|(address, _)| apart(address).0 == machine).filter_map(|(address, record)| {
            let (started, record) = (record["created_ms"].as_u64(), record.as_object()?);
            record.get("foreground").filter(|f| f["argv"].is_array())?;
            let (terminal, kind) = (apart(address).1, kind(record));
            let label = slot.label_of(terminal, (label(record, NAME_LABEL), label(record, KIND_LABEL)), kind.as_deref()).map(str::to_owned);
            Some((started, names::Agent { terminal: terminal.to_owned(), kind, session: self.conversation(address, record).map(str::to_owned), label }))
        }).collect();
        all.sort_by(|a, b| (a.0, &a.1.terminal).cmp(&(b.0, &b.1.terminal)));
        all.into_iter().map(|(_, agent)| agent).collect()
    }

    /// Reads the names that somebody else changed, hides those of agents that ended and gives them
    /// back, takes over what another client put on a label, and lets the labels follow.
    pub(super) fn tend_names(&mut self, cx: &mut Context<Self>) {
        if self.draining || !self.listed_once { return; }
        let now = cx.background_executor().now();
        self.names.retain(|machine, _| self.documents.get(machine).is_some_and(|slot| slot.connected && !slot.unlisted));
        let machines: Vec<_> = self.documents.iter().filter(|(_, slot)| slot.connected && !slot.unlisted).map(|(machine, _)| machine.clone()).collect();
        for machine in machines {
            let slot = self.names.entry(machine.clone()).or_default();
            slot.labeled.retain(|_, asked| asked.busy || now - asked.at < SETTLED);
            if slot.rests() { continue; }
            if !slot.known || slot.news > slot.version {
                self.names_work(machine, cx, move |core, machine| names::read(core, machine).map(|(names, version)| (names, version, HashSet::new())));
                continue;
            }
            let (agents, now_ms) = (self.agents_on(&machine), self.time(Some(&machine)));
            let slot = &self.names[&machine];
            let mut next = slot.names.clone();
            names::tidy(&mut next, &agents, now_ms);
            let layout = self.documents[&machine].shared.layout();
            let strangers = slot.strangers(|t| self.live.contains_key(&crate::mirror::qualify(t, (!machine.is_empty()).then_some(&machine))) || layout.remembers(t));
            if next != slot.names || !strangers.is_empty() {
                let known = (slot.names.clone(), slot.version);
                self.names_work(machine, cx, move |core, machine| {
                    // A list that came late must not cost anybody a name.
                    let there = if strangers.is_empty() { HashSet::new() } else { names::still_there(core, machine, &strangers).unwrap_or_else(|| strangers.iter().cloned().collect()) };
                    let gone = |terminal: &str| strangers.iter().any(|t| t == terminal) && !there.contains(terminal);
                    names::change(core, machine, Some(known), |names| {
                        names::tidy(names, &agents, now_ms);
                        names.drop_terminals(|terminal| !gone(terminal));
                        Ok(())
                    }).map(|(names, version)| (names, version, there))
                });
                continue;
            }
            self.label_names(&machine, cx);
        }
    }

    fn names_work(&mut self, machine: String, cx: &mut Context<Self>, work: impl FnOnce(&Core, &str) -> anyhow::Result<(apollo_agents::names::Names, u64, HashSet<String>)> + Send + 'static) {
        let (core, generation) = (self.core.clone(), self.core_generation);
        self.names.entry(machine.clone()).or_default().busy = true;
        let what = format!("names {machine}");
        cx.spawn(async move |this, cx| {
            let at = machine.clone();
            let done = cx.background_executor().spawn(async move { work(&core, &at) }).await;
            let _ = this.update(cx, |this, cx| {
                let Some(slot) = this.names.get_mut(&machine).filter(|_| generation == this.core_generation) else { return };
                slot.busy = false;
                match done {
                    Ok((names, version, there)) => {
                        logs::ended(&what);
                        slot.there.extend(there);
                        slot.take(names, version);
                        this.names_changed(cx);
                        this.tend_names(cx);
                    }
                    Err(e) => {
                        slot.failed = Some(Instant::now());
                        logs::failing(&what, logs::Level::Error, format_args!("the names of agents on {} cannot be read or saved: {}", logs::machine(&machine), logs::why(e.as_ref())));
                    }
                }
            });
        }).detach();
    }

    fn label_names(&mut self, machine: &str, cx: &mut Context<Self>) {
        let on = (!machine.is_empty()).then_some(machine);
        let now = cx.background_executor().now();
        let mut wanted = Vec::new();
        for (address, record) in self.live.iter().filter(|(address, _)| apart(address).0 == machine) {
            let slot = self.names.get_mut(machine).unwrap();
            let terminal = crate::mirror::local(address, on);
            let asked = slot.labeled.get(terminal);
            if asked.is_some_and(|asked| asked.busy) { continue; }
            if let Some(labels) = slot.names.labels(terminal, &names::labels(record)).filter(|labels| asked.is_none_or(|asked| asked.labels != *labels)) {
                slot.labeled.insert(terminal.to_owned(), names::Asked { labels: labels.clone(), at: now, busy: true });
                wanted.push((address.clone(), labels));
            }
        }
        if wanted.is_empty() { return; }
        let (core, machine) = (self.core.clone(), machine.to_owned());
        cx.spawn(async move |this, cx| {
            let done = cx.background_executor().spawn(async move {
                wanted.into_iter().map(|(address, labels)| (names::label(&core, &address, &labels), address)).collect::<Vec<_>>()
            }).await;
            let failed: Vec<_> = done.iter().filter(|(ok, _)| !ok).map(|(_, address)| address.clone()).collect();
            let _ = this.update(cx, |this, cx| {
                let now = cx.background_executor().now();
                let Some(slot) = this.names.get_mut(&machine) else { return };
                for (ok, address) in &done {
                    if let Some(asked) = slot.labeled.get_mut(apart(address).1) { (asked.busy, asked.at) = (!ok, now); }
                }
                // The names may be others by now.
                this.tend_names(cx);
            });
            if failed.is_empty() { return; }
            // Again, but not at once.
            cx.background_executor().timer(Duration::from_secs(5)).await;
            let _ = this.update(cx, |this, _| if let Some(slot) = this.names.get_mut(&machine) {
                for address in failed { slot.labeled.remove(apart(&address).1); }
            });
        }).detach();
    }

    /// The terminal that a command names: by its address, else by the name of its agent. With a machine
    /// before the slash it is one there and no other; what two agents fit is refused, as it may end one.
    /// The address of a terminal that is gone is nobody's name.
    pub(super) fn terminal_called(&self, said: &str) -> Result<Option<String>, String> {
        // A notice keeps the id of its machine: that one can be called something else by the click, and another one so.
        if shared::on(said).is_some_and(|machine| self.machine_names.contains_key(machine)) { return Ok(self.named_address(said)); }
        if self.live.contains_key(said) || is_address(said) { return Ok(None); }
        let (machine, name) = said.split_once('/').filter(|(machine, _)| self.documents.contains_key(*machine)).map_or((None, said), |(machine, name)| (Some(machine), name));
        let mut found: Vec<_> = self.live.iter().filter(|(address, record)| {
            record["agent_name"] == name && machine.is_none_or(|machine| machine == apart(address).0)
        }).map(|(address, _)| address.clone()).collect();
        found.sort();
        match &found[..] {
            [] => Ok(None),
            [one] => Ok(Some(one.clone())),
            _ => Err(format!("{said:?} is an agent on more than one machine: {}", found.join(", "))),
        }
    }

    /// Names an agent in apollo-core, and answers once it is saved there.
    pub(super) fn rename_agent(&mut self, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |message: &str| json!({ "error": message });
        let Some(address) = self.agent_arg(args, window, cx).filter(|t| self.live.contains_key(t)) else { return error("no agent to rename") };
        let Some(name) = Self::arg(args, "name").map(|name| name.trim().to_owned()) else { return error("agent.rename needs name (empty: its own title)") };
        if !name.is_empty() && let Err(why) = valid_name(&name) { return error(why); }
        // No command would find the agent by it.
        if is_address(&name) { return error(names::TAKEN); }
        let (machine, terminal) = apart(&address);
        let (machine, terminal) = (machine.to_owned(), terminal.to_owned());
        let slot = self.names.get(&machine).filter(|slot| slot.known);
        let kind = self.agent_kind(&address);
        if let Some(asked) = Self::arg(args, "kind") {
            if kind.as_ref().is_some_and(|kind| !same_agent(kind, asked)) { return error("another agent runs there now"); }
            // Whoever runs: the name that is kept there can be of one that came in between.
            let kept = slot.and_then(|slot| slot.names.live.values().find(|live| live.terminal == terminal).map(|live| &live.kind).or_else(|| slot.names.dormant.get(&terminal).map(|d| &d.kind)));
            if name.is_empty() && kept.is_some_and(|kind| !same_agent(kind, asked)) { return error("the name there is another agent's now"); }
        }
        // Taking a name away works at any time, also while it isn't shown.
        if !name.is_empty() {
            if let Err(why) = self.agent_runs(Some(&address)) { return error(&why); }
            if kind.is_none() { return error(concat!(crate::brand::name!(), " can't tell which agent this is yet")); }
        }
        let live: HashSet<String> = self.live.keys().filter(|a| apart(a).0 == machine).map(|a| apart(a).1.to_owned()).collect();
        let owner = slot.and_then(|slot| slot.names.live.get(&name)).map(|live| &live.terminal);
        if owner.is_some_and(|owner| *owner != terminal && live.contains(owner)) { return error(names::TAKEN); }
        // One at a time, or an earlier name could be the one that stays.
        if !self.renaming.insert(address.clone()) { return error("still saving the last name"); }
        let known = slot.map(|slot| (slot.names.clone(), slot.version));
        let record = self.live[&address].as_object();
        let agent = names::Agent {
            terminal: terminal.clone(), kind, session: record.and_then(|r| self.conversation(&address, r)).map(str::to_owned),
            label: record.and_then(|r| { let listed = label(r, NAME_LABEL); slot.map_or(listed, |slot| slot.label(&terminal, listed)) }).map(str::to_owned),
        };
        let (core, reply, generation) = (self.core.clone(), reply.take(), self.core_generation);
        cx.spawn_in(window, async move |this, cx| {
            let (on, who) = (machine.clone(), logs::terminal(&address));
            let saved = cx.background_executor().spawn(async move {
                names::change(&core, &on, known, |names| {
                    if name.is_empty() {
                        names.clear(&terminal, agent.label.as_deref());
                    } else if names::is_taken(&core, &on, names, &name, &terminal, &live) {
                        anyhow::bail!(names::TAKEN);
                    } else {
                        names.give(&name, agent.running(), None);
                    }
                    Ok(())
                }).map_err(|e| {
                    if e.to_string() != names::TAKEN { logs::error!("cannot save the name of the agent in {who}: {}", logs::why(e.as_ref())); }
                    problem(&e)
                })
            }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.renaming.remove(&address);
                match &saved {
                    Ok((names, version)) if generation == this.core_generation => {
                        this.names.entry(machine).or_default().take(names.clone(), *version);
                        this.names_changed(cx);
                        this.tend_names(cx);
                    }
                    Err(why) if reply.is_none() && !this.draining => this.error_notice("Couldn't name the agent", why, window, cx),
                    _ => {}
                }
            });
            if let Some(reply) = reply { let _ = reply.send(saved.map_or_else(|error| json!({ "error": error }), |_| json!({ "ok": true }))); }
        }).detach();
        json!({ "ok": true })
    }

    /// The agents an agent started, and those they started, that have no pane of their own, each after
    /// the agent that started it. What else it started (a server, a test) is no agent.
    pub(super) fn child_agents(&self, root: &str) -> Vec<Child> {
        let (mut found, mut seen, mut next) = (Vec::new(), HashSet::new(), vec![(root.to_owned(), root.to_owned(), 1)]);
        // What a program that is no agent started stands below the agent that started the program.
        while let Some((at, mut starter, mut depth)) = next.pop() {
            if !seen.insert(at.clone()) { continue; }
            if at != root && self.model.status(&at).is_some() {
                // One with a pane is in the list by itself, and those it started after it.
                if self.model.pane_of(&at).is_some() { continue; }
                found.push(Child { address: at.clone(), starter, depth });
                (starter, depth) = (at.clone(), depth + 1);
            }
            let mut started: Vec<_> = self.live.iter().filter(|(_, r)| r["parent"] == at.as_str() && r["state"] == "live").map(|(a, r)| (r["created_ms"].as_u64(), a.clone())).collect();
            started.sort();
            next.extend(started.into_iter().rev().map(|(_, a)| (a, starter.clone(), depth)));
        }
        found
    }

    /// An agent as `agents()` lists it, in the space it belongs to; what its pane adds is empty.
    pub(super) fn agent_json(&self, address: &str, space: &model::Space, home: &str) -> Value {
        let (agent, record) = (self.model.agents.get(address), self.live.get(address));
        // A child reports to its starter: that it is done is no news for the person.
        let status = self.model.status(address).map(|s| if s == "done" { "idle" } else { s });
        json!({
            "address": address, "pane": "", "space": space.id, "space_name": self.model.space_name(space, home),
            "tab": "", "tab_index": 0, "tab_name": "", "pane_name": null, "agent_name": self.agent_name(address), "names": self.names_of(address),
            "status": status, "app": agent.and_then(|a| a.app.clone()), "program": self.program(address),
            "title": record.and_then(|r| r["title"].as_str()).unwrap_or_default(),
            "seq": agent.map_or(0, |a| a.seq), "since": record.and_then(crate::apc::agent_since),
            "pinned": record.and_then(|r| r.pointer("/labels/apollo.pinned")).and_then(Value::as_str).is_some_and(|v| !v.is_empty()),
            "focused": false, "background": false, "starter": null, "depth": 0,
        })
    }

    /// The agent without a pane that is shown now: over the tab, or in an agent block.
    pub(super) fn shown_child(&self) -> Option<String> {
        let shown = if self.shows_agent() { self.shown_agent() } else {
            let peek = self.overlays.iter().find(|o| o.id == PEEK).and_then(|o| o.layout.as_ref());
            peek.and_then(|l| l.terminals().first().and_then(|n| n.terminal().map(str::to_owned)))
        };
        shown.filter(|a| self.model.pane_of(a).is_none() && self.model.status(a).is_some())
    }

    /// The view of a terminal over the tab that is in front, by the id of its overlay, and that
    /// terminal. Of two it is the one that opened last.
    pub(super) fn over_tab(&self) -> Option<(&str, Option<String>)> {
        let over = self.shown_overlays().rev().find(|o| o.id == PEEK || o.id == shell_run::POPUP)?;
        Some((&over.id, over.layout.as_ref().and_then(|l| l.terminals().first()?.terminal().map(str::to_owned))))
    }

    /// What this pane shows; without one, what is in front: over the tab, in an agent block or a block
    /// of the layout, or in the focused pane.
    pub(super) fn shown_view(&self, pane: Option<&str>) -> Option<ShownView> {
        if pane.is_none() {
            let over = self.over_tab().and_then(|(_, terminal)| terminal);
            if over.is_some() { return Some(ShownView { terminal: over, pane: None }); }
            if self.shows_agent() && let Some(agent) = self.shown_agent() { return Some(ShownView { pane: self.model.pane_of(&agent), terminal: Some(agent) }); }
            if let Some(block) = terminal_block(self.shown_chrome(), self.focused_pane.as_deref()) { return Some(ShownView { terminal: block.terminal().map(str::to_owned), pane: Some(block.id.clone()) }); }
        }
        let pane = pane.map(str::to_owned).or_else(|| self.model.focused_pane()).filter(|p| self.model.tab_of(p).is_some())?;
        Some(ShownView { terminal: self.terminal_in(&pane), pane: Some(pane) })
    }

    /// Notes that what was in front went by itself: its terminal ended or its pane was closed elsewhere,
    /// and not because the person ended it.
    pub(super) fn note_left(&mut self, was: Option<ShownView>, cx: &App) {
        let front = self.shown_view(None);
        let Some(was) = was.filter(|v| match &v.terminal {
            Some(terminal) => !self.person_ended.contains(terminal) && !front.as_ref().is_some_and(|now| now.is(terminal)),
            None => front.as_ref() != Some(v),
        }) else { return };
        self.left_view = Some(LeftView { at: cx.background_executor().now(), pane: was.pane, front });
    }

    /// The menu bar opens: its commands are about what is in front now.
    pub(super) fn menu_bar_opened(&mut self) { self.bar_view = self.shown_view(None); }

    /// Whether what a close was for is gone, so that it must not close what is there instead: what
    /// was in front went by itself less than a second ago, or since the menu with this command opened.
    /// `pane`: the one a click names.
    pub(super) fn close_is_late(&self, pane: Option<&str>, person: bool, cx: &App) -> bool {
        let about = |of: &Option<String>| pane.is_none() || of.is_none() || of.as_deref() == pane;
        self.menu_view.as_ref().or(self.bar_view.as_ref()).is_some_and(|v| person && about(&v.pane) && self.shown_view(pane.and(v.pane.as_deref())).as_ref() != Some(v))
            || self.left_view.as_ref().is_some_and(|v| (about(&v.pane) || about(&v.front.as_ref().and_then(|f| f.pane.clone())))
                && cx.background_executor().now() - v.at < Duration::from_secs(1) && self.shown_view(None) == v.front)
    }

    /// Whether another terminal is in front than when the menu or the palette opened that a command comes from.
    pub(super) fn menu_is_late(&self) -> bool { self.menu_view.as_ref().is_some_and(|v| self.shown_view(v.pane.as_deref()).as_ref() != Some(v)) }

    /// Closes the view of another terminal in a pane or an agent block, and ends nothing: what is
    /// there without it is back. False: there is none in this pane (default: the focused one).
    pub(super) fn close_shown_view(&mut self, pane: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // What is shown counts, not whether an agent runs there now: one stopped with Ctrl+Z is still in front.
        let here = |a: &str| self.live.contains_key(a) && (self.model.pane_of(a).is_some() || self.model.status(a).is_some());
        if pane.is_none() && self.shows_agent() && let Some(child) = self.shown_agent().filter(|a| self.model.pane_of(a).is_none()) {
            self.agent = self.live.get(&child).and_then(|r| r["parent"].as_str()).filter(|a| here(a)).map(str::to_owned);
        } else if !pane.map(str::to_owned).or_else(|| self.model.focused_pane()).is_some_and(|p| self.swapped.remove(&p).is_some()) {
            return false;
        }
        self.focused_pane = None;
        self.sync(window, cx);
        true
    }

    /// Every terminal with the name of its agent, null without one, for `apollo-app status`.
    pub(super) fn names_json(&self) -> Value {
        let mut all: Vec<_> = self.live.keys().collect();
        all.sort();
        all.into_iter().map(|t| json!({ "terminal": t, "agent_name": self.agent_name(t) })).collect()
    }

    /// A click beside the view of an agent without a pane closes it. On the card of an agent one click
    /// goes on to that one; nothing else gets it.
    pub(super) fn leave_child(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(PEEK, window, cx);
        // As the shipped lists name their cards. The one that was pressed: the list may have changed since.
        let card = apollo_shell::under_press(at).iter().find_map(|id| {
            let agent = id.strip_prefix("agent-").or_else(|| id.strip_prefix("ag-"))?;
            self.live.get(agent).and(self.model.status(agent)).map(|_| agent.to_owned())
        });
        if let Some(agent) = card { self.run("agent.focus", json!({ "terminal": agent }), window, cx); }
    }

    /// Goes to an agent: to its pane, or over the tab when it has none.
    pub(super) fn switch_to_agent(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.pane_of(address).is_none() && !self.shows_agent() { return self.peek_terminal(address, window, cx); }
        self.close_overlay(PEEK, window, cx);
        self.focus_agent(address);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::std::prelude::v1::test] // gpui has a `test` of its own
    fn until_the_names_are_read_the_labels_say_them() {
        let shown = |name: &str, of: &str, argv: &[&str]| {
            let record = json!({"labels": {(NAME_LABEL): name, (KIND_LABEL): of}, "foreground": {"argv": argv}});
            labeled(record.as_object().unwrap()).map(str::to_owned)
        };
        assert_eq!(shown(" Fix Login ", "claude", &["claude"]).as_deref(), Some("Fix Login"));
        // The words of both tables for one agent.
        for of in ["agy", "antigravity"] { assert_eq!(shown("Port", of, &["agy"]).as_deref(), Some("Port")); }
        for (name, of, argv) in [("Fix Login", "claude", "codex"), ("Fix Login", "claude", "zsh"), ("Fix Login", "", "claude"), ("Fix\nLogin", "claude", "claude"), ("Fix \u{1b}[31mLogin", "claude", "claude"), (&"é".repeat(513), "claude", "claude"), ("  ", "claude", "claude")] {
            assert_eq!(shown(name, of, &[argv]), None, "{name:?} {of} {argv}");
        }
    }

    #[::std::prelude::v1::test]
    fn a_machine_that_answers_after_seven_seconds_has_saved_the_name() {
        let core = crate::apc::with_test_rpc(|_| { std::thread::sleep(Duration::from_secs(7)); Some(Ok(json!({"version": 2}))) });
        let (names, version) = names::change(&core, "vps", Some(Default::default()), |names| { names.clear("t1", Some("x")); Ok(()) }).unwrap();
        assert_eq!((names.cleared["t1"].as_str(), version), ("x", 2));
    }
}
