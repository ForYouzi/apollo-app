//! Reads and writes the layout of each machine, in that machine's core: one request at a time.
//! What programs that died left half done is finished here too (`repair`).
use crate::{
    apc::{self, Core},
    model::now_ms,
    process::{Process, process},
    shared::Shared,
};
use apollo_layout::{Labels, Layout, LiveTerminal, Seen, Writer, label_changes};
use serde_json::{Value, json};
use std::{collections::{HashMap, HashSet}, sync::{LazyLock, mpsc}, time::Duration};

#[derive(Default)]
pub struct Slot {
    pub shared: Shared,
    /// It was read once, so what the window shows of the machine is its own.
    pub known: bool,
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
    pub wrote: Option<std::time::Instant>,
    pub waits: bool,
    /// A repair runs, and when the last one ended.
    pub mending: bool,
    pub mended: Option<std::time::Instant>,
    /// Programs that a repair could not start again.
    pub tried: HashSet<String>,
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

    pub fn ready(&self) -> bool {
        self.connected && !self.unlisted && self.pending.is_none() && (!self.blocked || self.dirty)
    }

    pub fn connection(&mut self, connected: bool, since: Option<u64>, reason: Option<String>) {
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
    pub machine: String,
    /// With the version it was made from.
    pub write: Option<(Layout, u64)>,
}

pub enum Outcome {
    Read(Layout, u64),
    Written(Layout, u64),
    /// Somebody wrote since: this is there now.
    Conflict(Layout, u64),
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

fn read(core: &Core, machine: &str, timeout: Duration) -> Result<(Layout, u64), Outcome> {
    let result = core.call_timeout("doc.get", json!({"name":apollo_layout::DOCUMENT, "on":on(machine)}), timeout).map_err(rpc_error)?;
    let layout = Layout::read(result["value"].clone()).map_err(|e| Outcome::Undecodable(format!("Cannot use this machine's layout: {e}")))?;
    let version = result["version"].as_u64().ok_or_else(|| Outcome::Undecodable("Layout document has no version".into()))?;
    Ok((layout, version))
}

fn on(machine: &str) -> Option<&str> { (!machine.is_empty()).then_some(machine) }

pub fn round(core: &Core, work: Work) -> (String, Outcome) {
    round_timeout(core, work, Duration::from_secs(10))
}

pub fn round_timeout(core: &Core, work: Work, timeout: Duration) -> (String, Outcome) {
    let deadline = std::time::Instant::now() + timeout;
    let result = match work.write {
        Some((layout, version)) => match set(core, &work.machine, &layout, version, timeout) {
            Ok(version) => Outcome::Written(layout, version),
            Err(e) if apc::error_kind(&e) == Some("conflict") => match read(core, &work.machine, deadline.saturating_duration_since(std::time::Instant::now())) {
                Ok((d, v)) => Outcome::Conflict(d, v),
                Err(e) => e,
            },
            Err(e) => rpc_error(e),
        },
        None => match read(core, &work.machine, timeout) {
            Ok((d, v)) => Outcome::Read(d, v),
            Err(e) => e,
        },
    };
    (work.machine, result)
}

fn set(core: &Core, machine: &str, layout: &Layout, version: u64, timeout: Duration) -> anyhow::Result<u64> {
    let answer = core.call_timeout("doc.set", json!({"name":apollo_layout::DOCUMENT, "on":on(machine), "version":version, "value":layout}), timeout)?;
    answer["version"].as_u64().ok_or_else(|| anyhow::anyhow!("Layout write returned no version"))
}

/// Gives a machine's terminals their labels, as its layout says.
pub fn label(core: &Core, machine: &str, labels: Vec<(String, Labels)>) {
    for (terminal, labels) in labels {
        let address = crate::mirror::qualify(&terminal, on(machine));
        let labels: serde_json::Map<_, _> = labels.into_iter().map(|(name, value)| (name.to_owned(), value.unwrap_or_default().into())).collect();
        if let Err(e) = core.call("terminal.label", json!({"terminal":address, "labels":labels})) && apc::error_kind(&e) != Some("not_found") {
            crate::logs::error!("cannot give {} its labels: {}", crate::logs::terminal(&address), crate::logs::why(e.as_ref()));
        }
    }
}

/// This process, in what it starts and ends: when it is gone, another one finishes that.
pub fn writer(core: &Core) -> Writer {
    static STARTED: LazyLock<u64> = LazyLock::new(|| match process(std::process::id()) { Process::Since(at) => at, _ => now_ms() });
    Writer { computer: core.hello["core"]["id"].as_str().unwrap_or_default().to_owned(), pid: std::process::id(), started_ms: *STARTED }
}

/// The start of a process is known to a second or two.
const SAME_START_MS: u64 = 2_000;

/// Of those who started or ended something: the ones that surely run no more. Only for this computer
/// can that be said.
fn gone(layout: &Layout, me: &Writer) -> Vec<Writer> {
    let writers = layout.pending.values().filter_map(|p| p.by.clone()).chain(layout.closing.values().filter_map(|c| c.by.clone()));
    writers.filter(|w| w.computer == me.computer && match process(w.pid) {
        Process::Gone => true,
        Process::Since(at) => at.abs_diff(w.started_ms) > SAME_START_MS,
        Process::Unknown => false,
    }).collect()
}

fn seen(layout: &Layout, me: &Writer, live: Vec<LiveTerminal>) -> Seen {
    Seen { live, now_ms: now_ms(), gone: gone(layout, me) }
}

fn living(address: &str, record: &Value) -> LiveTerminal {
    LiveTerminal {
        id: local(address).to_owned(),
        created_ms: record["created_ms"].as_u64().unwrap_or_default(),
        cwd: record["cwd"].as_str().unwrap_or_default().to_owned(),
        labels: serde_json::from_value(record["labels"].clone()).unwrap_or_default(),
    }
}

/// The terminals of the layout whose programs ended with their core or its holder, and that nobody
/// starts again but who shows them: those that Apollo TUI started.
fn waiting<'a>(layout: &Layout, records: impl Iterator<Item = (&'a str, &'a Value)>) -> Vec<String> {
    let known: HashSet<_> = layout.terminals().into_iter().collect();
    let waits = |record: &Value| record["waiting"] == true && record["reason"] != "parked";
    records.filter(|(address, record)| waits(record) && known.contains(local(address))).map(|(address, _)| address.to_owned()).collect()
}

fn local(address: &str) -> &str { crate::mirror::local(address, address.split_once('/').map(|(m, _)| m)) }

/// Whether the layout and the terminals that run fit together, by what the window knows. `tried` can't
/// be started again.
pub fn fits(layout: &Layout, core: &Core, machine: &str, live: &HashMap<String, Value>, tried: &HashSet<String>) -> bool {
    let here = || live.iter().filter(|(address, _)| address.split_once('/').map_or("", |(m, _)| m) == machine).map(|(a, r)| (a.as_str(), r));
    waiting(layout, here()).iter().all(|address| tried.contains(address))
        && apollo_layout::fits(layout, &seen(layout, &writer(core), here().map(|(a, r)| living(a, r)).collect()))
}

fn owner(me: &Writer) -> String { format!("{}:{}:{}", me.computer, me.pid, me.started_ms) }

/// So long nobody else repairs.
const LEASE_MS: u64 = 15_000;
const LEASE: &str = "apollo.lease.layout";

/// Brings a machine's layout and its terminals together again, from what the core has now. Every
/// window and Apollo TUI do that when a core comes back, so on this computer one after the other.
/// Programs that wait start again. Those that did not.
pub fn repair(core: &Core, machine: &str) -> anyhow::Result<Vec<String>> {
    let me = writer(core);
    let owner = owner(&me);
    // Another machine's core keeps such a document for its own clients only: there the version alone decides.
    let lease = machine.is_empty();
    if lease {
        let held = core.call("doc.get", json!({"name":LEASE}))?;
        let theirs = held["value"]["owner"].as_str().is_some_and(|o| o != owner) && held["value"]["expires_ms"].as_u64().is_some_and(|at| at > now_ms() && at <= now_ms() + LEASE_MS);
        if theirs { return Ok(Vec::new()); }
        let mine = json!({"name":LEASE, "ephemeral":true, "version":held["version"], "value":{"owner":owner, "expires_ms":now_ms() + LEASE_MS}});
        if let Err(e) = core.call("doc.set", mine) { return if apc::error_kind(&e) == Some("conflict") { Ok(Vec::new()) } else { Err(e) }; }
    }
    let result = repair_now(core, machine, &me);
    if lease {
        let held = core.call("doc.get", json!({"name":LEASE}))?;
        if held["value"]["owner"] == owner { let _ = core.call("doc.set", json!({"name":LEASE, "ephemeral":true, "version":held["version"], "value":null})); }
    }
    result
}

fn repair_now(core: &Core, machine: &str, me: &Writer) -> anyhow::Result<Vec<String>> {
    let timeout = Duration::from_secs(10);
    for _ in 0..3 {
        let (layout, version) = read(core, machine, timeout).map_err(|_| anyhow::anyhow!("the layout can't be read"))?;
        // After the layout, so that nothing that started in between looks gone.
        let list = core.call("terminal.list", json!({"on":on(machine)}))?;
        let listed = || list["terminals"].as_array().into_iter().flatten().filter_map(|t| Some((t["address"].as_str()?, t)));
        let live = listed().map(|(address, t)| living(address, t)).collect();
        let done = apollo_layout::repair(&layout, &seen(&layout, me, live));
        if done.layout != layout {
            match set(core, machine, &done.layout, version, timeout) {
                Err(e) if apc::error_kind(&e) == Some("conflict") => continue,
                written => { written?; }
            }
        }
        label(core, machine, label_changes(&layout, &done.layout));
        let ended = end(core, machine, done.kill);
        if !ended.is_empty() { forget(core, machine, ended, timeout)?; }
        return Ok(waiting(&done.layout, listed()).into_iter().filter(|address| !starts_again(core, address)).collect());
    }
    Ok(Vec::new())
}

/// Core starts it with its resume command, else its shell, in the folder where it was. When somebody
/// else did meanwhile, that is as good.
fn starts_again(core: &Core, address: &str) -> bool {
    let Err(e) = core.call("terminal.recover", json!({"terminal":address})) else { return true };
    if apc::error_kind(&e) == Some("refused") { return true; }
    crate::logs::error!("cannot start {} again: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref()));
    false
}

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
fn forget(core: &Core, machine: &str, terminals: Vec<String>, timeout: Duration) -> anyhow::Result<()> {
    for _ in 0..3 {
        let (layout, version) = read(core, machine, timeout).map_err(|_| anyhow::anyhow!("the layout can't be read"))?;
        let Ok(done) = layout.apply(&apollo_layout::Intent::Gone { terminals: terminals.clone() }) else { return Ok(()) };
        match set(core, machine, &done.layout, version, timeout) {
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

    fn layout() -> Layout {
        let mut layout = Layout::default();
        for (terminal, name) in [("t1", "storefront"), ("t2", "docs")] {
            let to = Spot::NewWorkspace { cwd: "/code".into(), name: Some(name.into()), tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, at: None };
            layout = layout.apply(&Intent::Adopt { terminal: terminal.into(), content: Box::new(Pane::new(terminal.into())), to }).unwrap().layout;
        }
        layout
    }

    /// Core and another window write between the steps of this one.
    #[test]
    fn a_repair_starts_what_waits_ends_what_was_closed_and_goes_on_when_somebody_wrote() {
        for machine in ["", "box"] {
            let at = |id: &str| crate::mirror::qualify(id, on(machine));
            let mut layout = layout();
            layout = layout.apply(&Intent::Close { what: What::Workspace("w2".into()), layout: None, by: Writer { computer: "here".into(), pid: 1, started_ms: 1 }, now_ms: 1 }).unwrap().layout;
            let records = json!([
                { "address": at("t1"), "created_ms": 1, "cwd": "/code", "waiting": true, "reason": "signaled", "labels": { "apollo.pane": "w1:p1", "apollo.by": "tui" } },
                { "address": at("t2"), "created_ms": 1, "cwd": "/code", "labels": { "apollo.pane": "w2:p1" } },
                { "address": at("t3"), "created_ms": 1, "cwd": "/code", "waiting": true, "labels": {} },
            ]);
            let asked = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
            let (hears, mut document, mut version, mut turn) = (asked.clone(), json!(layout), 3, 0);
            let listed = records.clone();
            let mut core = apc::with_test_rpc(move |request| {
                let (method, params) = (request["method"].as_str().unwrap(), &request["params"]);
                if params["name"] == LEASE { return Some(Ok(json!({}))); }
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
                        json!({})
                    }
                }))
            });
            std::sync::Arc::get_mut(&mut core).unwrap().hello = json!({ "core": { "id": "here" } });
            let live = records.as_array().unwrap().iter().map(|r| (r["address"].as_str().unwrap().to_owned(), r.clone())).collect();
            assert!(!fits(&layout, &core, machine, &live, &HashSet::new()));
            assert_eq!(repair(&core, machine).unwrap(), [""; 0]);
            assert_eq!(*asked.lock().unwrap(), [format!("terminal.kill {}", at("t2")), format!("terminal.recover {}", at("t1"))], "{machine}");
            let Ok((now, _)) = read(&core, machine, Duration::from_secs(5)) else { panic!("no layout") };
            assert_eq!((now.workspaces.len(), now.workspaces[0].name.as_deref(), now.closing.len()), (1, Some("shop"), 0));
        }
    }

    #[test]
    fn another_ones_lease_is_left_alone_until_it_ends() {
        for (expires, own, repairs) in [(10_000, false, false), (10_000, true, true), (-1_000, false, true), (3_600_000, false, true)] {
            let asked = std::sync::Arc::new(std::sync::Mutex::new(0));
            let hears = asked.clone();
            let mut lease = json!({ "owner": "other", "expires_ms": now_ms().saturating_add_signed(expires) });
            let mut core = apc::with_test_rpc(move |request| {
                if request["params"]["name"] != LEASE {
                    if request["method"] == "terminal.list" { *hears.lock().unwrap() += 1; }
                    return Some(Ok(json!({})));
                }
                if request["method"] == "doc.set" { lease = request["params"]["value"].clone(); }
                Some(Ok(json!({ "version": 1, "value": lease })))
            });
            std::sync::Arc::get_mut(&mut core).unwrap().hello = json!({ "core": { "id": "here" } });
            if own { core.call("doc.set", json!({ "name": LEASE, "value": { "owner": owner(&writer(&core)), "expires_ms": now_ms() + 9_000 } })).unwrap(); }
            repair(&core, "").unwrap();
            assert_eq!(*asked.lock().unwrap() == 1, repairs, "{expires} {own}");
        }
    }
}
