//! Reads and writes the layout of each machine, in that machine's core: one request at a time.
//! What programs that died left half done is finished here too (`repair`).
use crate::{
    apc::{self, Core},
    hooks,
    model::now_ms,
    shared::Shared,
};
use apollo_agents::{Conversation, processes::{Owner, Processes}, resume::{self, CONVERSATION_LABEL, PID_LABEL, RESUME_LABEL}};
use apollo_layout::{Labels, Layout, LiveTerminal, Seen, Writer, gone, label_changes, missing_labels, sent_back_labels};
use serde_json::{Value, json};
use std::{collections::{BTreeMap, HashMap, HashSet}, sync::mpsc, time::{Duration, Instant}};

/// The clock of the core that has a layout, by its last answer: every time in the layout is by that.
#[derive(Clone, Default)]
pub struct Clock(std::sync::Arc<std::sync::atomic::AtomicI64>);

impl Clock {
    fn heard(&self, answer: &Value) {
        if let Some(there) = answer["now_ms"].as_u64() { self.0.store(there as i64 - now_ms() as i64, std::sync::atomic::Ordering::Relaxed); }
    }

    pub fn now_ms(&self) -> u64 { now_ms().saturating_add_signed(self.0.load(std::sync::atomic::Ordering::Relaxed)) }
}

pub struct Tried {
    times: u32,
    /// When it is tried again. None: core says that it can't work.
    again: Option<Instant>,
}

#[derive(Default)]
pub struct Slot {
    pub shared: Shared,
    pub clock: Clock,
    /// It was read once, so what the window shows of the machine is its own.
    pub known: bool,
    /// What the window shows of it until then: what was there before the app started.
    pub seen: Option<Layout>,
    /// A test put it together (`seed_layouts`).
    #[cfg(test)]
    pub seeded: bool,
    pub available: bool,
    pub read_attempted: bool,
    pub connected: bool,
    /// When it connected or, while it is not, when that ended.
    pub connected_since: Option<u64>,
    pub pending: Option<mpsc::Receiver<Outcome>>,
    /// Which request `pending` answers: its machine can get another name meanwhile.
    pub request: u64,
    pub dirty: bool,
    /// The newest version that the core told of.
    pub news: u64,
    pub blocked: bool,
    /// The core did not know it by its name: nothing is sent until a listing says what it is
    /// called, since another machine can have that name by then.
    pub unlisted: bool,
    pub error: Option<String>,
    pub notified_error: Option<String>,
    /// When it was last written, and whether somebody waits to write what a drag changed since.
    pub wrote: Option<Instant>,
    pub waits: bool,
    /// A repair runs, and when the last one ended.
    pub mending: bool,
    pub mended: Option<Instant>,
    /// Programs that a repair could not start again.
    pub tried: HashMap<String, Tried>,
    /// Its machine can't be reached: what to tell the person over its terminals.
    pub away: Option<String>,
}

/// What a machine in this state (`apc machine ls`) means for the terminals shown from it.
pub fn away(state: &str, why: Option<&str>, reason: Option<&str>) -> Option<String> {
    match state {
        "connected" => None,
        "connecting" => Some("Connecting to it.".into()),
        "needs_update" | "needs_login" => reason.map(str::to_owned),
        // It never comes back by itself: another core has that place now.
        _ if why.is_some_and(|why| why.starts_with("a different core answers there")) => Some("It was rebuilt or replaced. Connect to the new one in the sidebar.".into()),
        _ => Some("Trying again by itself. Agents there keep running if it is on.".into()),
    }
}

impl Slot {
    pub fn layout(&self) -> &'static str {
        if self.available { "ready" }
        else if self.connected && !self.read_attempted { "loading" }
        else { "unavailable" }
    }

    /// This version is what the window shows. After a new connection it can be another core's.
    pub fn has(&self, version: u64) -> bool {
        #[cfg(test)]
        if self.seeded && self.shared.version == version { return true; }
        self.available && self.known && self.shared.version == version
    }

    /// The programs that are not to be started again now. What was wrong with one that `runs` is over.
    pub fn resting(&mut self, runs: impl Fn(&str) -> bool) -> HashSet<String> {
        self.tried.retain(|terminal, _| !runs(terminal));
        self.tried.iter().filter(|(_, tried)| tried.again.is_none_or(|at| Instant::now() < at)).map(|(terminal, _)| terminal.clone()).collect()
    }

    /// A repair that left out `resting` could not start these. The pause before each next try is longer,
    /// from ten seconds to five minutes.
    pub fn failed(&mut self, resting: &HashSet<String>, failed: Vec<(String, Failed)>) {
        let mut before = std::mem::take(&mut self.tried);
        self.tried = failed.into_iter().map(|(terminal, failed)| {
            let times = before.remove(&terminal).map_or(0, |tried| tried.times) + 1;
            let pause = Duration::from_secs((5 << times.min(6)).min(300));
            (terminal, Tried { times, again: (failed == Failed::ForNow).then(|| Instant::now() + pause) })
        }).collect();
        self.tried.extend(before.into_iter().filter(|(terminal, _)| resting.contains(terminal)));
    }

    pub fn ready(&self) -> bool {
        self.connected && !self.unlisted && self.pending.is_none() && (!self.blocked || self.dirty)
    }

    pub fn connection(&mut self, connected: bool, since: Option<u64>, reason: Option<String>) {
        // Also when no write was on its way: what a person closed there is not closed later.
        if !connected || !self.connected || self.connected_since != since { self.shared.line_lost(); }
        if connected && (!self.connected || self.connected_since != since) {
            self.blocked = false;
            self.dirty = true;
            self.available = false;
            self.read_attempted = false;
            self.mended = None;
            self.tried.clear();
            self.news = 0;
            self.error = None;
        } else if !connected {
            self.available = false;
            self.error = reason;
        }
        self.connected = connected;
        self.connected_since = since;
    }
}

pub struct Work {
    /// By its id: another one can have its name by the time that core is asked.
    pub machine: String,
    /// With the version it was made from.
    pub write: Option<(Layout, u64)>,
    /// Labels that go before `write`: with one, a program without a place would get its old one again,
    /// when the window dies before core heard the rest. Without the write, a repair gives them again.
    pub leaving: Vec<(String, Labels)>,
    /// Terminals that end with `write`, and that must be no agents: their machine is asked right before.
    pub shells: Vec<String>,
    /// The layout that `write` changes, when hooks of mods hear of that.
    pub before: Option<hooks::Before>,
    pub clock: Clock,
}

pub enum Outcome {
    Read(Layout, u64),
    Written(Layout, u64),
    /// Somebody wrote since, or the answer was lost: this is there now.
    Conflict(Layout, u64),
    /// Not written: one of `Work::shells` can be an agent by now. Those, and what the core has.
    Agents(Vec<String>, Layout, u64),
    /// The line was lost with the write on it. This is what the core has now, with it or without.
    Lost(Layout, u64),
    /// The core never takes this layout.
    Refused(String),
    Undecodable(String),
    Blocked(String),
    Unavailable(String),
    /// The core knows no machine by that name (any more): nothing happened. The next listing
    /// says whether it is called something else now, or gone.
    Unknown,
}

fn rpc_error(error: anyhow::Error) -> Outcome {
    let reason = format!("{error:#}");
    match apc::error_kind(&error) {
        Some("needs_update" | "needs_login") => Outcome::Blocked(reason),
        Some("machine_unknown") => Outcome::Unknown,
        _ => Outcome::Unavailable(reason),
    }
}

fn read(core: &Core, machine: &str, clock: &Clock, timeout: Duration) -> Result<(Layout, u64), Outcome> {
    let result = core.call_timeout("doc.get", json!({"name":apollo_layout::DOCUMENT, "on":on(machine)}), timeout).map_err(rpc_error)?;
    clock.heard(&result);
    let layout = Layout::read(result["value"].clone()).map_err(|e| Outcome::Undecodable(format!("Cannot use this machine's layout: {e}")))?;
    let version = result["version"].as_u64().ok_or_else(|| Outcome::Undecodable("Layout document has no version".into()))?;
    Ok((layout, version))
}

fn on(machine: &str) -> Option<&str> { (!machine.is_empty()).then_some(machine) }

pub fn round(core: &Core, work: Work) -> (String, Outcome) {
    round_timeout(core, work, Duration::from_secs(10))
}

pub fn round_timeout(core: &Core, work: Work, timeout: Duration) -> (String, Outcome) {
    let deadline = Instant::now() + timeout;
    let result = match work.write {
        Some((layout, version)) => {
            let mut agents = Vec::new();
            for terminal in work.shells {
                match core.call_timeout("terminal.get", json!({"terminal":crate::mirror::qualify(&terminal, on(&work.machine))}), deadline.saturating_duration_since(Instant::now())) {
                    Ok(record) => if !crate::window::is_surely_no_agent(&record) { agents.push(terminal); },
                    Err(e) if apc::error_kind(&e) == Some("not_found") => {}
                    Err(e) => return (work.machine, rpc_error(e)),
                }
            }
            if !agents.is_empty() {
                let now = read(core, &work.machine, &work.clock, deadline.saturating_duration_since(Instant::now()));
                return (work.machine, now.map_or_else(|e| e, |(layout, version)| Outcome::Agents(agents, layout, version)));
            }
            // Without this it isn't written now. A core that takes no such labels has none to take away.
            if let Err(e) = label(core, &work.machine, work.leaving) && apc::error_kind(&e) != Some("invalid_params") {
                return (work.machine, rpc_error(e));
            }
            let noted = work.before.map(|before| hooks::note(core, &before, &layout, version)).unwrap_or_default();
            let became = |written: bool| hooks::became(core, &noted, written);
            match set(core, &work.machine, &work.clock, &layout, version, timeout) {
                Ok(version) => { became(true); Outcome::Written(layout, version) }
                Err(e) if apc::error_kind(&e) == Some("invalid_params") => { became(false); Outcome::Refused(format!("{e:#}")) }
                Err(e) if apc::error_kind(&e) == Some("conflict") || apc::is_unsure(&e) => match read(core, &work.machine, &work.clock, deadline.saturating_duration_since(Instant::now())) {
                    Ok((d, v)) => {
                        became(d == layout);
                        if apc::is_unsure(&e) { Outcome::Lost(d, v) } else { Outcome::Conflict(d, v) }
                    }
                    // The version that the core has says it to the script.
                    Err(e) => e,
                },
                Err(e) => { became(false); rpc_error(e) }
            }
        }
        None => match read(core, &work.machine, &work.clock, timeout) {
            Ok((d, v)) => Outcome::Read(d, v),
            Err(e) => e,
        },
    };
    (work.machine, result)
}

fn set(core: &Core, machine: &str, clock: &Clock, layout: &Layout, version: u64, timeout: Duration) -> anyhow::Result<u64> {
    let answer = core.call_timeout("doc.set", json!({"name":apollo_layout::DOCUMENT, "on":on(machine), "version":version, "value":layout}), timeout)?;
    clock.heard(&answer);
    answer["version"].as_u64().ok_or_else(|| anyhow::anyhow!("Layout write returned no version"))
}

/// Gives a machine's terminals their labels, as its layout says. `machine` is its id. The first
/// thing that went wrong; the others have theirs.
pub fn label(core: &Core, machine: &str, labels: Vec<(String, Labels)>) -> anyhow::Result<()> {
    let mut done = Ok(());
    for (terminal, labels) in labels {
        let address = crate::mirror::qualify(&terminal, on(machine));
        let labels: serde_json::Map<_, _> = labels.into_iter().map(|(name, value)| (name.to_owned(), value.unwrap_or_default().into())).collect();
        if let Err(e) = core.call("terminal.label", json!({"terminal":address, "labels":labels})) && apc::error_kind(&e) != Some("not_found") {
            crate::logs::error!("cannot give {} its labels: {}", crate::logs::terminal(&address), crate::logs::why(e.as_ref()));
            done = done.and(Err(e));
        }
    }
    done
}

/// The id of the core of this computer: by it a process there is known.
pub fn computer(core: &Core) -> &str { core.hello["core"]["id"].as_str().unwrap_or_default() }

/// This process, in what it starts and ends: when it is gone, another one finishes that.
pub fn writer(core: &Core) -> Writer { Writer::here(computer(core)) }

fn seen(layout: &Layout, core: &Core, clock: &Clock, live: Vec<LiveTerminal>) -> Seen {
    Seen { live, now_ms: clock.now_ms(), gone: gone(layout, computer(core)) }
}

fn living(address: &str, record: &Value) -> LiveTerminal {
    LiveTerminal {
        id: local(address).to_owned(),
        created_ms: record["created_ms"].as_u64().unwrap_or_default(),
        cwd: record["cwd"].as_str().unwrap_or_default().to_owned(),
        labels: serde_json::from_value(record["labels"].clone()).unwrap_or_default(),
    }
}

/// The label of a pane that Apollo TUI's import made: that is parked until the first window that shows it
/// gives it its program, once, and takes the label away.
const IMPORTED: &str = "tui.import.run";

/// What the labels of a terminal say of its agent: the key that core has for its conversation, its
/// process, since when that ran, and the command that brings it back.
struct Held { key: String, pid: u32, started_ms: u64, argv: Option<Vec<String>> }

fn held(record: &Value) -> Option<Held> {
    let labels: BTreeMap<String, String> = serde_json::from_value(record["labels"].clone()).ok()?;
    let noted: Value = labels.get(RESUME_LABEL).and_then(|label| serde_json::from_str(label).ok()).unwrap_or_default();
    let (pid, started_ms) = (noted["pid"].as_u64().and_then(|pid| u32::try_from(pid).ok()), noted["started_ms"].as_u64().unwrap_or_default());
    let Some(conversation) = labels.get(CONVERSATION_LABEL).and_then(|told| Conversation::parse(told)) else {
        // Its agent said itself how it comes back, and to which conversation. Its folder tells two apart.
        let argv: Vec<String> = serde_json::from_value(noted["argv"].clone()).ok().filter(|argv: &Vec<String>| !argv.is_empty() && !argv.iter().any(|word| word.contains("{conversation}")))?;
        let what = format!("{}\0{}", record["cwd"].as_str().unwrap_or_default(), argv.join("\0"));
        return Some(Held { key: format!("{}/{}", noted["agent"].as_str()?, crate::update::sha256(what.as_bytes())), pid: pid?, started_ms, argv: Some(argv) });
    };
    let told = labels.get(PID_LABEL)?.parse().ok()?;
    let argv = resume::from_labels(&labels, &Owner { pid: told, started_ms, group: None }, &conversation);
    Some(Held { key: conversation.key(), pid: told, started_ms, argv })
}

/// What a pane of an import goes on with, by the rules of Apollo TUI: its agent never ran on this core
/// (its process is 0), so only its labels know. None: with a shell, also when another terminal has the
/// conversation. The one where it is open keeps it, else one that can come back, else the newest.
fn imported(core: &Core, address: &str, listed: &HashMap<String, Value>, at: impl Fn(&str) -> String) -> anyhow::Result<Option<(String, Vec<String>)>> {
    let Some(Held { key, argv: Some(argv), .. }) = listed.get(address).and_then(held).filter(|held| held.pid == 0) else { return Ok(None) };
    for (other, record) in listed.iter().filter(|(other, _)| *other != address) {
        let Some(its) = held(record).filter(|its| its.key == key) else { continue };
        // One of an import that runs by now has said nothing yet.
        let keeps = if record["pid"].is_u64() && its.pid != 0 {
                let answer = core.call("terminal.processes", json!({"terminal":at(local(other))}))?;
                let lives = Processes::read(&answer).lives(its.pid);
                if !lives && answer["complete"] == false { anyhow::bail!("core can't list all processes of {} now", crate::logs::terminal(other)); }
                lives
            } else if record["pid"].is_u64() { true }
            else { its.argv.is_some() && (its.started_ms, other.len(), other.as_str()) > (0, address.len(), address) };
        if keeps { return Ok(None); }
    }
    Ok(Some((key, argv)))
}

/// The terminals of the layout whose programs ended with their core or its holder, and that nobody
/// starts again but who shows them: those that Apollo TUI started. One that is parked was put aside,
/// unless it is a new pane of an import.
fn waiting<'a>(layout: &Layout, records: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<String> {
    let (known, panes) = (layout.terminals(), layout.panes().filter_map(|(.., pane)| pane.terminal.as_deref()).collect::<HashSet<_>>());
    let put_aside = |address: &str, record: &Value| record["reason"] == "parked" && !(record["labels"][IMPORTED].is_string() && panes.contains(local(address)));
    // Core itself starts one whose folder is gone, once that is back.
    let waits = |address: &str, record: &Value| record["waiting"] == true && !put_aside(address, record) && !record["missing_folder"].is_string();
    records.filter(|(address, record)| waits(address, record) && known.contains(local(address))).map(|(address, _)| local(address).to_owned()).collect()
}

fn local(address: &str) -> &str { crate::mirror::local(address, address.split_once('/').map(|(m, _)| m)) }

/// Whether the layout and the terminals that run fit together, by what the window knows. Those that are
/// `resting` are not to be started now.
pub fn fits(layout: &Layout, core: &Core, machine: &str, clock: &Clock, live: &HashMap<String, Value>, resting: &HashSet<String>) -> bool {
    let here = || live.iter().filter(|(address, _)| of(address) == machine).map(|(a, r)| (a.as_str(), r));
    waiting(layout, here()).iter().all(|terminal| resting.contains(terminal)) && unseen(layout, core, here()).is_empty()
        && apollo_layout::fits(layout, &seen(layout, core, clock, here().map(|(a, r)| living(a, r)).collect()))
}

/// The machine that an address is on.
fn of(address: &str) -> &str { address.split_once('/').map_or("", |(machine, _)| machine) }

/// The programs with a place that would still end with their starter, or not come back: whoever gave
/// them the place died before it kept them.
fn loose<'a>(layout: &Layout, machine: &str, live: &'a HashMap<String, Value>) -> Vec<(&'a str, &'a Value)> {
    let placed = layout.terminals();
    live.iter().filter(|(address, record)| of(address) == machine && placed.contains(local(address))
        && (record["keep"] == false || record["die_with_parent"] == true) && !apc::of_apollo_tui(address, live))
        .map(|(address, record)| (local(address), record)).collect()
}

/// The label of a person's own command over the tabs of one window: which one (a `Writer`).
pub const POPUP: &str = "apollo.popup";

/// The commands that ran over the tabs of windows of this computer that are gone.
fn unseen<'a>(layout: &Layout, core: &Core, records: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<String> {
    let of_gone = |record: &Value| record["labels"][POPUP].as_str().and_then(|by| serde_json::from_str::<Writer>(by).ok()).is_some_and(|by| by.is_gone(computer(core)));
    records.filter(|(address, record)| of_gone(record) && !layout.remembers(local(address))).map(|(address, _)| local(address).to_owned()).collect()
}

/// The label of a helper that no longer ends with its starter, since it got a pane.
const UNTIED: &str = "apollo.untied";

/// The helpers without a place that are still untied: whoever sent them back to their starters died
/// before core heard it. One that has the id of a pane gets that again.
fn sent_back<'a>(layout: &Layout, records: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<String> {
    records.filter(|(address, record)| record["labels"][UNTIED].is_string() && !record["labels"][apollo_layout::PANE_LABEL].is_string() && !layout.remembers(local(address)))
        .map(|(address, _)| local(address).to_owned()).collect()
}

/// Whether the programs have what goes with their places: their labels, and that they go on, or no longer.
pub fn kept(layout: &Layout, machine: &str, clock: &Clock, live: &HashMap<String, Value>) -> bool {
    let here = || live.iter().filter(|(address, _)| of(address) == machine).map(|(a, r)| (a.as_str(), r));
    missing_labels(layout, &here().map(|(a, r)| living(a, r)).collect::<Vec<_>>()).is_empty() && sent_back_labels(layout, &here().map(|(a, r)| living(a, r)).collect::<Vec<_>>(), clock.now_ms()).is_empty() && loose(layout, machine, live).is_empty() && sent_back(layout, here()).is_empty()
}

/// Brings a machine's layout and its terminals together again, from what the core has now. Every
/// window and Apollo TUI do that when a core comes back: the first one writes, the others read that
/// and find nothing to do. Programs that wait start again. Those that did not. `machine` is its id: its
/// name can pass on to another one meanwhile. `agents`: those of an import go on with their conversations.
pub fn repair(core: &Core, machine: &str, clock: &Clock, resting: &HashSet<String>, agents: bool) -> anyhow::Result<Vec<(String, Failed)>> {
    let timeout = Duration::from_secs(10);
    for _ in 0..3 {
        let (layout, version) = read(core, machine, clock, timeout).map_err(|_| anyhow::anyhow!("the layout can't be read"))?;
        // After the layout, so that nothing that started in between looks gone.
        let list = core.call("terminal.list", json!({"on":on(machine)}))?;
        // Without a list, nothing says that a program is gone.
        // Core lists those of its machines, too, when it is asked for its own: box/t1 is not t1. The
        // addresses have its name, whatever it is now.
        let here = |address: &str| of(address).is_empty() == machine.is_empty();
        let mut listed: HashMap<String, Value> = list["terminals"].as_array().ok_or_else(|| anyhow::anyhow!("core lists no terminals"))?.iter().filter_map(|t| Some((t["address"].as_str()?.to_owned(), t.clone()))).filter(|(address, _)| here(address)).collect();
        // What a window that died was sending back to its starter has no place any more, whatever it says.
        let back = sent_back_labels(&layout, &listed.iter().map(|(a, t)| living(a, t)).collect::<Vec<_>>(), clock.now_ms());
        if !back.is_empty() {
            for (address, record) in &mut listed {
                let Some((_, gone)) = back.iter().find(|(terminal, _)| terminal == local(address)) else { continue };
                if let Some(labels) = record["labels"].as_object_mut() { labels.retain(|name, _| !gone.contains_key(name.as_str())); }
            }
            let _ = label(core, machine, back);
        }
        let live: Vec<_> = listed.iter().map(|(address, t)| living(address, t)).collect();
        let done = apollo_layout::repair(&layout, &seen(&layout, core, clock, live.clone()));
        if done.layout != layout {
            let noted = if machine.is_empty() { hooks::note(core, &hooks::Before { layout: layout.clone(), ended: HashSet::new() }, &done.layout, version) } else { Vec::new() };
            let written = set(core, machine, clock, &done.layout, version, timeout);
            if written.as_ref().err().is_none_or(|e| !apc::is_unsure(e)) { hooks::became(core, &noted, written.is_ok()); }
            match written {
                Err(e) if apc::error_kind(&e) == Some("conflict") => continue,
                written => { written?; }
            }
        }
        let mut labels = label_changes(&layout, &done.layout);
        labels.retain(|(terminal, _)| !done.layout.terminals().contains(&terminal.as_str()));
        labels.extend(missing_labels(&done.layout, &live));
        if !labels.is_empty() {
            let given: Vec<_> = labels.iter().filter(|(_, labels)| labels.contains_key(apollo_layout::PANE_LABEL)).map(|(terminal, _)| terminal.clone()).collect();
            let _ = label(core, machine, labels);
            // One can have lost its place while it got them. Then they are wrong, and nobody else knows.
            if let Ok((now, _)) = read(core, machine, clock, timeout) {
                let wrong = given.into_iter().filter(|terminal| done.layout.terminals().contains(terminal.as_str()) && !now.remembers(terminal) && !now.closing.contains_key(terminal));
                let none = |terminal: String| label_changes(&done.layout, &now).into_iter().find(|(of, _)| *of == terminal);
                let _ = label(core, machine, wrong.filter_map(none).collect());
            }
        }
        // Also one that a script started for a space: when the agent that started it ends, it goes on.
        let name = listed.keys().next().map_or("", |address| of(address));
        let at = |terminal: &str| crate::mirror::qualify(terminal, on(machine));
        for (terminal, record) in loose(&done.layout, name, &listed) { keep(core, &at(terminal), record); }
        let records = || listed.iter().map(|(address, t)| (address.as_str(), t));
        if !sent_back(&done.layout, records()).is_empty() {
            // A place is written before that label: so it is in a layout that is read after the list.
            let (now, _) = read(core, machine, clock, timeout).map_err(|_| anyhow::anyhow!("the layout can't be read"))?;
            for terminal in sent_back(&now, records()) { tie(core, &at(&terminal)); }
        }
        end(core, machine, unseen(&done.layout, core, listed.iter().map(|(a, t)| (a.as_str(), t))));
        let ended = end(core, machine, done.kill);
        if !ended.is_empty() { forget(core, machine, clock, ended, timeout)?; }
        let mut failed = Vec::new();
        for terminal in waiting(&done.layout, listed.iter().map(|(a, t)| (a.as_str(), t))).into_iter().filter(|terminal| !resting.contains(terminal)) {
            let Some((address, record)) = listed.iter().find(|(address, _)| local(address) == terminal) else { continue };
            let is_new = record["labels"][IMPORTED].is_string();
            let conversation = if is_new && agents { imported(core, address, &listed, at).map_err(|e| not_started(&at(&terminal), &e)) } else { Ok(None) };
            // It gets a shell, and must not look like the one that has the conversation when this ends halfway.
            if is_new && agents && matches!(conversation, Ok(None)) && held(record).is_some_and(|held| held.pid == 0) {
                let _ = label(core, machine, vec![(terminal.clone(), [(CONVERSATION_LABEL, None), (RESUME_LABEL, None)].into())]);
            }
            // Its terminal was made where there is surely a folder. Only the layout knows its own.
            let folder = if is_new { done.layout.panes().find(|(.., pane)| pane.terminal.as_ref() == Some(&terminal)).and_then(|(space, _, _, pane)| pane.cwd.clone().or_else(|| Some(space.cwd.clone()))) } else { None };
            let started = conversation.and_then(|conversation| start_again(core, &at(&terminal), conversation, folder.filter(|folder| !folder.is_empty())));
            match started {
                Err(why) => failed.push((terminal, why)),
                Ok(()) if is_new => { let _ = label(core, machine, vec![(terminal, [(IMPORTED, None)].into())]); }
                Ok(()) => {}
            }
        }
        return Ok(failed);
    }
    Ok(Vec::new())
}

fn keep(core: &Core, address: &str, record: &Value) {
    let mut labels = json!({});
    // It would have ended with its starter, and does again when a person sends it back.
    if record["die_with_parent"] == true { labels[UNTIED] = "1".into(); }
    if record["labels"][POPUP].is_string() { labels[POPUP] = "".into(); }
    let kept = core.call("terminal.keep", json!({"terminal":address, "keep":true, "outlive_parent":true}));
    let noted = kept.and_then(|_| if labels == json!({}) { Ok(Value::Null) } else { core.call("terminal.label", json!({"terminal":address, "labels":labels})) });
    if let Err(e) = noted { crate::logs::error!("cannot keep {} over a restart: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref())); }
}

/// It ends with its starter again.
fn tie(core: &Core, address: &str) {
    let tied = core.call("terminal.keep", json!({"terminal":address, "keep":false, "outlive_parent":false}));
    if let Err(e) = tied.and_then(|_| core.call("terminal.label", json!({"terminal":address, "labels":{(UNTIED): ""}}))) {
        crate::logs::error!("cannot send {} back to its starter: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref()));
    }
}

/// Core starts it with its resume command, else its shell, in the folder that it knows: that of the
/// agent, which can be another one than its shell had. A folder from here would be the wish of a
/// person and come before that. When somebody else did meanwhile, that is as good. A `conversation` that
/// core doesn't know yet is told first, with its key and its `folder`: core gives it to one terminal at most.
fn start_again(core: &Core, address: &str, conversation: Option<(String, Vec<String>)>, folder: Option<String>) -> Result<(), Failed> {
    let mut params = json!({"terminal":address});
    if let Some((key, argv)) = conversation {
        match core.call("terminal.resume", json!({"terminal":address, "argv":argv, "cwd":folder, "how":"shell", "key":key})) {
            // The screen above it would be that of the import.
            Ok(_) => params["screen"] = false.into(),
            // Core can't keep that command: a shell.
            Err(e) if apc::error_kind(&e) == Some("invalid_params") => { crate::logs::error!("the agent in {} does not come back: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref())); }
            Err(e) => return Err(not_started(address, &e)),
        }
    }
    let Err(e) = core.call("terminal.recover", params) else { return Ok(()) };
    if apc::error_kind(&e) == Some("refused") { return Ok(()); }
    Err(not_started(address, &e))
}

fn not_started(address: &str, e: &anyhow::Error) -> Failed {
    crate::logs::error!("cannot start {} again: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref()));
    // A folder can come back. Where core itself waits for that, it is no longer one of `waiting`.
    let never = apc::error_kind(e) == Some("invalid_params") || matches!(apc::error_data(e, "cause"), Some("no_program" | "denied"));
    if never { Failed::ForGood } else { Failed::ForNow }
}

/// Whether a program that did not start again may do so later: core was busy, or its machine slow.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Failed { ForNow, ForGood }

/// Ends these terminals. Those that are gone now.
pub fn end(core: &Core, machine: &str, terminals: Vec<String>) -> Vec<String> {
    terminals.into_iter().filter(|terminal| {
        let address = crate::mirror::qualify(terminal, on(machine));
        match core.call("terminal.kill", json!({"terminal":address})) {
            Ok(_) => { crate::logs::debug!("ended {}", crate::logs::terminal(&address)); true }
            Err(e) if matches!(apc::error_kind(&e), Some("not_found" | "finished")) => true,
            Err(e) => { crate::logs::error!("cannot end {}: {}", crate::logs::terminal(&address), crate::logs::why(e.as_ref())); false }
        }
    }).collect()
}

/// They ended: nobody has to look after them any more.
fn forget(core: &Core, machine: &str, clock: &Clock, terminals: Vec<String>, timeout: Duration) -> anyhow::Result<()> {
    for _ in 0..3 {
        let (layout, version) = read(core, machine, clock, timeout).map_err(|_| anyhow::anyhow!("the layout can't be read"))?;
        let Ok(done) = layout.apply(&apollo_layout::Intent::Gone { terminals: terminals.clone() }) else { return Ok(()) };
        match set(core, machine, clock, &done.layout, version, timeout) {
            Err(e) if apc::error_kind(&e) == Some("conflict") => continue,
            written => return written.map(drop),
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use apollo_layout::{Intent, Pane, Spot, What};

    #[test]
    fn a_machine_that_is_away_says_what_happens_next() {
        assert_eq!(away("connected", None, None), None);
        assert_eq!(away("connecting", None, Some("x")).as_deref(), Some("Connecting to it."));
        assert_eq!(away("needs_login", None, Some("devbox needs login")).as_deref(), Some("devbox needs login"));
        assert!(away("unreachable", Some("connect to devbox: timed out"), Some("x")).unwrap().starts_with("Trying again by itself."));
        assert!(away("unreachable", Some("a different core answers there (\"new\")"), Some("x")).unwrap().contains("rebuilt or replaced"));
    }

    #[test]
    fn layout_loading_ends_on_read_failure_and_restarts_on_reconnect() {
        let mut slot = Slot::default();
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(1), None);
        assert_eq!(slot.layout(), "loading");
        slot.read_attempted = true;
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(1), None);
        assert_eq!(slot.layout(), "unavailable");
        slot.available = true;
        assert_eq!(slot.layout(), "ready");
        slot.connection(false, Some(2), Some("offline".into()));
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(3), None);
        assert_eq!(slot.layout(), "loading");
    }

    #[test]
    fn blocked_reads_wait_for_an_event_or_reconnect() {
        let mut slot = Slot { blocked: true, connected: true, ..Default::default() };
        assert!(!slot.ready());
        slot.dirty = true;
        assert!(slot.ready());
        let (_tx, rx) = mpsc::channel();
        slot.pending = Some(rx);
        assert!(!slot.ready());
        slot.pending = None;
        slot.dirty = false;
        assert!(!slot.ready());
        slot.blocked = false;
        assert!(slot.ready());
    }

    #[test]
    fn offline_slots_do_not_read_even_when_dirty() {
        let mut slot = Slot::default();
        slot.connection(false, Some(1), Some("machine is connecting".into()));
        slot.dirty = true;
        assert!(!slot.ready());
        assert_eq!(slot.error.as_deref(), Some("machine is connecting"));
        slot.connection(true, Some(2), None);
        assert!(slot.ready());
        assert!(slot.error.is_none());
    }

    #[test]
    fn reconnect_rearms_blocked_slots_but_a_connected_poll_does_not() {
        let mut slot = Slot::default();
        slot.connection(true, Some(1), None);
        slot.blocked = true;
        slot.dirty = false;
        slot.connection(true, Some(1), None);
        assert!(!slot.ready());
        slot.connection(true, Some(2), None);
        assert!(slot.ready());
        assert!(!slot.blocked);
        slot.blocked = true;
        slot.dirty = false;
        slot.connection(false, Some(3), Some("needs_update".into()));
        assert!(!slot.ready());
        slot.connection(true, Some(4), None);
        assert!(slot.ready());
    }

    #[test]
    fn login_and_update_errors_keep_the_real_reason_and_hint() {
        for kind in ["needs_login", "needs_update"] {
            let error = anyhow::Error::new(apc::RpcError(json!({"message":"cannot use machine", "data":{"kind":kind,"hint":"run apc machine login"}})));
            let Outcome::Blocked(reason) = rpc_error(error) else { panic!("must not retry this error on a timer") };
            assert!(reason.contains("cannot use machine"));
            assert!(reason.contains("run apc machine login"));
        }
    }

    #[test]
    fn after_a_write_without_a_clear_answer_the_layout_is_read() {
        for (kind, what) in [("unavailable", "there, and the line was lost"), ("conflict", "there"), ("invalid_params", "never"), ("denied", "later")] {
            let core = apc::with_test_rpc(move |request| Some(match request["method"].as_str().unwrap() {
                "doc.set" => Err(json!({ "message": "no", "data": { "kind": kind } })),
                _ => Ok(json!({ "version": 4, "value": layout() })),
            }));
            let told = match round(&core, Work { machine: String::new(), write: Some((Layout::default(), 3)), leaving: Vec::new(), shells: Vec::new(), before: None, clock: Clock::default() }).1 {
                Outcome::Conflict(there, 4) if there == layout() => "there",
                Outcome::Lost(there, 4) if there == layout() => "there, and the line was lost",
                Outcome::Refused(_) => "never",
                Outcome::Unavailable(_) => "later",
                _ => "else",
            };
            assert_eq!(told, what, "{kind}");
        }
    }

    /// Apollo TUI's import parks what it makes. A person who parks one later wants it to wait.
    #[test]
    fn a_pane_of_an_import_gets_its_program_once() {
        let detached = layout().apply(&Intent::Detach { pane: "w1:p1".into(), now_ms: 1 }).unwrap().layout;
        for (layout, labels, starts) in [(layout(), json!({ "tui.import": "work/w1", "tui.import.run": "x" }), true), (layout(), json!({ "tui.import": "work/w1" }), false), (layout(), json!({}), false), (detached, json!({ "tui.import.run": "x" }), false)] {
            let live = json!([{ "address": "t1", "created_ms": 1, "keep": true, "waiting": true, "reason": "parked", "labels": labels }, { "address": "t2", "created_ms": 1, "keep": true }]);
            let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (hears, listed, document) = (calls.clone(), live.clone(), json!(layout));
            let core = apc::with_test_rpc(move |request| Some(Ok(match request["method"].as_str().unwrap() {
                "doc.get" => json!({ "version": 1, "value": document }),
                "terminal.list" => json!({ "terminals": listed }),
                method => {
                    if method == "terminal.recover" || !request["params"]["labels"]["tui.import.run"].is_null() { hears.lock().unwrap().push((method.to_owned(), request["params"]["labels"].clone())); }
                    json!({})
                }
            })));
            let live = live.as_array().unwrap().iter().map(|t| (t["address"].as_str().unwrap().to_owned(), t.clone())).collect();
            assert_eq!(fits(&layout, &core, "", &Clock::default(), &live, &HashSet::new()), !starts, "{labels}");
            assert_eq!(repair(&core, "", &Clock::default(), &HashSet::new(), true).unwrap(), []);
            let once = [("terminal.recover".to_owned(), Value::Null), ("terminal.label".into(), json!({ "tui.import.run": "" }))];
            assert_eq!(*calls.lock().unwrap(), if starts { &once[..] } else { &[] }, "{labels}");
        }
    }

    /// Its agent ran on another core before: only the labels know its conversation and options.
    #[test]
    fn a_pane_of_an_import_goes_on_with_its_conversation_unless_another_has_it() {
        let label = |pid: u32, started_ms: u64, argv: &[&str]| resume::resume_label(apollo_agents::Agent::Claude, &Owner { pid, started_ms, group: None }, Some(&argv.iter().map(|w| (*w).to_owned()).collect::<Vec<_>>())).0;
        let claude = |pid: u32, started_ms: u64, argv: &[&str]| json!({ "apollo.conversation": "claude/one", "apollo.conversation-pid": pid.to_string(), "apollo.resume": label(pid, started_ms, argv), "tui.import.run": "x" });
        let imported = || claude(0, 0, &["claude", "--permission-mode", "plan"]);
        let own = json!({ "tui.import.run": "x", "apollo.resume": json!({ "agent": "prime", "pid": 0, "started_ms": 0, "argv": ["prime", "--continue"] }).to_string() });
        let command = |argv: &[&str], key: &str| ("terminal.resume".to_owned(), json!({ "terminal": "box/t2", "argv": argv, "cwd": "/code", "how": "shell", "key": key }));
        let (again, shell) = (("terminal.recover".to_owned(), json!({ "terminal": "box/t2", "screen": false })), ("terminal.recover".to_owned(), json!({ "terminal": "box/t2" })));
        let over = ("terminal.label".to_owned(), json!({ "terminal": "box/t2", "labels": { "tui.import.run": "" } }));
        let plan = command(&["claude", "--permission-mode", "plan", "--resume", "one"], "claude/one");
        let kept = ["claude", "--permission-mode", "plan"];
        let went_on = vec![plan.clone(), again.clone(), over.clone()];
        for (what, labels, other, agents, resumed, wanted) in [
            ("alone", imported(), json!({}), true, "", went_on.clone()),
            ("turned off", imported(), json!({}), false, "", vec![shell.clone(), over.clone()]),
            ("its own command", own, json!({}), true, "", vec![command(&["prime", "--continue"], &format!("prime/{}", crate::update::sha256(b"/code\0prime\0--continue"))), again.clone(), over.clone()]),
            ("open in another", imported(), json!({ "pid": 9, "labels": claude(20, 5, &kept) }), true, "", vec![shell.clone(), over.clone()]),
            ("it began in another", imported(), json!({ "pid": 9, "labels": imported() }), true, "", vec![shell.clone(), over.clone()]),
            ("nobody knows", imported(), json!({ "pid": 9, "labels": claude(22, 5, &kept) }), true, "", vec![]),
            ("ended in another", imported(), json!({ "pid": 9, "labels": claude(21, 5, &kept) }), true, "", went_on.clone()),
            ("another waits with it", imported(), json!({ "waiting": true, "reason": "parked", "labels": claude(20, 5, &kept) }), true, "", vec![shell.clone(), over.clone()]),
            ("an older pane has it, too", imported(), json!({ "waiting": true, "reason": "parked", "labels": imported() }), true, "", went_on.clone()),
            ("core is busy", imported(), json!({}), true, "unavailable", vec![plan.clone()]),
            ("core never takes it", imported(), json!({}), true, "invalid_params", vec![plan.clone(), shell.clone(), over.clone()]),
        ] {
            let mut first = json!({ "address": "box/t1", "created_ms": 1, "keep": true, "labels": {} });
            first.as_object_mut().unwrap().extend(other.as_object().unwrap().clone());
            // Only t2 is looked at: what the other waits for is not asked.
            let resting = HashSet::from(["t1".to_owned()]);
            let second = json!({ "address": "box/t2", "created_ms": 1, "cwd": "/code", "keep": true, "waiting": true, "reason": "parked", "labels": labels });
            let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let hears = calls.clone();
            let gave_up = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
            let leaving = gave_up.clone();
            let core = apc::with_test_rpc(move |request| Some(match request["method"].as_str().unwrap() {
                "doc.get" => Ok(json!({ "version": 1, "value": layout() })),
                "terminal.list" => Ok(json!({ "terminals": [first, second] })),
                "terminal.processes" => Ok(json!({ "complete": !first["labels"]["apollo.conversation-pid"].as_str().is_some_and(|pid| pid == "22"), "processes": [{ "pid": 9, "name": "sh", "argv": ["sh"] }, { "pid": 20, "name": "claude", "argv": ["claude"] }] })),
                method => {
                    let params = &request["params"];
                    if params["labels"]["apollo.conversation"] == "" { leaving.store(true, std::sync::atomic::Ordering::SeqCst); }
                    if method != "terminal.label" || params["labels"]["tui.import.run"].is_string() { hears.lock().unwrap().push((method.to_owned(), params.clone())); }
                    if method == "terminal.resume" && !resumed.is_empty() { Err(json!({ "message": "no", "data": { "kind": resumed } })) } else { Ok(json!({})) }
                }
            }));
            let failed = repair(&core, "box", &Clock::default(), &resting, agents).unwrap();
            assert_eq!(*calls.lock().unwrap(), wanted, "{what}");
            // One that gets a shell doesn't look as if it had the conversation.
            assert_eq!(gave_up.load(std::sync::atomic::Ordering::SeqCst), agents && wanted.first() == Some(&shell), "{what}");
            assert_eq!(failed, if resumed == "unavailable" || what == "nobody knows" { vec![("t2".to_owned(), Failed::ForNow)] } else { vec![] }, "{what}");
        }
    }

    #[test]
    fn a_program_that_did_not_start_is_tried_again_after_a_while() {
        let live: HashMap<String, Value> = [("t1", true), ("t2", false)].map(|(t, waiting)| (t.to_owned(), json!({ "address": t, "created_ms": 1, "keep": true, "waiting": waiting, "reason": "signaled" }))).into();
        let mut slot = Slot::default();
        let mend = |slot: &mut Slot, answer: Value| {
            let tries = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
            let (count, listed) = (tries.clone(), live.values().cloned().collect::<Vec<_>>());
            let core = apc::with_test_rpc(move |request| Some(match request["method"].as_str().unwrap() {
                "doc.get" => Ok(json!({ "version": 1, "value": layout() })),
                "terminal.list" => Ok(json!({ "terminals": listed })),
                "terminal.recover" => { count.fetch_add(1, std::sync::atomic::Ordering::SeqCst); if answer.is_null() { Ok(json!({})) } else { Err(json!({ "message": "no", "data": answer })) } }
                _ => Ok(json!({})),
            }));
            let resting = slot.resting(|_| false);
            assert_eq!(fits(&layout(), &core, "", &Clock::default(), &live, &resting), resting.contains("t1"));
            let failed = repair(&core, "", &Clock::default(), &resting, true).unwrap();
            slot.failed(&resting, failed);
            tries.load(std::sync::atomic::Ordering::SeqCst)
        };
        let busy = json!({ "kind": "unavailable" });
        let mut pauses = Vec::new();
        for _ in 0..7 {
            assert_eq!((mend(&mut slot, busy.clone()), mend(&mut slot, busy.clone())), (1, 0), "not before its time");
            let again = &mut slot.tried.get_mut("t1").unwrap().again;
            pauses.push(again.unwrap().saturating_duration_since(Instant::now()).as_secs() + 1);
            *again = Some(Instant::now());
        }
        assert_eq!(pauses, [10, 20, 40, 80, 160, 300, 300]);
        assert_eq!((mend(&mut slot, Value::Null), slot.tried.len()), (1, 0), "it runs");
        // Its folder can come back: core waits for it only where it says so.
        assert_eq!(mend(&mut slot, json!({ "kind": "spawn_failed", "cause": "no_folder" })), 1);
        assert!(slot.tried["t1"].again.is_some());
        let folder = json!({ "address": "t1", "created_ms": 1, "keep": true, "waiting": true, "missing_folder": "/code" });
        assert_eq!(waiting(&layout(), [("t1", &folder)].into_iter()), [""; 0]);
        // Without its program it never works, until somebody else started it.
        slot.tried.clear();
        assert_eq!((mend(&mut slot, json!({ "kind": "spawn_failed", "cause": "no_program" })), mend(&mut slot, Value::Null)), (1, 0));
        assert!(slot.tried["t1"].again.is_none());
        assert_eq!((slot.resting(|t| t == "t2").len(), slot.resting(|t| t == "t1").len(), slot.resting(|_| false).len()), (1, 0, 0));
    }

    fn layout() -> Layout {
        let mut layout = Layout::default();
        for (terminal, name) in [("t1", "storefront"), ("t2", "docs")] {
            let to = Spot::NewWorkspace { cwd: "/code".into(), name: Some(name.into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None };
            layout = layout.apply(&Intent::Adopt { terminal: terminal.into(), content: Box::new(Pane::new(terminal.into())), to }).unwrap().layout;
        }
        layout
    }

    /// The clock there is ten minutes behind: by the one here, a start of this moment is long over, and
    /// what an old one left would wait for ten minutes more.
    #[test]
    fn times_are_those_of_the_core_that_has_the_layout() {
        let there = now_ms() - 600_000;
        for (since, waits) in [(there, true), (there - 61_000, false)] {
            let mut layout = layout();
            let content = Box::new(Pane { terminal: None, ..Pane::default() });
            layout = layout.apply(&Intent::Begin { op: "o".into(), content, to: Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None }, by: Writer { computer: "far".into(), pid: 1, started_ms: 1 }, now_ms: since }).unwrap().layout;
            let document = std::sync::Arc::new(std::sync::Mutex::new((1, json!(layout))));
            let (kept, terminals) = (document.clone(), json!(["t1", "t2"].map(|t| json!({ "address": t, "created_ms": 1, "keep": true }))));
            let core = apc::with_test_rpc(move |request| {
                let mut kept = kept.lock().unwrap();
                Some(Ok(match request["method"].as_str().unwrap() {
                    "doc.get" => json!({ "version": kept.0, "value": kept.1, "now_ms": there }),
                    "doc.set" => { *kept = (kept.0 + 1, request["params"]["value"].clone()); json!({ "version": kept.0, "now_ms": there }) }
                    "terminal.list" => json!({ "terminals": terminals }),
                    _ => json!({}),
                }))
            });
            let clock = Clock::default();
            repair(&core, "", &clock, &HashSet::new(), true).unwrap();
            assert_eq!(!document.lock().unwrap().1["pending"].as_object().unwrap().is_empty(), waits);
            assert!(clock.now_ms().abs_diff(there) < 10_000);
        }
    }

    #[test]
    fn a_command_over_the_tabs_of_a_window_that_died_ends() {
        let mut gone = std::process::Command::new(std::env::current_exe().unwrap()).arg("--help").stdout(std::process::Stdio::null()).spawn().unwrap();
        gone.wait().unwrap();
        let by = |computer: &str, pid: u32| json!(Writer { pid, ..Writer::here(computer) }).to_string();
        let (dead, alive) = (gone.id(), std::process::id());
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            // t1 has a place by now. What ran before windows said which one it was is left alone.
            let all = [("t1", by("here", dead)), ("t5", by("here", dead)), ("t6", by("here", alive)), ("t7", by("other", dead)), ("t8", "1".into())];
            let live: HashMap<String, Value> = all.into_iter().map(|(id, by)| (at(id), json!({ "address": at(id), "created_ms": 1, "keep": id == "t1", "labels": { "apollo.popup": by } }))).chain([(at("t2"), json!({ "address": at("t2"), "created_ms": 1, "keep": true }))]).collect();
            let ended = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (hears, listed) = (ended.clone(), live.values().cloned().collect::<Vec<_>>());
            let mut core = apc::with_test_rpc(move |request| Some(Ok(match request["method"].as_str().unwrap() {
                "doc.get" => json!({ "version": 1, "value": layout() }),
                "terminal.list" => json!({ "terminals": listed }),
                method => { if method == "terminal.kill" { hears.lock().unwrap().push(request["params"]["terminal"].clone()); } json!({}) }
            })));
            std::sync::Arc::get_mut(&mut core).unwrap().hello = json!({ "core": { "id": "here" } });
            assert!(!fits(&layout(), &core, machine, &Clock::default(), &live, &HashSet::new()));
            repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap();
            assert_eq!(*ended.lock().unwrap(), [json!(at("t5"))]);
        }
    }

    /// The window that gave t1 its place died before it said so to core.
    #[test]
    fn a_program_with_a_place_goes_on_whoever_died_before_it_was_kept() {
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            let labels = |id: &str| {
                let missing = missing_labels(&layout(), &[LiveTerminal { id: id.into(), ..Default::default() }]);
                missing[0].1.iter().filter_map(|(name, value)| Some(((*name).to_owned(), json!(value.as_ref()?)))).collect::<serde_json::Map<_, _>>()
            };
            let record = |id: &str, more: &Value| {
                let mut record = json!({ "address": at(id), "created_ms": 1, "cwd": "/code", "keep": true, "labels": labels(id) });
                record.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
                record
            };
            for (more, asked) in [
                (json!({}), vec![]),
                (json!({ "keep": false }), vec!["terminal.keep"]),
                (json!({ "die_with_parent": true }), vec!["terminal.keep", "terminal.label"]),
                (json!({ "labels": {} }), vec!["terminal.label"]),
                (json!({ "keep": false, "of_apollo_tui": true }), vec![]),
            ] {
                let live: HashMap<_, _> = [record("t1", &more), record("t2", &json!({}))].into_iter().map(|r| (r["address"].as_str().unwrap().to_owned(), r)).collect();
                let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                let (hears, listed) = (calls.clone(), live.values().cloned().collect::<Vec<_>>());
                let core = apc::with_test_rpc(move |request| Some(Ok(match request["method"].as_str().unwrap() {
                    "doc.get" => json!({ "version": 1, "value": layout() }),
                    "terminal.list" => json!({ "terminals": listed }),
                    method => { hears.lock().unwrap().push((method.to_owned(), request["params"]["terminal"].clone())); json!({}) }
                })));
                assert!(fits(&layout(), &core, machine, &Clock::default(), &live, &HashSet::new()), "its place is right");
                assert_eq!(kept(&layout(), machine, &Clock::default(), &live), asked.is_empty(), "{more}");
                repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap();
                assert_eq!(*calls.lock().unwrap(), asked.iter().map(|method| ((*method).to_owned(), json!(at("t1")))).collect::<Vec<_>>(), "{more}");
            }
        }
    }

    /// Core and another window write between the steps of this one.
    #[test]
    fn a_repair_starts_what_waits_ends_what_was_closed_and_goes_on_when_somebody_wrote() {
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            let mut layout = layout();
            layout = layout.apply(&Intent::Close { what: What::Workspace("w2".into()), layout: None, named: None, by: Writer { computer: "here".into(), pid: 1, started_ms: 1 }, now_ms: 1 }).unwrap().layout;
            let records = json!([
                { "address": at("t1"), "created_ms": 1, "cwd": "/code", "waiting": true, "reason": "signaled", "labels": { "apollo.pane": "w1:p1", "apollo.by": "tui" } },
                { "address": at("t2"), "created_ms": 1, "cwd": "/code", "labels": { "apollo.pane": "w2:p1" } },
                { "address": at("t3"), "created_ms": 1, "cwd": "/code", "waiting": true, "labels": {} },
            ]);
            let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (hears, mut document, mut version, mut turn) = (asked.clone(), json!(layout), 3, 0);
            // The list has those of another machine as well, with the same ids.
            let other = |id: &str| if machine.is_empty() { format!("box/{id}") } else { id.to_owned() };
            let mut listed = records.as_array().unwrap().clone();
            for id in ["t1", "t2", "t4"] { listed.push(json!({ "address": other(id), "created_ms": 1, "cwd": "/code", "waiting": true, "labels": { "apollo.pane": "w1:p9" } })); }
            let mut core = apc::with_test_rpc(move |request| {
                let (method, params) = (request["method"].as_str().unwrap(), &request["params"]);
                Some(Ok(match method {
                    "doc.get" => json!({ "version": version, "value": document }),
                    "doc.set" => {
                        turn += 1;
                        if turn == 1 {
                            document["workspaces"][0]["name"] = "shop".into();
                            version += 1;
                        }
                        if params["version"] != version { return Some(Err(json!({ "message": "", "data": { "kind": "conflict" } }))); }
                        (document, version) = (params["value"].clone(), version + 1);
                        json!({ "version": version })
                    }
                    "terminal.list" => json!({ "terminals": listed }),
                    _ => {
                        hears.lock().unwrap().push(format!("{method} {}", params["terminal"].as_str().unwrap()));
                        // Core takes a folder for the wish of a person, over the one in which its agent was.
                        assert!(method != "terminal.recover" || *params == json!({ "terminal": params["terminal"] }), "{params}");
                        json!({})
                    }
                }))
            });
            std::sync::Arc::get_mut(&mut core).unwrap().hello = json!({ "core": { "id": "here" } });
            let live = records.as_array().unwrap().iter().map(|r| (r["address"].as_str().unwrap().to_owned(), r.clone())).collect();
            assert!(!fits(&layout, &core, machine, &Clock::default(), &live, &HashSet::new()));
            assert_eq!(repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap(), []);
            assert_eq!(*asked.lock().unwrap(), [format!("terminal.label {}", at("t1")), format!("terminal.kill {}", at("t2")), format!("terminal.recover {}", at("t1"))], "{machine}");
            let Ok((now, _)) = read(&core, machine, &Clock::default(), Duration::from_secs(5)) else { panic!("no layout") };
            assert_eq!((now.workspaces.len(), now.workspaces[0].name.as_deref(), now.closing.len()), (1, Some("shop"), 0));
        }
    }

    /// The window that sends t9 back can die at any moment: t9 is back, or has its pane as before.
    #[test]
    fn a_helper_that_is_sent_back_never_gets_its_pane_again() {
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            let adopted = layout().apply(&Intent::Adopt { terminal: "t9".into(), content: Box::new(Pane::new("t9".into())), to: Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None } }).unwrap().layout;
            let pane = adopted.panes().find(|(.., pane)| pane.terminal.as_deref() == Some("t9")).unwrap().2.to_owned();
            let labels: serde_json::Map<_, _> = missing_labels(&adopted, &[living("t9", &json!({"created_ms": 1}))]).remove(0).1.into_iter().map(|(name, value)| (name.to_owned(), value.unwrap_or_default().into())).collect();
            // It dies after so many calls.
            for (calls, again) in [(0, false), (1, false), (2, false), (2, true)] {
                let mut shared = crate::shared::Shared::default();
                shared.read(adopted.clone(), 1);
                shared.act_and_tell(Intent::Release { pane: pane.clone() }, None).unwrap();
                let write = shared.write();
                let leaving = shared.leaving(&write.as_ref().unwrap().0, now_ms());
                assert_eq!(leaving.iter().map(|(terminal, _)| terminal.as_str()).collect::<Vec<_>>(), ["t9"]);
                let state = std::sync::Arc::new(std::sync::Mutex::new((1u64, json!(adopted), Value::Object(labels.clone()), calls)));
                let (there, given) = (state.clone(), Value::Object(labels.clone()));
                let addresses = ["t1", "t2", "t9"].map(at);
                let core = apc::with_test_rpc(move |request| {
                    let mut there = there.lock().unwrap();
                    let params = &request["params"];
                    let changes = ["doc.set", "terminal.label"].contains(&request["method"].as_str().unwrap());
                    if changes && there.3 == 0 { return Some(Err(json!({ "code": -32000, "message": "gone", "data": { "kind": "unavailable" } }))); }
                    if changes { there.3 -= 1; }
                    Some(Ok(match request["method"].as_str().unwrap() {
                        "doc.get" => json!({ "version": there.0, "value": there.1 }),
                        "doc.set" => {
                            // Another window had looked at the layout just before, and gave t9 its labels again.
                            if again { for (name, value) in given.as_object().unwrap() { there.2[name] = value.clone(); } }
                            there.0 += 1; there.1 = params["value"].clone();
                            json!({ "version": there.0 })
                        }
                        "terminal.label" => {
                            if params["terminal"] == json!(addresses[2]) {
                                for (name, value) in params["labels"].as_object().unwrap() { if value == "" { there.2.as_object_mut().unwrap().remove(name); } else { there.2[name] = value.clone(); } }
                            }
                            json!({})
                        }
                        "terminal.list" => json!({ "terminals": addresses.iter().map(|a| json!({ "address": a, "created_ms": 1, "keep": true, "labels": if *a == addresses[2] { there.2.clone() } else { json!({}) } })).collect::<Vec<_>>() }),
                        _ => json!({}),
                    }))
                });
                round(&core, Work { machine: machine.into(), write, leaving, shells: Vec::new(), before: None, clock: Clock::default() });
                // Another window finds what this one left.
                state.lock().unwrap().3 = 100;
                repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap();
                let left = state.lock().unwrap();
                let has_pane = Layout::read(left.1.clone()).unwrap().terminals().contains("t9");
                assert_eq!((has_pane, left.2.get("apollo.pane").is_some()), if calls == 2 { (false, false) } else { (true, true) }, "{machine} {calls} {again}");
                assert_eq!(left.2.get("apollo.sent-back").is_some(), calls == 1, "for a minute it can still go back");
            }
            // Core doesn't take the labels now, but would take the layout: that isn't written. One that never
            // takes them has none.
            for kind in ["unavailable", "invalid_params"] {
                let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                let hears = asked.clone();
                let core = apc::with_test_rpc(move |request| {
                    hears.lock().unwrap().push(request["method"].as_str().unwrap().to_owned());
                    if request["method"] == "doc.set" { return Some(Ok(json!({ "version": 2 }))); }
                    Some(Err(json!({ "code": -32000, "message": "no", "data": { "kind": kind } })))
                });
                let leaving = vec![("t9".to_owned(), [("apollo.pane", None)].into())];
                let outcome = round(&core, Work { machine: machine.into(), write: Some((layout(), 1)), leaving, shells: Vec::new(), before: None, clock: Clock::default() }).1;
                assert!(if kind == "unavailable" { matches!(outcome, Outcome::Unavailable(_)) } else { matches!(outcome, Outcome::Written(_, 2)) });
                assert_eq!(*asked.lock().unwrap(), if kind == "unavailable" { vec!["terminal.label"] } else { vec!["terminal.label", "doc.set"] });
            }
            // One that has to be no agent is asked of its machine right before. Gone, or a shell: it is written.
            for (record, written) in [(json!({"state":"live","foreground":{"argv":["zsh"]}}), true), (json!({"state":"live","foreground":{"argv":["claude"]}}), false), (json!({"state":"live"}), false),
                (json!({"state":"live","suspended":true,"foreground":{"argv":["zsh"]}}), false), (json!({"state":"live","status":{"state":"idle","app":"mine"},"foreground":{"argv":["zsh"]}}), false), (json!({"state":"finished"}), true), (Value::Null, true)] {
                let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                let (hears, says) = (asked.clone(), record.clone());
                let core = apc::with_test_rpc(move |request| {
                    hears.lock().unwrap().push((request["method"].as_str().unwrap().to_owned(), request["params"]["terminal"].clone()));
                    Some(match request["method"].as_str().unwrap() {
                        "terminal.get" if says.is_null() => Err(json!({ "code": -32000, "message": "no", "data": { "kind": "not_found" } })),
                        "terminal.get" => Ok(says.clone()),
                        "doc.get" => Ok(json!({ "version": 1, "value": layout() })),
                        _ => Ok(json!({ "version": 2 })),
                    })
                });
                let outcome = round(&core, Work { machine: machine.into(), write: Some((layout(), 1)), leaving: Vec::new(), shells: vec!["t1".into()], before: None, clock: Clock::default() }).1;
                assert!(if written { matches!(outcome, Outcome::Written(_, 2)) } else { matches!(&outcome, Outcome::Agents(agents, _, 1) if agents == &["t1"]) }, "{record}");
                assert_eq!(*asked.lock().unwrap(), [("terminal.get".to_owned(), json!(at("t1"))), (if written { "doc.set" } else { "doc.get" }.to_owned(), Value::Null)], "{record}");
            }
            // A repair gave t9 its labels by the layout that it had read, and meanwhile t9 lost its place.
            let state = std::sync::Arc::new(std::sync::Mutex::new((json!(adopted), Vec::new())));
            let (there, addresses, after) = (state.clone(), ["t1", "t2", "t9"].map(at), json!(layout()));
            let core = apc::with_test_rpc(move |request| {
                let mut there = there.lock().unwrap();
                Some(Ok(match request["method"].as_str().unwrap() {
                    "doc.get" => json!({ "version": 1, "value": there.0 }),
                    "terminal.list" => json!({ "terminals": addresses.iter().map(|a| json!({ "address": a, "created_ms": 1, "keep": true, "labels": {} })).collect::<Vec<_>>() }),
                    "terminal.label" => {
                        if request["params"]["terminal"] == json!(addresses[2]) { there.0 = after.clone(); there.1.push(request["params"]["labels"]["apollo.pane"].clone()); }
                        json!({})
                    }
                    _ => json!({}),
                }))
            });
            repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap();
            assert_eq!(state.lock().unwrap().1, [json!(pane), json!("")], "and they go again");
        }
    }

    /// A window took the pane of t9 away, to send it back to its starter, and died before core heard that.
    #[test]
    fn a_helper_that_was_sent_back_is_tied_again_whoever_died_before_it_was() {
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            for (labels, placed, tied) in [
                (json!({ "apollo.untied": "1" }), false, true),
                (json!({ "apollo.untied": "1" }), true, false),
                // It gets its pane back.
                (json!({ "apollo.untied": "1", "apollo.pane": "w1:p9" }), false, false),
                (json!({}), false, false),
            ] {
                let mut there = layout();
                let adopt = |layout: &Layout| layout.apply(&Intent::Adopt { terminal: "t9".into(), content: Box::new(Pane::new("t9".into())), to: Spot::NewTab { workspace: "w1".into(), name: None, automatic: false, asked_for: None, at: None } }).unwrap().layout;
                if placed { there = adopt(&there); }
                let record = |id: &str, labels: &Value| json!({ "address": at(id), "created_ms": now_ms(), "keep": true, "labels": labels });
                let live: HashMap<_, _> = [("t1", &json!({})), ("t2", &json!({})), ("t9", &labels)].into_iter().map(|(id, labels)| (at(id), record(id, labels))).collect();
                // While this one looks, another window can give it a pane: then it stays as it is.
                for meanwhile in [false, true] {
                    let calls = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                    let (hears, listed, mut document) = (calls.clone(), live.values().cloned().collect::<Vec<_>>(), there.clone());
                    let core = apc::with_test_rpc(move |request| Some(Ok(match request["method"].as_str().unwrap() {
                        "doc.get" => json!({ "version": 1, "value": document }),
                        "terminal.list" => { if meanwhile && !placed { document = adopt(&document); } json!({ "terminals": listed }) }
                        method => {
                            let params = &request["params"];
                            if method == "terminal.keep" || params["labels"]["apollo.untied"].is_string() { hears.lock().unwrap().push(params.clone()); }
                            json!({})
                        }
                    })));
                    if tied { assert!(!kept(&there, machine, &Clock::default(), &live)); }
                    repair(&core, machine, &Clock::default(), &HashSet::new(), true).unwrap();
                    let again = [json!({ "terminal": at("t9"), "keep": false, "outlive_parent": false }), json!({ "terminal": at("t9"), "labels": { "apollo.untied": "" } })];
                    assert_eq!(*calls.lock().unwrap(), if tied && !meanwhile { &again[..] } else { &[] }, "{labels} {placed} {meanwhile}");
                }
            }
        }
    }
}
