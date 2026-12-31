//! One framed connection to apollo-core through `apc connect`: JSON-RPC on
//! channel 0, terminal byte streams on their own channels.

use anyhow::{Context as _, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const HEADER: usize = 9;
const WSL_HELLO_TIMEOUT: Duration = Duration::from_secs(45);
pub const DATA: u8 = 0;
pub const CREDIT: u8 = 1;
pub const CLOSE: u8 = 2;
pub const RESIZE: u8 = 3;
pub const FOCUS: u8 = 4;
pub const FACTS: u8 = 5;
pub const AUTOMATIC_INPUT: u8 = 6;
const SIZE_CONTROL: u8 = 7;
const SNAPSHOT: u8 = 8;
pub const REATTACHED: u8 = 9;

pub enum Stream {
    Data(Vec<u8>),
    SizeControl { cols: u16, rows: u16, leads: bool },
    /// The next piece of the whole terminal (`Snapshot`), in place of what is shown.
    Snapshot(Vec<u8>),
    /// The program got so many more bytes of what was sent as DATA.
    Confirmed(u64),
    /// The line to its machine is back, for the time of this number, and the program got so many bytes
    /// in all. Core takes no more until it gets the same frame.
    Reattached { number: u32, received: u64 },
    /// The core ended the stream; the payload says why (e.g. the program exited).
    Closed(Value),
    /// The connection to the core dropped. The program is most likely still
    /// running (cores restart and their programs survive), so reattach later.
    Lost,
}

/// A terminal's snapshot as its pieces come: its length, then its bytes.
#[derive(Default)]
pub struct Snapshot(Vec<u8>);

impl Snapshot {
    /// The whole snapshot, with its last piece.
    pub fn push(&mut self, piece: &[u8]) -> Option<Vec<u8>> {
        self.0.extend_from_slice(piece);
        let length = u32::from_le_bytes(self.0.get(..4)?.try_into().unwrap()) as usize;
        if self.0.len() < 4 + length { return None; }
        let mut whole = std::mem::take(&mut self.0);
        whole.truncate(4 + length);
        whole.drain(..4);
        Some(whole)
    }

    /// Something else came before its end: the rest never does.
    pub fn cut(&mut self) {
        self.0 = Vec::new();
    }
}

/// Whether a terminal belongs to one window of Apollo TUI, which can share this core: it is a popup or
/// a helper there by its label, or something that is started it. The app never adopts, labels, resumes
/// or ends one. Any other label of Apollo TUI (`tui.`) is only a note.
pub fn of_apollo_tui(address: &str, live: &HashMap<String, Value>) -> bool {
    let mut at = address;
    // A chain is short; one that goes in a circle ends too.
    for _ in 0..32 {
        let Some(record) = live.get(at) else { return false };
        if record[OF_APOLLO_TUI] == true || has_tui_label(record) { return true; }
        let Some(parent) = record["parent"].as_str() else { return false };
        at = parent;
    }
    false
}

fn has_tui_label(record: &Value) -> bool {
    // A popup of the app is there too: that one ends, and can get a pane.
    apollo_layout::PRIVATE_LABELS.iter().filter(|label| label.starts_with("tui.")).any(|label| record["labels"][label].is_string())
}

/// In a live record: Apollo TUI's, by what started it, also when that isn't live any more.
pub const OF_APOLLO_TUI: &str = "of_apollo_tui";

// Keep inferred times separate from the core's raw status_ms exposed by terminals().
pub const AGENT_SINCE: &str = "agent_since";

pub fn status_word(report: &Value) -> &Value {
    report.get("state").unwrap_or(if report.is_string() { report } else { &Value::Null })
}

pub fn agent_since(record: &Value) -> Option<u64> {
    record[AGENT_SINCE].as_u64().or_else(|| record["status_ms"].as_u64()).filter(|&ms| ms > 0)
}

/// Event streams are lines; DATA frame boundaries can fall anywhere in a line.
#[derive(Default)]
pub struct EventLines {
    pending: Vec<u8>,
    /// The last event applied: older ones were in the snapshot.
    seq: u64,
    /// Every terminal the stream describes, in its order (schema/README.md, Events).
    terminals: Vec<Value>,
    /// Each terminal's highest `apollo.seen` among the label changes since the
    /// last `take_seen`: `terminals` keeps only the last, which may hide a
    /// write of ours under a later, lower one (wiki/Labels.md).
    seen: HashMap<String, u64>,
    /// A fresh snapshot replaced the terminals since the last `take_seen`.
    resynced: bool,
    /// Every machine this core added, as `machine.list` has them; none before the first snapshot.
    machines: Option<Vec<Value>>,
    /// Texts programs copied (OSC 52) since the last `take_copied`, with their terminals.
    copied: Vec<(String, String)>,
    /// This core's `id` and `name`: other cores call it so.
    core: Value,
    /// Apollo TUI's by what started them, once the core has forgotten the one that did.
    of_apollo_tui: HashSet<String>,
    /// Since the last `take_documents`.
    documents: Documents,
}

/// The layouts and the names of agents that changed, by machine, and the version that each has now.
#[derive(Default)]
pub struct Documents { pub layouts: HashMap<String, u64>, pub names: HashMap<String, u64> }

/// What a push changed.
#[derive(Default)]
pub struct Pushed {
    /// A layout changed, or the names of agents.
    pub docs: bool,
    /// Events were missed: read them again.
    pub missed: bool,
    pub terminals: bool,
    pub machines: bool,
}

impl EventLines {
    pub fn take_documents(&mut self) -> Documents { std::mem::take(&mut self.documents) }

    /// From the next subscription's reply, or null when there is none. What the core has forgotten stays known.
    pub fn again(mut self, snapshot: &Value) -> Self {
        self.note_apollo_tui(None);
        let mut lines = Self::new(snapshot);
        if snapshot.is_null() {
            (lines.of_apollo_tui, lines.core) = (self.of_apollo_tui, self.core);
        } else if lines.core["id"] == self.core["id"] {
            lines.of_apollo_tui = self.of_apollo_tui;
            for was in self.machines.iter().flatten() { lines.machine_renamed(was); }
        }
        lines
    }

    /// From `events.subscribe`'s reply: its `seq` and `terminals`.
    pub fn new(snapshot: &Value) -> Self {
        let terminals = snapshot["terminals"].as_array().cloned().unwrap_or_default();
        EventLines {
            seq: snapshot["seq"].as_u64().unwrap_or(0), terminals, resynced: true,
            machines: snapshot["machines"].as_array().cloned(), core: snapshot["core"].clone(), ..Default::default()
        }
    }

    /// The machines as `machine.list` puts them.
    pub fn machines(&self) -> Option<Value> {
        self.machines.as_ref().map(|machines| json!({ "machines": machines }))
    }

    pub fn has_copied(&self) -> bool {
        !self.copied.is_empty()
    }

    pub fn take_copied(&mut self) -> Vec<(String, String)> {
        std::mem::take(&mut self.copied)
    }

    /// The `apollo.seen` values that went by, and whether a snapshot replaced everything.
    pub fn take_seen(&mut self) -> (HashMap<String, u64>, bool) {
        (std::mem::take(&mut self.seen), std::mem::take(&mut self.resynced))
    }

    fn note_seen(&mut self, address: &Value, labels: &Value) {
        let (Some(address), Some(seen)) = (address.as_str(), labels["apollo.seen"].as_str().and_then(|s| s.parse::<u64>().ok())) else { return };
        let high = self.seen.entry(address.to_owned()).or_default();
        *high = (*high).max(seen);
    }

    /// The live terminals, as `terminal.list` puts them.
    pub fn live(&self) -> Value {
        let live: Vec<&Value> = self.terminals.iter().filter(|t| t["state"] == "live").collect();
        json!({ "terminals": live })
    }

    /// Parent references from cores may still use host names. All app
    /// consumers need the same addresses as the terminal records themselves.
    fn parent_of(&self, terminal: &Value) -> Option<String> {
        let parent = terminal["parent"].as_str()?;
        let Some((prefix, id)) = parent.split_once('/') else { return Some(parent.to_owned()) };
        if [self.core["id"].as_str(), self.core["name"].as_str()].contains(&Some(prefix)) { return Some(id.to_owned()); }
        let known = self.machines.iter().flatten();
        // Preserve normalized names before considering a core's host name.
        let machine = known.clone().find(|m| m["name"] == prefix || m["id"] == prefix)
            .or_else(|| {
                let mut hosts = known.filter(|m| m["host"] == prefix);
                match (hosts.next(), hosts.next()) {
                    (Some(machine), None) => Some(machine),
                    _ => None,
                }
            });
        Some(machine.and_then(|m| m["name"].as_str()).map_or_else(|| parent.to_owned(), |name| format!("{name}/{id}")))
    }

    /// Whether Apollo TUI started it, or something that did, also when that has ended.
    fn by_apollo_tui(&self, terminal: &Value, all: &HashMap<&str, &Value>) -> bool {
        let mut at = Some(terminal);
        for _ in 0..32 {
            let Some(record) = at else { return false };
            if record["address"].as_str().is_some_and(|a| self.of_apollo_tui.contains(a)) { return true; }
            at = self.parent_of(record).and_then(|p| all.get(p.as_str()).copied());
            if at.is_some_and(has_tui_label) { return true; }
        }
        false
    }

    fn by_address(&self) -> HashMap<&str, &Value> {
        self.terminals.iter().filter_map(|t| Some((t["address"].as_str()?, t))).collect()
    }

    /// Before terminals are forgotten: whose those are that they started (`of`: only what this one did).
    fn note_apollo_tui(&mut self, of: Option<&str>) {
        let all = self.by_address();
        let its: Vec<String> = self.terminals.iter().filter(|t| of.is_none_or(|of| self.parent_of(t).as_deref() == Some(of)))
            .filter(|t| self.by_apollo_tui(t, &all)).filter_map(|t| t["address"].as_str().map(str::to_owned)).collect();
        self.of_apollo_tui.extend(its);
    }

    /// A machine that is called something else now, or gone: its terminals have other addresses.
    fn machine_renamed(&mut self, was: &Value) {
        let Some(old) = was["name"].as_str() else { return };
        let now = self.machines.iter().flatten().find(|m| m["id"] == was["id"]).and_then(|m| m["name"].as_str()).map(str::to_owned);
        if now.as_deref() == Some(old) { return; }
        self.of_apollo_tui = std::mem::take(&mut self.of_apollo_tui).into_iter().filter_map(|a| match a.split_once('/') {
            Some((machine, id)) if machine == old => now.as_ref().map(|now| format!("{now}/{id}")),
            _ => Some(a),
        }).collect();
    }

    /// `live`, with what the app has to know of each beside the core's record.
    pub fn listed(&self) -> Value {
        let mut live = self.live();
        let all = self.by_address();
        for terminal in live["terminals"].as_array_mut().into_iter().flatten() {
            if self.by_apollo_tui(terminal, &all) { terminal[OF_APOLLO_TUI] = true.into(); }
            if let Some(parent) = self.parent_of(terminal) { terminal["parent"] = parent.into(); }
        }
        live
    }

    pub fn push(&mut self, bytes: &[u8]) -> Pushed {
        self.pending.extend_from_slice(bytes);
        let mut consumed = 0;
        let mut pushed = Pushed::default();
        let lines: Vec<Value> = self
            .pending
            .iter()
            .enumerate()
            .filter(|(_, b)| **b == b'\n')
            .map(|(i, _)| {
                let line = serde_json::from_slice::<Value>(&self.pending[consumed..i]).unwrap_or_default();
                consumed = i + 1;
                line
            })
            .collect();
        self.pending.drain(..consumed);
        for line in lines {
            let p = &line["params"];
            match line["method"].as_str() {
                Some("missed") => {
                    self.note_apollo_tui(None);
                    self.terminals = p["terminals"].as_array().cloned().unwrap_or_default();
                    self.seq = p["seq"].as_u64().unwrap_or(self.seq);
                    self.resynced = true;
                    if let Some(machines) = p["machines"].as_array() {
                        let before = self.machines.replace(machines.clone());
                        for was in before.iter().flatten() { self.machine_renamed(was); }
                    }
                    pushed = Pushed { docs: true, missed: true, terminals: true, machines: true };
                }
                Some("event") if p["seq"].as_u64().is_none_or(|s| s > self.seq) => {
                    self.seq = p["seq"].as_u64().unwrap_or(self.seq);
                    match p["type"].as_str() {
                        Some("doc") => {
                            let versions = match p["data"]["name"].as_str() {
                                Some(apollo_layout::DOCUMENT) => &mut self.documents.layouts,
                                Some(apollo_agents::names::DOCUMENT) => &mut self.documents.names,
                                _ => continue,
                            };
                            versions.insert(p["machine"].as_str().unwrap_or_default().to_owned(), p["data"]["version"].as_u64().unwrap_or_default());
                            pushed.docs = true;
                        }
                        Some("machine") => {
                            self.apply_machine(&p["data"]);
                            pushed.machines = true;
                        }
                        Some("effect") => self.note_effect(p),
                        _ => pushed.terminals |= self.apply(p),
                    }
                }
                _ => {}
            }
        }
        pushed
    }

    fn apply_machine(&mut self, record: &Value) {
        let machines = self.machines.get_or_insert_default();
        let at = machines.iter().position(|m| m["id"] == record["id"]);
        let was = at.map(|i| machines[i].clone());
        match at {
            _ if record["removed"] == true => machines.retain(|m| m["id"] != record["id"]),
            Some(i) => machines[i] = record.clone(),
            None => machines.push(record.clone()),
        }
        if let Some(was) = was { self.machine_renamed(&was); }
    }

    /// What a program did to the person's machine. Bells and notifications do nothing here, as in a pane.
    fn note_effect(&mut self, p: &Value) {
        use base64::Engine as _;
        let (Some(address), Some(data)) = (p["terminal"].as_str(), p["data"]["data"].as_str()) else { return };
        if p["data"]["kind"] != "clipboard" { return; }
        let text = base64::engine::general_purpose::STANDARD.decode(data).ok().and_then(|bytes| String::from_utf8(bytes).ok());
        self.copied.extend(text.map(|text| (address.to_owned(), text)));
    }

    /// One event's change to the terminal it names (schema/README.md, Events).
    fn apply(&mut self, p: &Value) -> bool {
        let (kind, address, data) = (p["type"].as_str().unwrap_or_default(), &p["terminal"], &p["data"]);
        if matches!(kind, "created" | "restarted" | "labels") {
            self.note_seen(address, &data["labels"]);
        }
        let at = self.terminals.iter().position(|t| &t["address"] == address);
        let whole = match kind {
            "created" | "restarted" => Some(data),
            "labels" => data.get("record"),
            _ => None,
        };
        if let Some(record) = whole {
            match at {
                Some(i) => {
                    let prev = &self.terminals[i];
                    let mut record = record.clone();
                    if kind == "labels"
                        && status_word(&prev["status"]) == status_word(&record["status"])
                        && let Some(since) = agent_since(prev)
                    {
                        record[AGENT_SINCE] = since.into();
                    }
                    self.terminals[i] = record;
                }
                None => self.terminals.push(record.clone()),
            }
            return true;
        }
        let Some(i) = at else { return false };
        if kind == "removed" {
            self.note_apollo_tui(address.as_str());
            self.terminals.remove(i);
            return true;
        }
        let t = &mut self.terminals[i];
        let mut set = |keys: &[&str]| keys.iter().for_each(|k| t[*k] = data[*k].clone());
        match kind {
            "finished" | "lost" => {
                set(&["reason", "exit_code", "signal", "finished_ms", "waiting", "missing_folder"]);
                t["state"] = if kind == "lost" { "live" } else { "finished" }.into();
                t["progress"] = Value::Null;
                if kind == "lost" {
                    t["pid"] = Value::Null;
                }
                t.as_object_mut().map(|r| (r.remove("foreground"), r.remove("agent")));
            }
            "status" => {
                let changed = status_word(&t["status"]) != status_word(&data["status"]);
                if let Some(ms) = data["status_ms"].as_u64().filter(|&ms| ms > 0) {
                    t[AGENT_SINCE] = ms.into();
                } else if changed {
                    t[AGENT_SINCE] = crate::model::now_ms().into();
                }
                for key in ["status", "records", "reported", "status_by"] { t[key] = data[key].clone(); }
            }
            "turn" => set(&["turn"]),
            "title" => set(&["title"]),
            "labels" => set(&["labels"]),
            "names" => t["names"] = data.clone(),
            "keep" => set(&["keep", "recovery", "waiting", "die_with_parent"]),
            // Until its folder is there again, if that is what it waits for.
            "waiting" => set(&["waiting", "missing_folder"]),
            "suspended" => set(&["suspended"]),
            // Not shown, and up to five a second: kept true, but no news.
            "progress" => {
                t["progress"] = if data["raw"] == "" { Value::Null } else { data.clone() };
                return false;
            }
            "size" => set(&["cols", "rows"]),
            "foreground" => t["foreground"] = data.clone(),
            // Null when none is in front any more, which comes before what is.
            "agent" => t["agent"] = data.clone(),
            _ => return false,
        }
        true
    }
}

#[derive(Default)]
struct Routes {
    closed: bool,
    replies: HashMap<u64, mpsc::Sender<Result<Value, Value>>>,
    streams: HashMap<u32, async_channel::Sender<Stream>>,
    /// Frames for a channel whose attach reply hasn't been handled yet.
    early: HashMap<u32, Vec<Stream>>,
}

impl Routes {
    /// A reply came. A stream that nobody waits for any more is closed: its core would hold it open.
    fn answered(&mut self, writer: &mpsc::Sender<Vec<u8>>, id: u64, result: Result<Value, Value>) {
        let Some(tx) = self.replies.remove(&id) else { return };
        if let Err(mpsc::SendError(Ok(late))) = tx.send(result)
            && let Some(channel) = late["channel"].as_u64()
        {
            self.discard(writer, channel as u32);
        }
    }

    fn discard(&mut self, writer: &mpsc::Sender<Vec<u8>>, channel: u32) {
        if let Some(stream) = self.streams.get(&channel) {
            stream.close();
        } else if !self.closed && !self.early.remove(&channel).is_some_and(|items| items.iter().any(|item| matches!(item, Stream::Closed(_)))) {
            // Discard frames already on the wire until CLOSE acknowledges the detach.
            let (discard, _) = async_channel::bounded(1);
            self.streams.insert(channel, discard);
        }
        let _ = writer.send(encode(channel, CLOSE, &[]));
    }
}

/// How long to wait for a call: longer than the core itself gives it, so that what became of a
/// start is always heard. When the core goes away the call ends at once.
fn patience(method: &str, params: &Value) -> Duration {
    let afar = params["on"].is_string() || params["terminal"].as_str().is_some_and(|t| t.contains('/'));
    Duration::from_secs(match method {
        // The core dials for 30 s, gives the other one 30 s, and 60 s more to a start.
        "terminal.run" | "terminal.recover" if afar => 125,
        "terminal.attach" | "terminal.keep" | "terminal.kill" if afar => 65,
        // 10 s for the program to start or end, and 10 s to save that.
        "terminal.run" | "terminal.recover" | "terminal.kill" => 25,
        // It waits up to 60 s for a person who types there, and until the program is quiet.
        "terminal.send" => 75,
        _ => 10,
    })
}

/// What a person reads when core says nothing: it may have done what it was asked for all the same.
pub const NO_ANSWER: &str = "apollo-core didn't answer in time. Look whether it was done before you try again";

/// The supported core API generation; a generation change requires a matching app update.
pub const GENERATION: u64 = 2;
/// What the app calls on the core: a core without one of them can't run it.
pub const USES: &[&str] = &[
    "events.subscribe", "server.status", "doc.get", "doc.set", "doc.list",
    "terminal.run", "terminal.list", "terminal.get", "terminal.read", "terminal.send", "terminal.interrupt", "terminal.label", "terminal.keep",
    "terminal.kill", "terminal.attach", "terminal.clear", "terminal.processes", "terminal.resume", "terminal.recover",
    "machine.list", "machine.add", "machine.connect", "machine.disconnect", "machine.update", "machine.rename", "machine.rm", "machine.exec",
    "file.stat", "file.list", "file.read", "file.write",
    // Through its command.
    "terminal.put", "terminal.rm",
];

#[derive(Debug)]
pub struct RpcError(pub Value);

impl RpcError {
    pub fn kind(&self) -> Option<&str> { self.0.pointer("/data/kind").and_then(Value::as_str) }
}
impl std::fmt::Display for RpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let message = self.0.get("message").and_then(Value::as_str).unwrap_or("core call failed");
        write!(f, "{message}")?;
        // Core's hint may only say "update apc there": always the command, which `outdated` finds again.
        if self.kind() == Some("needs_update") && let Some((machine, _)) = message.split_once("'s apc") {
            return write!(f, " (apc machine update {machine})");
        }
        if let Some(hint) = self.0.pointer("/data/hint").and_then(Value::as_str) { write!(f, " ({hint})")?; }
        Ok(())
    }
}
impl std::error::Error for RpcError {}

pub fn error_kind(error: &anyhow::Error) -> Option<&str> {
    error.downcast_ref::<RpcError>().and_then(RpcError::kind)
}

/// Whether core may have done all the same what this call asked: look before it is asked again.
pub fn is_unsure(error: &anyhow::Error) -> bool {
    let Some(no) = error.downcast_ref::<RpcError>() else { return true };
    matches!(no.kind(), None | Some("unavailable")) || error_data(error, "started") == Some("unknown")
}

/// The machine an error says to update apollo-core on.
pub fn outdated(error: &str) -> Option<&str> {
    let (_, name) = error.split_once("apc machine update ")?;
    name.split([')', ' ']).next().filter(|name| !name.is_empty())
}

/// More of what a failed call says (`cause`, `started`, `terminal`).
pub fn error_data<'a>(error: &'a anyhow::Error, key: &str) -> Option<&'a str> {
    error.downcast_ref::<RpcError>()?.0.pointer("/data")?.get(key)?.as_str()
}

/// Why a running core can't serve this app.
#[derive(Debug, Clone, PartialEq)]
pub enum Mismatch {
    /// Older than the oldest core this app works with: update the core.
    TooOld { have: String, need: String },
    /// A newer generation than this app speaks: update the app.
    Newer { generation: u64 },
    /// It lacks methods the app calls (an unusual build): update the core.
    Missing(Vec<String>),
}

/// The oldest core this app works with (distribution/core-version).
pub fn core_min() -> &'static str {
    include_str!("../distribution/core-version").trim()
}

fn semver(v: &str) -> (u64, u64, u64) {
    let mut p = v.trim().trim_start_matches("apollo-core ").split(['.', '-']).map(|n| n.parse::<u64>().unwrap_or(0));
    (p.next().unwrap_or(0), p.next().unwrap_or(0), p.next().unwrap_or(0))
}

/// Whether a core's hello says it can serve this app.
pub fn check(hello: &Value) -> Result<(), Mismatch> {
    let generation = hello.get("generation").and_then(Value::as_u64).unwrap_or(0);
    if generation > GENERATION {
        return Err(Mismatch::Newer { generation });
    }
    let have = hello.get("version").and_then(Value::as_str).unwrap_or("0.0.0").to_owned();
    if generation < GENERATION || semver(&have) < semver(core_min()) {
        return Err(Mismatch::TooOld { have, need: core_min().to_owned() });
    }
    let methods: Vec<&str> = hello.get("methods").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let missing: Vec<String> = USES.iter().filter(|m| !methods.contains(m)).map(|m| m.to_string()).collect();
    if missing.is_empty() { Ok(()) } else { Err(Mismatch::Missing(missing)) }
}

pub struct Core {
    /// What the core said when we connected (generation, version, methods).
    pub hello: Value,
    /// Frames for the writer thread: a core that stops reading never blocks the caller (the UI).
    writer: mpsc::Sender<Vec<u8>>,
    routes: Arc<Mutex<Routes>>,
    next_id: AtomicU64,
    child: Mutex<Child>,
    /// Closes when the connection to the core drops.
    lost: async_channel::Receiver<()>,
}

pub struct Attached {
    pub size_control: bool,
    /// How many bytes of DATA with this `input_id` the program got. None: its core doesn't count them.
    pub received: Option<u64>,
    pub channel: u32,
    pub stream: async_channel::Receiver<Stream>,
    pub terminal: Value,
    /// It is painted with snapshots, which have all there is; else with escape sequences.
    pub snapshots: bool,
    pub unclaimed: Unclaimed,
}

/// A stream nobody took yet. It is closed with this: its view can go while the core still answers.
#[derive(Default)]
pub struct Unclaimed(Option<(Arc<Mutex<Routes>>, mpsc::Sender<Vec<u8>>, u32)>);

impl Unclaimed {
    /// From now on `detach` closes it.
    pub fn claim(mut self) {
        self.0 = None;
    }
}

impl Drop for Unclaimed {
    fn drop(&mut self) {
        if let Some((routes, writer, channel)) = self.0.take() { routes.lock().unwrap().discard(&writer, channel); }
    }
}

fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

fn read_frame(r: &mut impl Read) -> Option<(u32, u8, Vec<u8>)> {
    let mut h = [0u8; HEADER];
    r.read_exact(&mut h).ok()?;
    let channel = u32::from_le_bytes(h[0..4].try_into().unwrap());
    let len = u32::from_le_bytes(h[5..9].try_into().unwrap()) as usize;
    let mut payload = vec![0; len];
    r.read_exact(&mut payload).ok()?;
    Some((channel, h[4], payload))
}

#[derive(Debug)]
pub struct ConnectError {
    pub message: String,
    /// The core's word for it.
    pub kind: String,
}

impl std::fmt::Display for ConnectError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}
impl std::error::Error for ConnectError {}

fn connect_error(stderr: &str) -> Option<ConnectError> {
    let reply: Value = serde_json::from_str(stderr.trim()).ok()?;
    let error = reply.get("error")?;
    let message = error.get("message")?.as_str()?;
    let kind = error["kind"].as_str().unwrap_or_default().to_owned();
    Some(ConnectError { kind, message: match error.get("hint").and_then(Value::as_str).filter(|s| !s.is_empty()) {
        Some(hint) => format!("{message}\n\n{hint}"),
        None => message.to_owned(),
    } })
}

fn read_hello(stdin: &mut impl Write, stdout: &mut impl BufRead) -> Result<Value> {
    stdin.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{\"framed\":true}}\n")?;
    let mut line = String::new();
    if stdout.read_line(&mut line)? == 0 {
        return Err(crate::logs::Known { message: "bad hello reply from core".into(), why: "it ended without an answer" }.into());
    }
    serde_json::from_str(&line).context("bad hello reply from core")
}

impl Core {
    /// Connects to the user's core (starting it if needed) and switches to framed mode.
    pub fn connect() -> Result<Arc<Core>> {
        Self::connect_with(&["connect"])
    }

    /// As a client of another machine's own core.
    pub fn connect_on(machine: &str) -> Result<Arc<Core>> {
        Self::connect_with(&["connect", "--on", machine])
    }

    fn connect_with(args: &[&str]) -> Result<Arc<Core>> {
        let mut child = crate::core_bin::command()
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .context("cannot run `apc connect`: is apollo-core installed?")?;
        let mut stderr = child.stderr.take().unwrap();
        let (error_tx, errors) = mpsc::channel();
        std::thread::Builder::new().name("apc-stderr".into()).spawn(move || {
            let mut captured = Vec::new();
            let mut buffer = [0u8; 4096];
            while let Ok(n) = stderr.read(&mut buffer) {
                if n == 0 { break; }
                captured.extend_from_slice(&buffer[..n.min(65536 - captured.len())]);
            }
            let _ = error_tx.send(String::from_utf8_lossy(&captured).into_owned());
        })?;
        let mut stdin = child.stdin.take().unwrap();
        let mut reader = BufReader::new(child.stdout.take().unwrap());
        let hello = if let Some(distro) = crate::wsl::active() {
            let (send, receive) = mpsc::channel();
            match std::thread::Builder::new().name("apc-wsl-hello".into()).spawn(move || {
                let result = read_hello(&mut stdin, &mut reader).map(|hello| (stdin, reader, hello));
                let _ = send.send(result);
            }) {
                Ok(_) => match receive.recv_timeout(WSL_HELLO_TIMEOUT) {
                    Ok(result) => result,
                    Err(mpsc::RecvTimeoutError::Timeout) => Err(ConnectError { kind: "timeout".into(), message: format!(
                        "apollo-core in WSL ({distro}) did not respond within {} seconds. Try again once the distribution is ready.",
                        WSL_HELLO_TIMEOUT.as_secs(),
                    ) }.into()),
                    Err(error) => Err(error.into()),
                },
                Err(error) => Err(error.into()),
            }
        } else {
            read_hello(&mut stdin, &mut reader).map(|hello| (stdin, reader, hello))
        };
        let (mut stdin, mut reader, hello) = match hello {
            Ok(connected) => connected,
            Err(error) => {
                let _ = child.kill();
                let _ = child.wait();
                if error.is::<ConnectError>() { return Err(error); }
                if let Some(error) = connect_error(&errors.recv_timeout(Duration::from_secs(1)).unwrap_or_default()) { return Err(error.into()); }
                return Err(error);
            }
        };
        if let Some(err) = hello.get("error") {
            bail!("core refused hello: {err}");
        }

        let (writer, frames) = mpsc::channel::<Vec<u8>>();
        std::thread::Builder::new().name("apc-writer".into()).spawn(move || {
            while let Ok(frame) = frames.recv() {
                if stdin.write_all(&frame).is_err() {
                    break;
                }
            }
        })?;

        let routes = Arc::new(Mutex::new(Routes::default()));
        let answers = writer.clone();
        let (lost_tx, lost) = async_channel::bounded::<()>(1);
        let core = Arc::new(Core {
            hello: hello.get("result").cloned().unwrap_or(Value::Null),
            writer,
            routes: routes.clone(),
            next_id: AtomicU64::new(1),
            child: Mutex::new(child),
            lost,
        });
        std::thread::Builder::new().name("apc-reader".into()).spawn(move || {
            let _lost_tx = lost_tx;
            while let Some((channel, kind, payload)) = read_frame(&mut reader) {
                let mut r = routes.lock().unwrap();
                if channel == 0 {
                    let Ok(msg) = serde_json::from_slice::<Value>(&payload) else { continue };
                    let Some(id) = msg.get("id").and_then(Value::as_u64) else { continue };
                    r.answered(&answers, id, match msg.get("error") {
                        Some(e) => Err(e.clone()),
                        None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
                    });
                    continue;
                }
                let item = match kind {
                    DATA => Stream::Data(payload),
                    SIZE_CONTROL if let [c0, c1, r0, r1, flags] = payload.as_slice() => Stream::SizeControl {
                        cols: u16::from_le_bytes([*c0, *c1]),
                        rows: u16::from_le_bytes([*r0, *r1]),
                        leads: flags & 1 != 0,
                    },
                    SNAPSHOT => Stream::Snapshot(payload),
                    CREDIT if let Ok(bytes) = payload.as_slice().try_into() => Stream::Confirmed(u32::from_le_bytes(bytes).into()),
                    REATTACHED if let Some((number, received)) = payload.split_first_chunk() && let Ok(received) = received.try_into() => {
                        Stream::Reattached { number: u32::from_le_bytes(*number), received: u64::from_le_bytes(received) }
                    }
                    CLOSE => Stream::Closed(serde_json::from_slice(&payload).unwrap_or(Value::Null)),
                    _ => continue,
                };
                let closing = matches!(item, Stream::Closed(_));
                match r.streams.get(&channel) {
                    Some(tx) => {
                        let _ = tx.try_send(item);
                    }
                    None => r.early.entry(channel).or_default().push(item),
                }
                if closing {
                    r.streams.remove(&channel);
                }
            }
            // The core went away: tell every pane, and fail calls still waiting.
            let mut r = routes.lock().unwrap();
            r.closed = true;
            for (_, tx) in r.streams.drain() {
                let _ = tx.try_send(Stream::Lost);
            }
            for (_, tx) in r.replies.drain() {
                let _ = tx.send(Err(json!({"message": "lost the core"})));
            }
        })?;
        crate::wsl::keep_awake(true);
        Ok(core)
    }

    /// Resolves once the connection to the core is gone.
    pub async fn closed(&self) {
        let _ = self.lost.recv().await;
    }

    pub fn gone(&self) -> bool { self.lost.is_closed() }

    #[cfg(test)]
    pub(crate) fn lose(&self) { self.lost.close(); }

    pub fn send(&self, channel: u32, kind: u8, payload: &[u8]) {
        let _ = self.writer.send(encode(channel, kind, payload));
    }

    pub fn call(&self, method: &str, params: Value) -> Result<Value> {
        let patience = patience(method, &params);
        self.call_timeout(method, params, patience)
    }

    pub fn call_timeout(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        let unanswered = |why| anyhow::Error::new(crate::logs::Known { message: format!("{method}: {why}"), why });
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = mpsc::channel();
        {
            let mut routes = self.routes.lock().unwrap();
            if routes.closed { return Err(unanswered("lost the core")); }
            routes.replies.insert(id, tx);
        }
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(0, DATA, req.to_string().as_bytes());
        let reply = rx.recv_timeout(timeout).or_else(|_| {
            // Replies are sent under this lock: from here on there is one now, or it finds nobody.
            let mut routes = self.routes.lock().unwrap();
            let reply = rx.try_recv();
            drop(rx);
            // Only a stream has to be known when it comes late.
            if !matches!(method, "terminal.attach" | "events.subscribe") { routes.replies.remove(&id); }
            reply
        });
        match reply {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(e)) => Err(anyhow::Error::new(RpcError(e)).context(method.to_owned())),
            Err(_) => Err(anyhow::Error::new(crate::logs::Known { message: NO_ANSWER.into(), why: "no reply from core" })),
        }
    }

    /// What a path is on another machine (`file.stat`); none when it could not be looked at.
    pub fn stat(&self, on: &str, path: &str) -> Option<Value> {
        self.call("file.stat", json!({"path": path, "on": on})).ok()
    }

    /// What a terminal adds to the environment of the core it starts on, for the program and
    /// every helper it starts.
    pub fn terminal_env() -> Value {
        // The core tells programs this name, also when they ask the terminal itself (XTVERSION). They
        // don't know Apollo, so it is the name of a terminal that can do the same: images, marked
        // links, the kitty keyboard. Not `ghostty`: there, Claude Code opens links on a plain click.
        json!({
            "TERM": "xterm-256color",
            "COLORTERM": "truecolor",
            "TERM_PROGRAM": "kitty",
            "TERM_PROGRAM_VERSION": concat!("apollo ", env!("CARGO_PKG_VERSION")),
        })
    }

    /// Starts a program in a new core terminal and returns its address (`tN`).
    /// Starts a terminal, here or on another machine (`on`: its name in `apc machine ls`).
    #[cfg(test)]
    pub fn run(&self, argv: Vec<String>, cwd: Option<String>, labels: Value, on: Option<&str>, size: Option<(u16, u16)>, display: Value) -> Result<String> {
        self.run_with(argv, cwd, labels, on, size, display, json!({}))
    }

    /// `more`: `env` for this program alone, and `keep` when a lost one stays gone.
    #[allow(clippy::too_many_arguments)]
    pub fn run_with(&self, argv: Vec<String>, cwd: Option<String>, labels: Value, on: Option<&str>, size: Option<(u16, u16)>, display: Value, more: Value) -> Result<String> {
        let mut params = json!({
            "argv": argv, "cwd": cwd, "env": Self::terminal_env(), "labels": labels, "on": on, "keep": true, "display": display,
            // The person's own program, never a template of that name.
            "literal": true,
            // Of a tmux or screen the core was started in: programs would think they run in one,
            // and Claude Code stops showing images there.
            "unset_env": ["TMUX", "TMUX_PANE", "STY"],
        });
        if let Some((cols, rows)) = size {
            params["size"] = json!({"cols": cols, "rows": rows});
        }
        if let Some(mb) = crate::vt::history_mb() {
            params["history_mb"] = mb.into();
        }
        let op = params["labels"]["apollo.op"].clone();
        for (name, value) in more["env"].as_object().into_iter().flatten() { params["env"][name] = value.clone(); }
        if let Some(keep) = more.get("keep") { params["keep"] = keep.clone(); }
        let r = match self.call("terminal.run", params) {
            // The program may be running: use its terminal rather than start a second one.
            Err(e) if is_unsure(&e) => match error_data(&e, "terminal") {
                Some(address) => self.call("terminal.get", json!({"terminal": address}))?,
                None if op.is_string() => {
                    let of_it = self.call("terminal.list", json!({"labels": {"apollo.op": op}, "on": on})).unwrap_or_default();
                    match of_it["terminals"].get(0) { Some(terminal) => terminal.clone(), None => return Err(e) }
                }
                None => return Err(e),
            },
            r => r?,
        };
        r.get("address")
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("terminal.run returned no address: {r}"))
    }

    /// One subscription includes local and forwarded remote events.
    /// The event stream, and its snapshot (`seq`, `terminals`, `machines`) to apply it to.
    pub fn subscribe(&self) -> Result<(u32, async_channel::Receiver<Stream>, Value)> {
        let mut result = self.call("events.subscribe", json!({"machines": true, "effects": true}))?;
        result["core"] = self.hello["core"].clone();
        let channel = result["channel"].as_u64().ok_or_else(|| anyhow!("subscription returned no channel"))? as u32;
        let (tx, rx) = async_channel::unbounded();
        let mut r = self.routes.lock().unwrap();
        for item in r.early.remove(&channel).unwrap_or_default() { let _ = tx.try_send(item); }
        r.streams.insert(channel, tx);
        drop(r);
        self.credit(channel, 1024 * 1024);
        Ok((channel, rx, result))
    }

    /// Every core sizes its terminals. A test's stand-in without a hello leaves that to the view.
    pub fn sizes(&self) -> bool {
        !cfg!(test) || !self.hello.is_null()
    }

    /// `snapshots`: painted with the whole terminal where its core has the app's Ghostty. `input_id`:
    /// the view's own, by which core counts what it types.
    pub fn attach(&self, terminal: &str, cols: u16, rows: u16, display: Value, resumed: bool, snapshots: bool, input_id: &str) -> Result<Attached> {
        let mut params = json!({"terminal": terminal, "cols": cols, "rows": rows, "history": 2000, "display": display, "input_id": input_id, "size_control": true, "resumed": resumed});
        if snapshots {
            // The terminal's own core compares: another machine can have another one than this.
            params["paint"] = "snapshot".into();
            params["codec"] = crate::vt::snapshot_codec().into();
        }
        let result = self.call("terminal.attach", params)?;
        let channel = result["channel"].as_u64().ok_or_else(|| anyhow!("attach returned no channel"))? as u32;
        let (tx, rx) = async_channel::unbounded();
        let mut r = self.routes.lock().unwrap();
        let mut closed = r.closed;
        for item in r.early.remove(&channel).unwrap_or_default() {
            closed |= matches!(item, Stream::Closed(_));
            let _ = tx.try_send(item);
        }
        if !closed {
            r.streams.insert(channel, tx);
        }
        let unclaimed = Unclaimed(Some((self.routes.clone(), self.writer.clone(), channel)));
        Ok(Attached { unclaimed, channel, received: result["input_received"].as_u64(), stream: rx, terminal: result["terminal"].clone(), size_control: result["size_control"] == true, snapshots: result["paint"] == "snapshot" })
    }

    pub fn input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.send(channel, DATA, bytes);
        }
    }

    /// What the terminal itself answers is not typing.
    pub fn automatic_input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.send(channel, AUTOMATIC_INPUT, bytes);
        }
    }

    pub fn credit(&self, channel: u32, n: usize) {
        self.send(channel, CREDIT, &(n as u32).to_le_bytes());
    }

    pub fn resize(&self, channel: u32, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend(rows.to_le_bytes());
        self.send(channel, RESIZE, &p);
    }

    /// This viewer's display facts changed (colors, cell size): the core
    /// answers the program's queries with them.
    pub fn facts(&self, channel: u32, display: &Value) {
        self.send(channel, FACTS, display.to_string().as_bytes());
    }

    pub fn focus(&self, channel: u32, focused: bool) {
        self.send(channel, FOCUS, &[focused as u8]);
    }

    pub fn detach(&self, channel: u32) {
        self.routes.lock().unwrap().discard(&self.writer, channel);
    }
}

impl Drop for Core {
    fn drop(&mut self) {
        if let Ok(mut child) = self.child.lock() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

/// A core that is never there, for tests that open the window: every call
/// fails at once, and it never reports the loss (so nothing reconnects).
#[cfg(test)]
pub fn offline() -> Arc<Core> {
    test_core(true).0
}

#[cfg(test)]
pub(crate) fn test_core(closed: bool) -> (Arc<Core>, mpsc::Receiver<Vec<u8>>) {
    let (writer, frames) = mpsc::channel();
    let (lost_tx, lost) = async_channel::bounded(1);
    std::mem::forget(lost_tx);
    let child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let core = Arc::new(Core {
        hello: Value::Null,
        writer,
        routes: Arc::new(Mutex::new(Routes { closed, ..Default::default() })),
        next_id: AtomicU64::new(1),
        child: Mutex::new(child),
        lost,
    });
    (core, frames)
}

#[cfg(test)]
pub fn with_test_rpc(rpc: impl FnMut(Value) -> Option<std::result::Result<Value, Value>> + Send + 'static) -> Arc<Core> {
    with_test_closes(rpc, |_| {})
}

/// What `with_test_rpc` keeps, by machine and name, with the version. A test with a window has its own process.
#[cfg(test)]
pub static TEST_DOCUMENTS: Mutex<std::collections::BTreeMap<(String, String), (u64, Value)>> = Mutex::new(std::collections::BTreeMap::new());

/// As `with_test_rpc`; `closed` hears of each stream the app closes.
#[cfg(test)]
pub fn with_test_closes(rpc: impl FnMut(Value) -> Option<std::result::Result<Value, Value>> + Send + 'static, mut closed: impl FnMut(u32) + Send + 'static) -> Arc<Core> {
    with_test_frames(move |frame| if frame[4] == CLOSE { closed(u32::from_le_bytes(frame[..4].try_into().unwrap())); }, rpc)
}

/// As `with_test_rpc`; `sent` gets every frame.
#[cfg(test)]
pub fn with_test_frames(mut sent: impl FnMut(Vec<u8>) + Send + 'static, mut rpc: impl FnMut(Value) -> Option<std::result::Result<Value, Value>> + Send + 'static) -> Arc<Core> {
    let (core, frames) = test_core(false);
    let (routes, writer) = (core.routes.clone(), mpsc::channel().0);
    std::thread::spawn(move || {
        for frame in frames {
            sent(frame.clone());
            if frame[..5] != [0, 0, 0, 0, DATA] { continue; }
            let request: Value = serde_json::from_slice(&frame[HEADER..]).unwrap();
            let id = request["id"].as_u64().unwrap();
            let (method, params) = (request["method"].clone(), request["params"].clone());
            let result = rpc(request).map(|result| match (method.as_str(), result) {
                // Documents are kept, unless the test answers itself.
                (Some(method @ ("doc.get" | "doc.set")), Ok(answer)) if answer.get("version").is_none() => {
                    let of = |name: &str| params[name].as_str().unwrap_or_default().to_owned();
                    let mut documents = TEST_DOCUMENTS.lock().unwrap();
                    let (version, value) = documents.entry((of("on"), of("name"))).or_insert((params["version"].as_u64().unwrap_or_default(), Value::Null));
                    if method == "doc.set" { (*version, *value) = (*version + 1, params["value"].clone()); }
                    Ok(json!({ "version": *version, "value": value.clone() }))
                }
                (_, result) => result,
            });
            if let Some(result) = result { routes.lock().unwrap().answered(&writer, id, result); }
        }
    });
    core
}

/// A core for pictures of the window (window/look.rs): `answer` gets every call, and may put
/// bytes on a stream before it answers.
#[cfg(test)]
pub(crate) fn stand_in(hello: Value, mut answer: impl FnMut(&str, &Value, &mut dyn FnMut(u32, Vec<u8>)) -> std::result::Result<Value, Value> + Send + 'static) -> Arc<Core> {
    let (mut core, frames) = test_core(false);
    Arc::get_mut(&mut core).unwrap().hello = hello;
    let (routes, writer) = (core.routes.clone(), mpsc::channel().0);
    std::thread::spawn(move || {
        for frame in frames {
            if frame[..5] != [0, 0, 0, 0, DATA] { continue; }
            let request: Value = serde_json::from_slice(&frame[HEADER..]).unwrap();
            let result = answer(request["method"].as_str().unwrap(), &request["params"], &mut |channel, bytes| {
                let mut routes = routes.lock().unwrap();
                match routes.streams.get(&channel) {
                    Some(stream) => drop(stream.try_send(Stream::Data(bytes))),
                    None => routes.early.entry(channel).or_default().push(Stream::Data(bytes)),
                }
            });
            routes.lock().unwrap().answered(&writer, request["id"].as_u64().unwrap(), result);
        }
    });
    core
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn startup_errors_keep_the_cores_message_and_recovery_hint() {
        let stderr = json!({"error": {
            "kind": "unavailable", "message": "the core pipe cannot be accessed",
            "hint": "stop it with apc server stop in an elevated terminal"
        }}).to_string();
        assert_eq!(connect_error(&stderr).unwrap().to_string(), "the core pipe cannot be accessed\n\nstop it with apc server stop in an elevated terminal");
        assert!(connect_error("not JSON").is_none());
    }

    #[test]
    fn the_event_stream_keeps_the_terminals_as_the_core_has_them() {
        let event = |seq: u64, kind: &str, t: &str, data: Value| {
            format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": kind, "terminal": t, "data": data}}))
        };
        let rec = |a: &str| json!({"address": a, "state": "live", "title": "", "labels": {}, "status": null});
        let mut lines = EventLines::new(&json!({"seq": 5, "terminals": [rec("t1")]}));
        let addresses = |l: &EventLines| l.live()["terminals"].as_array().unwrap().iter().map(|t| t["address"].as_str().unwrap().to_owned()).collect::<Vec<_>>();
        assert_eq!(addresses(&lines), ["t1"]);
        assert!(!lines.push(event(5, "title", "t1", json!({"title": "old"})).as_bytes()).terminals, "not newer than the snapshot");
        let got = lines.push(format!("{}{}", event(6, "created", "t2", rec("t2")), event(7, "title", "t1", json!({"title": "hi"}))).as_bytes());
        assert!(got.terminals && !got.docs);
        assert_eq!(addresses(&lines), ["t1", "t2"]);
        assert_eq!(lines.live()["terminals"][0]["title"], "hi");
        lines.push(event(8, "status", "t2", json!({"status": {"state": "working"}, "records": {}, "reported": true})).as_bytes());
        lines.push(event(9, "foreground", "t2", json!({"pid": 7, "name": "vim", "argv": ["vim"], "cwd": "/src"})).as_bytes());
        assert_eq!(lines.live()["terminals"][1]["status"]["state"], "working");
        assert_eq!(lines.live()["terminals"][1]["foreground"]["cwd"], "/src");
        lines.push(event(10, "finished", "t1", json!({"reason": "exited", "exit_code": 0, "signal": null, "finished_ms": 1})).as_bytes());
        assert_eq!(addresses(&lines), ["t2"], "finished: no longer live");
        lines.push(event(11, "removed", "t2", json!({})).as_bytes());
        assert!(addresses(&lines).is_empty());
        let missed = format!("{}\n", json!({"method": "missed", "params": {"seq": 20, "terminals": [rec("t9")]}}));
        let got = lines.push(missed.as_bytes());
        assert!(got.terminals && got.docs, "missed: everything again");
        assert_eq!(addresses(&lines), ["t9"]);
        assert!(lines.push(format!("{}\n", json!({"method": "event", "params": {"seq": 21, "type": "doc", "machine": "box", "data": {"name": apollo_layout::DOCUMENT, "version": 4}}})).as_bytes()).docs);
        assert_eq!(lines.take_documents().layouts, HashMap::from([("box".to_owned(), 4)]));
        let doc = |seq: u64, name: &str| format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": "doc", "data": {"name": name, "version": 9}}}));
        assert!(lines.push(doc(22, "apollo.names").as_bytes()).docs);
        let told = lines.take_documents();
        assert_eq!((told.names, told.layouts.len()), (HashMap::from([(String::new(), 9)]), 0));
        assert!(!lines.push(doc(23, "another").as_bytes()).docs);
    }

    #[test]
    fn a_snapshot_comes_in_pieces_of_any_size() {
        let whole = [&5u32.to_le_bytes()[..], b"hello"].concat();
        for size in 1..=whole.len() {
            let mut snapshot = Snapshot::default();
            for round in 0..2 {
                let got: Vec<_> = whole.chunks(size).map(|piece| snapshot.push(piece)).collect();
                assert_eq!(got.iter().flatten().collect::<Vec<_>>(), [b"hello"], "pieces of {size}, round {round}");
                assert!(got.last().unwrap().is_some());
            }
        }
        let mut snapshot = Snapshot::default();
        assert_eq!(snapshot.push(&whole[..7]), None);
        snapshot.cut();
        assert_eq!(snapshot.push(&whole).as_deref(), Some(&b"hello"[..]), "what was cut short is not in the next one");
    }

    #[test]
    fn the_event_stream_has_all_a_core_tells_of_a_terminal() {
        let mut lines = EventLines::new(&json!({"seq": 0, "terminals": [{"address": "t1", "state": "live", "pid": 7, "foreground": {"pid": 7}}]}));
        let mut seq = 0;
        let mut tell = |lines: &mut EventLines, kind: &str, data: Value| {
            seq += 1;
            lines.push(format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": kind, "terminal": "t1", "data": data}})).as_bytes()).terminals
        };
        assert!(tell(&mut lines, "status", json!({"status": {"state": "working"}, "records": {}, "reported": true, "status_ms": 5, "status_by": "hook"})));
        assert_eq!(lines.terminals[0]["status_by"], "hook");
        // The agent that core finds, which goes before what is in front does.
        assert!(tell(&mut lines, "agent", json!({"kind": "amp", "pid": 7, "started_ms": 1, "conversation": null})));
        assert_eq!(lines.terminals[0]["agent"]["kind"], "amp");
        assert!(tell(&mut lines, "agent", Value::Null));
        assert_eq!(lines.terminals[0].get("agent"), Some(&Value::Null));
        assert!(tell(&mut lines, "suspended", json!({"suspended": true})));
        assert_eq!((&lines.terminals[0]["suspended"], &lines.terminals[0]["status"]["state"]), (&json!(true), &json!("working")));
        assert!(!tell(&mut lines, "progress", json!({"state": "normal", "percent": 40, "raw": "4;1;40"})), "not shown");
        assert_eq!(lines.terminals[0]["progress"]["percent"], 40);
        assert!(!tell(&mut lines, "progress", json!({"state": "none", "raw": ""})));
        assert_eq!(lines.terminals[0]["progress"], Value::Null);
        assert!(tell(&mut lines, "keep", json!({"keep": true, "recovery": "manual", "waiting": false, "die_with_parent": true})));
        assert_eq!((&lines.terminals[0]["recovery"], &lines.terminals[0]["die_with_parent"]), (&json!("manual"), &json!(true)));
        assert!(tell(&mut lines, "lost", json!({"reason": "signaled", "exit_code": null, "signal": 9, "finished_ms": null, "waiting": true})));
        let lost = &lines.live()["terminals"][0];
        assert_eq!((&lost["waiting"], &lost["pid"], lost.get("foreground")), (&json!(true), &Value::Null, None));
        assert!(tell(&mut lines, "waiting", json!({"waiting": true, "missing_folder": "/gone"})));
        assert_eq!(lines.live()["terminals"][0]["missing_folder"], "/gone");
        assert!(tell(&mut lines, "waiting", json!({"waiting": false})));
        assert_eq!((&lines.terminals[0]["waiting"], &lines.terminals[0]["missing_folder"]), (&json!(false), &Value::Null));
        assert!(!lines.push(b"{\"method\":\"heartbeat\",\"params\":{\"seq\":99}}\n").terminals);
        assert!(tell(&mut lines, "title", json!({"title": "on"})), "a heartbeat is no event");
    }

    #[test]
    fn machines_come_from_the_event_stream() {
        let machine = |id: &str, state: &str| json!({"id": id, "name": format!("{id}-name"), "state": state});
        let event = |seq: u64, data: Value| format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": "machine", "data": data}}));
        assert_eq!(EventLines::default().machines(), None, "nobody knows yet: none may go");
        let mut lines = EventLines::new(&json!({"seq": 1, "terminals": [], "machines": [machine("a", "connecting")]}));
        assert_eq!(lines.machines(), Some(json!({"machines": [machine("a", "connecting")]})), "as machine.list has them");
        let pushed = lines.push(format!("{}{}", event(2, machine("a", "connected")), event(3, machine("b", "connecting"))).as_bytes());
        assert!(pushed.machines && !pushed.terminals && !pushed.docs);
        assert_eq!(lines.machines(), Some(json!({"machines": [machine("a", "connected"), machine("b", "connecting")]})));
        assert!(lines.push(event(4, json!({"id": "a", "name": "a-name", "removed": true})).as_bytes()).machines);
        assert_eq!(lines.machines(), Some(json!({"machines": [machine("b", "connecting")]})));
        let missed = json!({"method": "missed", "params": {"seq": 9, "terminals": [], "machines": []}});
        assert!(lines.push(format!("{missed}\n").as_bytes()).machines);
        assert_eq!(lines.machines(), Some(json!({"machines": []})));
    }

    #[test]
    fn only_a_copy_is_taken_from_what_programs_do_to_the_machine() {
        let effect = |seq: u64, data: Value| format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": "effect", "terminal": "t1", "data": data}}));
        let mut lines = EventLines::new(&json!({"seq": 0, "terminals": []}));
        let all = [json!({"kind": "bell"}), json!({"kind": "notify", "body": "done"}), json!({"kind": "clipboard", "too_big": true}), json!({"kind": "clipboard", "data": "aGk="})];
        for (i, data) in all.into_iter().enumerate() {
            let pushed = lines.push(effect(i as u64 + 1, data).as_bytes());
            assert!(!pushed.terminals && !pushed.docs && !pushed.machines);
        }
        assert_eq!(lines.take_copied(), [("t1".to_owned(), "hi".to_owned())]);
        assert!(lines.take_copied().is_empty(), "once");
    }

    #[test]
    fn what_apollo_tui_started_is_its_own() {
        let live = [
            ("t1", json!({"labels": {"tui.helper": "3"}})),
            ("t2", json!({"parent": "t1", "labels": {"apollo.space": "s"}})),
            ("box/t3", json!({"parent": "t2"})),
            ("t4", json!({"labels": {"apollo.space": "s"}, "parent": null})),
            ("t5", json!({"parent": "t4", "labels": {"tui.import": "work/w1", "tui.import.run": "x", "tui.window": "1", "apollo.popup": "1"}})),
            ("t6", json!({"parent": "t7"})),
            ("t7", json!({"parent": "t6"})),
        ].into_iter().map(|(address, record)| (address.to_owned(), record)).collect();
        let its: Vec<_> = ["t1", "t2", "box/t3", "t4", "t5", "t6", "t9"].into_iter().filter(|a| of_apollo_tui(a, &live)).collect();
        assert_eq!(its, ["t1", "t2", "box/t3"]);
    }

    #[test]
    fn what_apollo_tui_started_stays_its_own_after_the_one_that_started_it() {
        let record = |address: &str, state: &str, parent: &str, labels: Value| json!({"address": address, "state": state, "parent": parent, "labels": labels});
        let lines = EventLines::new(&json!({"core": {"name": "here"}, "terminals": [
            record("t1", "finished", "", json!({"tui.popup": "3"})),
            record("t2", "live", "t1", json!({})),
            record("t3", "finished", "here/t2", json!({})),
            record("t4", "live", "t3", json!({})),
            record("t5", "finished", "", json!({"apollo.space": "s"})),
            record("t6", "live", "t5", json!({})),
        ]}));
        let listed = lines.listed();
        let live: HashMap<_, _> = listed["terminals"].as_array().unwrap().iter().map(|t| (t["address"].as_str().unwrap().to_owned(), t.clone())).collect();
        assert_eq!(["t2", "t4", "t6"].map(|t| of_apollo_tui(t, &live)), [true, true, false]);
    }

    #[test]
    fn whose_a_terminal_is_stays_known_when_its_starter_goes_in_the_same_news() {
        let record = |address: &str, parent: &str, labels: Value| json!({"address": address, "state": "live", "parent": parent, "labels": labels});
        let event = |seq: u64, kind: &str, address: &str, data: Value| format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": kind, "terminal": address, "data": data}}));
        let machine = |name: &str| json!({"id": "m1", "name": name, "host": "mac"});
        let snapshot = |terminals: Value, name: &str| json!({"core": {"id": "c1", "name": "here"}, "machines": [machine(name)], "terminals": terminals});
        let its = |lines: &EventLines| {
            let live: HashMap<_, _> = lines.listed()["terminals"].as_array().unwrap().iter().map(|t| (t["address"].as_str().unwrap().to_owned(), t.clone())).collect();
            let mut its: Vec<_> = live.keys().filter(|a| of_apollo_tui(a, &live)).cloned().collect();
            its.sort();
            its
        };
        let tui = json!({"tui.popup": "1"});
        for machine_of in ["", "box/"] {
            let on = |id: &str| format!("{machine_of}{id}");
            // As its own core names the parent.
            let by = |id: &str| if machine_of.is_empty() { id.to_owned() } else { format!("mac/{id}") };
            let mut lines = EventLines::new(&snapshot(json!([record(&on("t1"), "", tui.clone())]), "box"));
            lines.push([
                event(1, "created", &on("t2"), record(&on("t2"), &by("t1"), json!({}))),
                event(2, "created", &on("t3"), record(&on("t3"), &by("t2"), json!({}))),
                event(3, "created", &on("t4"), record(&on("t4"), "", json!({}))),
                event(4, "created", &on("t5"), record(&on("t5"), &by("t4"), json!({}))),
                event(5, "removed", &on("t1"), json!({})), event(6, "removed", &on("t2"), json!({})), event(7, "removed", &on("t4"), json!({})),
            ].concat().as_bytes());
            assert_eq!(its(&lines), [on("t3")], "also what a helper of it started");
            // The core has it from now on without the ones that started it.
            let left = json!([record(&on("t3"), &by("t2"), json!({})), record(&on("t5"), &by("t4"), json!({}))]);
            lines.push(format!("{}\n", json!({"method": "missed", "params": {"seq": 9, "terminals": left}})).as_bytes());
            assert_eq!(its(&lines), [on("t3")]);
            let mut lines = lines.again(&Value::Null).again(&snapshot(left.clone(), "box"));
            assert_eq!(its(&lines), [on("t3")], "after a new connection too");
            if machine_of.is_empty() {
                assert!(its(&lines.again(&json!({"core": {"id": "c2"}, "terminals": left}))).is_empty(), "another core has other terminals");
                continue;
            }
            // Core gives a renamed machine's terminals other addresses, then tells of the machine.
            lines.push([event(10, "removed", "box/t3", json!({})), event(11, "created", "den/t3", record("den/t3", "den/t2", json!({})))].concat().as_bytes());
            lines.push(event(12, "machine", "", machine("den")).as_bytes());
            assert_eq!(its(&lines), ["den/t3"]);
            let lines = lines.again(&snapshot(json!([record("hut/t3", "hut/t2", json!({}))]), "hut"));
            assert_eq!(its(&lines), ["hut/t3"], "also a name it got while nobody listened");
        }
    }

    #[test]
    fn an_attach_asks_for_a_snapshot_its_own_ghostty_can_read() {
        for (wanted, given) in [(true, "snapshot"), (true, "ansi"), (false, "ansi")] {
            let (tx, rx) = mpsc::channel();
            let core = with_test_rpc(move |request| {
                tx.send(request["params"].clone()).unwrap();
                Some(Ok(json!({"channel": 3, "terminal": {}, "size_control": false, "paint": given})))
            });
            let attached = core.attach("box/t1", 80, 24, json!({"graphics": true}), false, wanted, "view").unwrap();
            let asked = rx.recv().unwrap();
            assert_eq!(attached.snapshots, given == "snapshot");
            assert_eq!(asked["codec"].as_str(), wanted.then_some(crate::vt::snapshot_codec()));
            assert_eq!(asked["paint"].as_str(), wanted.then_some("snapshot"));
        }
    }

    #[test]
    fn agent_times_follow_state_words_and_support_older_cores() {
        let mut lines = EventLines::new(&json!({"terminals": [
            {"address": "t1", "state": "live", "status": {"state": "working"}, "status_ms": 123},
            {"address": "remote/t1", "state": "live", "status": {"state": "working"}}
        ]}));
        assert_eq!(agent_since(&lines.terminals[0]), Some(123));
        assert_eq!(agent_since(&lines.terminals[1]), None);

        let status = |lines: &mut EventLines, address: &str, data: Value| {
            assert!(lines.apply(&json!({"terminal": address, "type": "status", "data": data})));
        };
        status(&mut lines, "t1", json!({"status": {"state": "working", "app": "pi"}}));
        assert_eq!(agent_since(&lines.terminals[0]), Some(123));
        status(&mut lines, "t1", json!({"status": {"state": "idle"}, "status_ms": 456}));
        assert_eq!(agent_since(&lines.terminals[0]), Some(456));
        status(&mut lines, "remote/t1", json!({"status": {"state": "blocked"}}));
        let observed = agent_since(&lines.terminals[1]).unwrap();
        assert!(observed > 0);
        assert!(lines.apply(&json!({"terminal": "remote/t1", "type": "labels", "data": {
            "record": {"address": "remote/t1", "state": "live", "status": {"state": "blocked"}, "labels": {"apollo.seen": "1"}}
        }})));
        assert_eq!(agent_since(&lines.terminals[1]), Some(observed));
        assert!(lines.apply(&json!({"terminal": "t1", "type": "labels", "data": {
            "record": {"address": "t1", "state": "live", "status": {"state": "idle"}, "status_ms": 455, "labels": {"apollo.seen": "1"}}
        }})));
        assert_eq!(agent_since(&lines.terminals[0]), Some(456));
    }

    #[test]
    fn a_seen_write_stays_known_under_a_later_lower_one() {
        let labels = |seq: u64, seen: &str| {
            format!("{}\n", json!({"method": "event", "params": {"seq": seq, "type": "labels", "terminal": "t1", "data": {"labels": {"apollo.seen": seen}}}}))
        };
        let mut lines = EventLines::new(&json!({"seq": 1, "terminals": [{"address": "t1", "state": "live", "labels": {}}]}));
        assert_eq!(lines.take_seen(), (HashMap::new(), true), "a snapshot: can't tell");
        // Ours (5), then another client's mark unread (4), in one drain.
        lines.push(format!("{}{}", labels(2, "5"), labels(3, "4")).as_bytes());
        assert_eq!(lines.live()["terminals"][0]["labels"]["apollo.seen"], "4");
        assert_eq!(lines.take_seen(), (HashMap::from([("t1".to_owned(), 5)]), false));
        assert_eq!(lines.take_seen(), (HashMap::new(), false));
        lines.push(format!("{}\n", json!({"method": "missed", "params": {"seq": 9, "terminals": []}})).as_bytes());
        assert!(lines.take_seen().1, "missed: can't tell");
    }

    #[test]
    fn parent_addresses_match_the_viewing_cores_terminal_addresses() {
        let lines = EventLines::new(&json!({"core": {"id": "local-id", "name": "host-local"}, "machines": [
            {"name": "alpha", "id": "alpha-id", "host": "host-alpha"},
            {"name": "beta", "id": "beta-id", "host": "host-beta"},
            {"name": "gamma", "id": "gamma-id", "host": "shared-host"},
            {"name": "delta", "id": "delta-id", "host": "shared-host"},
            {"name": "epsilon", "id": "epsilon-id", "host": "beta"}
        ], "terminals": [
            {"address": "beta/t2", "state": "live", "parent": "host-local/t1"},
            {"address": "beta/t3", "state": "live", "parent": "host-alpha/t4"},
            {"address": "beta/t6", "state": "live", "parent": "t7"},
            {"address": "t10", "state": "live", "parent": "alpha-id/t4"},
            {"address": "t11", "state": "live", "parent": "local-id/t1"},
            {"address": "t12", "state": "live", "parent": "alpha/t4"},
            {"address": "t13", "state": "live", "parent": "unknown/t1"},
            {"address": "t14", "state": "live", "parent": null},
            {"address": "t15", "state": "live", "parent": "shared-host/t4"},
            {"address": "t16", "state": "live", "parent": "beta/t4"}
        ]}));
        let parents = lines.listed()["terminals"].as_array().unwrap().iter().map(|t| t["parent"].clone()).collect::<Vec<_>>();
        assert_eq!(parents, vec![
            json!("t1"), json!("alpha/t4"), json!("t7"), json!("alpha/t4"),
            json!("t1"), json!("alpha/t4"), json!("unknown/t1"), Value::Null,
            json!("shared-host/t4"), json!("beta/t4"),
        ]);
    }

    #[test]
    fn document_and_missed_events_survive_arbitrary_frame_boundaries() {
        for line in [b"{\"method\":\"event\",\"params\":{\"type\":\"doc\",\"data\":{\"name\":\"apollo.layout\"}}}\n".as_slice(), b"{\"method\":\"missed\",\"params\":{\"terminals\":[]}}\n".as_slice()] {
            for at in 1..line.len() {
                let mut lines = EventLines::default();
                assert!(!lines.push(&line[..at]).docs);
                assert!(lines.push(&line[at..]).docs);
                assert!(lines.pending.is_empty());
            }
            let mut lines = EventLines::default();
            let mut refresh = false;
            for chunk in line.chunks(3) { refresh |= lines.push(chunk).docs; }
            assert!(refresh);
        }
        let mut old = EventLines::default();
        old.push(b"{\"method\":\"mis");
        let mut replacement = EventLines::default();
        assert!(replacement.push(b"{\"method\":\"missed\"}\n").docs);
    }

    #[test]
    fn calls_after_disconnect_fail_without_waiting_for_a_reply() {
        let (writer, _frames) = mpsc::channel();
        let (_lost_tx, lost) = async_channel::bounded(1);
        let child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let core = Core {
            hello: Value::Null,
            writer,
            routes: Arc::new(Mutex::new(Routes { closed: true, ..Default::default() })),
            next_id: AtomicU64::new(1),
            child: Mutex::new(child),
            lost,
        };
        let start = std::time::Instant::now();
        assert!(core.call("doc.get", json!({"name":"apollo-app"})).unwrap_err().to_string().contains("lost the core"));
        assert!(start.elapsed() < Duration::from_secs(1));
        assert!(core.routes.lock().unwrap().replies.is_empty());
    }

    #[test]
    fn run_sends_initial_size_and_display_together() {
        let (writer, frames) = mpsc::channel();
        let (_lost_tx, lost) = async_channel::bounded(1);
        let child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let core = Core {
            hello: Value::Null, writer, routes: Arc::new(Mutex::new(Routes::default())),
            next_id: AtomicU64::new(1), child: Mutex::new(child), lost,
        };
        let routes = core.routes.clone();
        let display = json!({"fg": "#25272c", "bg": "#ffffff", "cursor": "#25272c", "cell": [9, 18]});
        let expected = display.clone();
        let peer = std::thread::spawn(move || {
            let frame = frames.recv().unwrap();
            let request: Value = serde_json::from_slice(&frame[HEADER..]).unwrap();
            assert_eq!(request["method"], "terminal.run");
            assert_eq!(request["params"]["size"], json!({"cols": 80, "rows": 24}));
            assert_eq!(request["params"]["display"], expected);
            routes.lock().unwrap().replies.remove(&request["id"].as_u64().unwrap()).unwrap()
                .send(Ok(json!({"address": "t1"}))).unwrap();
        });
        assert_eq!(core.run(vec![], None, json!({}), None, Some((80, 24)), display).unwrap(), "t1");
        peer.join().unwrap();
    }

    #[test]
    fn a_launch_is_literal_and_loses_the_multiplexer_its_core_runs_in() {
        let (tx, rx) = mpsc::channel();
        let core = with_test_rpc(move |request| {
            tx.send(request.clone()).unwrap();
            Some(Ok(json!({"address": "box/t1"})))
        });
        assert_eq!(core.run(vec!["reviewer".into()], None, json!({}), Some("box"), None, json!({})).unwrap(), "box/t1");
        let sent: Vec<Value> = rx.try_iter().collect();
        assert_eq!(sent.len(), 1, "nothing is asked first");
        let params = &sent[0]["params"];
        assert_eq!((&params["literal"], &params["on"], &params["keep"]), (&json!(true), &json!("box"), &json!(true)));
        assert_eq!(params["unset_env"], json!(["TMUX", "TMUX_PANE", "STY"]));
        // The core would turn `apollo` into `ghostty`, where Claude Code opens links on a plain click.
        assert_eq!(params["env"]["TERM_PROGRAM"], "kitty");
        assert_eq!(params["env"]["TERM_PROGRAM_VERSION"], concat!("apollo ", env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn a_launch_nobody_knows_the_end_of_uses_the_terminal_it_left() {
        for (terminal, there) in [(Some("box/t1"), true), (Some("box/t1"), false), (None, false)] {
            let (tx, rx) = mpsc::channel();
            let core = with_test_rpc(move |request| {
                tx.send(request["method"].clone()).unwrap();
                Some(match request["method"].as_str().unwrap() {
                    "terminal.run" => Err(json!({"message": "the holder did not answer", "data": {"kind": "spawn_failed", "started": "unknown", "terminal": terminal}})),
                    _ if there => Ok(json!({"address": "box/t1", "state": "live"})),
                    _ => Err(json!({"message": "no terminal", "data": {"kind": "not_found"}})),
                })
            });
            assert_eq!(core.run(vec![], None, json!({}), Some("box"), None, json!({})).ok().as_deref(), there.then_some("box/t1"));
            assert_eq!(rx.try_iter().filter(|m| m == "terminal.run").count(), 1, "never started twice");
        }
        // No answer at all: the label of its start finds it.
        for there in [true, false] {
            let (tx, rx) = mpsc::channel();
            let core = with_test_rpc(move |request| {
                tx.send(request["method"].clone()).unwrap();
                Some(match request["method"].as_str().unwrap() {
                    "terminal.run" => Err(json!({"message": "lost box", "data": {"kind": "unavailable"}})),
                    "terminal.list" => {
                        assert_eq!(request["params"], json!({"labels": {"apollo.op": "op7"}, "on": "box"}));
                        Ok(json!({"terminals": if there { json!([{"address": "box/t3"}]) } else { json!([]) }}))
                    }
                    other => panic!("{other}"),
                })
            });
            let ran = core.run(vec![], None, json!({"apollo.op": "op7"}), Some("box"), None, json!({}));
            assert!(ran.as_ref().map_or_else(is_unsure, |address| address == "box/t3") && ran.is_ok() == there);
            assert_eq!(rx.try_iter().filter(|m| m == "terminal.run").count(), 1);
        }
        let no = |data: Value| anyhow::Error::new(RpcError(json!({"message": "", "data": data}))).context("terminal.run");
        assert!(!is_unsure(&no(json!({"kind": "spawn_failed", "cause": "no_folder"}))) && is_unsure(&no(json!({"kind": "spawn_failed", "started": "unknown"}))));
    }

    #[test]
    fn a_call_waits_longer_than_the_core_takes_for_it() {
        let secs = |method: &str, params: Value| patience(method, &params).as_secs();
        assert_eq!(secs("doc.get", json!({"name": "x", "on": null})), 10);
        // 10 s until a program runs, 10 s to save it.
        assert!(secs("terminal.run", json!({"on": null})) > 20 && secs("terminal.kill", json!({"terminal": "t1"})) > 20);
        // 30 s to dial, `machine_timeout` for the answer, and what a template may take to be ready.
        assert!(secs("terminal.run", json!({"on": "box"})) > 120);
        for method in ["terminal.attach", "terminal.keep", "terminal.kill"] { assert!(secs(method, json!({"terminal": "box/t1"})) > 60, "{method}"); }
    }

    /// The channels a core was told to close.
    fn closed(frames: &mpsc::Receiver<Vec<u8>>) -> Vec<u32> {
        frames.try_iter().filter(|f| f[4] == CLOSE).map(|f| u32::from_le_bytes(f[..4].try_into().unwrap())).collect()
    }

    #[test]
    fn a_stream_that_comes_too_late_is_closed() {
        let (core, frames) = test_core(false);
        assert!(core.call_timeout("terminal.attach", json!({}), Duration::from_millis(1)).unwrap_err().to_string().contains(NO_ANSWER));
        core.routes.lock().unwrap().early.insert(3, vec![Stream::Data(b"paint".to_vec())]);
        core.routes.lock().unwrap().answered(&core.writer, 1, Ok(json!({"channel": 3})));
        assert_eq!(closed(&frames), [3]);
        assert!(core.routes.lock().unwrap().early.is_empty(), "what it sends until then is let go");
        // Nothing else is waited for once its time is over.
        for method in ["doc.get", "terminal.run"] { core.call_timeout(method, json!({}), Duration::from_millis(1)).unwrap_err(); }
        assert!(core.routes.lock().unwrap().replies.is_empty());
    }

    #[test]
    fn a_stream_whose_view_is_gone_is_closed() {
        for claimed in [true, false] {
            let (core, frames) = test_core(false);
            let peer = std::thread::spawn({
                let (routes, writer) = (core.routes.clone(), core.writer.clone());
                move || {
                    frames.recv().unwrap();
                    routes.lock().unwrap().answered(&writer, 1, Ok(json!({"channel": 3})));
                    frames
                }
            });
            let attached = core.attach("t1", 80, 24, json!({}), true, false, "view").unwrap();
            if claimed { attached.unclaimed.claim(); } else { drop(attached); }
            assert_eq!(closed(&peer.join().unwrap()), if claimed { vec![] } else { vec![3] });
        }
    }

    #[test]
    fn what_the_terminal_answers_is_not_typing() {
        let (writer, frames) = mpsc::channel();
        let (_lost_tx, lost) = async_channel::bounded(1);
        let child = std::process::Command::new(std::env::current_exe().unwrap()).arg("--help").stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
        let core = Core {
            hello: Value::Null, writer, routes: Arc::new(Mutex::new(Routes::default())),
            next_id: AtomicU64::new(1), child: Mutex::new(child), lost,
        };
        core.automatic_input(7, b"\x1b");
        core.automatic_input(7, b"[48;24;80t");
        core.input(7, b"x");
        core.automatic_input(7, b"");
        let sent: Vec<_> = frames.try_iter().map(|frame| (frame[4], frame[HEADER..].to_vec())).collect();
        assert_eq!(sent, vec![
            (AUTOMATIC_INPUT, b"\x1b".to_vec()),
            (AUTOMATIC_INPUT, b"[48;24;80t".to_vec()),
            (DATA, b"x".to_vec()),
        ]);
    }

    #[test]
    #[ignore = "requires an isolated APC_SESSION=test-* and a running apc on PATH"]
    fn two_app_viewers_answer_queries_without_idle_size_theft() {
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("test-"));
        let root = std::path::PathBuf::from(std::env::var_os("XDG_STATE_HOME").unwrap());
        std::fs::create_dir_all(&root).unwrap();
        let core = Core::connect().unwrap();
        let program = format!(
            "stty raw -echo; cat </dev/tty > {0}/received & printf ready; for n in 0 1 2; do \
             while [ ! -e {0}/query$n ]; do sleep 0.02; done; \
             printf '\\033[?2048l\\033[?2048h\\033_Gi=31,s=1,v=1,a=q,t=d,f=24;AAAA\\033\\\\'; done; wait",
            root.display()
        );
        let result = core.call("terminal.run", json!({"argv": ["sh", "-c", program]})).unwrap();
        let t = result["address"].as_str().unwrap();
        let idle = core.attach(t, 80, 24, json!({}), false, false, "idle").unwrap();
        let leader = core.attach(t, 100, 30, json!({}), false, false, "leader").unwrap();
        let mut idle_vt = crate::vt::Vt::new(80, 24);
        let mut leader_vt = crate::vt::Vt::new(100, 30);
        idle_vt.resize(80, 24, 10, 20);
        leader_vt.resize(100, 30, 10, 20);
        idle_vt.set_core_size_reports(idle.size_control);
        leader_vt.set_core_size_reports(leader.size_control);
        for round in 0..3 {
            std::fs::write(root.join(format!("query{round}")), "").unwrap();
            for (name, viewer, vt, expected) in [
                ("idle", &idle, &mut idle_vt, 100),
                ("leader", &leader, &mut leader_vt, 100),
            ] {
                let deadline = std::time::Instant::now() + Duration::from_secs(5);
                let mut replies = Vec::new();
                while !replies.windows(3).any(|w| w == b";OK") {
                    assert!(std::time::Instant::now() < deadline, "query never reached {name}");
                    match viewer.stream.try_recv() {
                        Ok(Stream::Data(bytes)) => {
                            vt.write(&bytes);
                            core.credit(viewer.channel, bytes.len());
                            replies.extend(vt.take_replies());
                        }
                        Ok(Stream::SizeControl { cols, rows, .. }) => vt.resize(cols, rows, 10, 20),
                        Ok(_) => panic!("viewer disconnected"),
                        Err(_) => std::thread::sleep(Duration::from_millis(10)),
                    }
                }
                core.automatic_input(viewer.channel, &replies);
                let size = core.call("terminal.get", json!({"terminal": t})).unwrap();
                eprintln!("round {round} {name}: {}x{}, replies {:?}", size["cols"], size["rows"], String::from_utf8_lossy(&replies));
                assert_eq!(size["cols"], expected);
            }
        }
        core.automatic_input(leader.channel, b"done");
        let deadline = std::time::Instant::now() + Duration::from_secs(5);
        loop {
            let received = std::fs::read(root.join("received")).unwrap_or_default();
            if received.ends_with(b"done") {
                assert_eq!(received.windows(3).filter(|w| *w == b";OK").count(), 3, "{received:?}");
                break;
            }
            assert!(std::time::Instant::now() < deadline);
            std::thread::sleep(Duration::from_millis(10));
        }
        core.call("terminal.kill", json!({"terminal": t})).unwrap();
    }

    fn hello(generation: u64, version: &str, methods: &[&str]) -> Value {
        json!({ "generation": generation, "version": version, "methods": methods })
    }

    #[test]
    fn a_core_serves_the_app_by_generation_version_and_methods() {
        assert_eq!(check(&hello(2, "9.9.9", USES)), Ok(()));
        assert_eq!(check(&hello(2, "0.0.1", USES)), Err(Mismatch::TooOld { have: "0.0.1".into(), need: core_min().into() }));
        assert_eq!(check(&hello(3, "9.9.9", USES)), Err(Mismatch::Newer { generation: 3 }));
        assert_eq!(check(&hello(2, "9.9.9", &["terminal.run"])), Err(Mismatch::Missing(USES.iter().filter(|m| **m != "terminal.run").map(|m| m.to_string()).collect())));
        // The screen for it says to update core, and how.
        let older: Vec<&str> = USES.iter().copied().filter(|m| *m != "terminal.resume").collect();
        let why = check(&hello(2, "9.9.9", &older)).unwrap_err();
        let (title, body, foot) = crate::setup::mismatch(&why);
        assert_eq!(title, "Apollo needs a newer apollo-core");
        assert!(body.contains("(terminal.resume)") && foot.ends_with("apc update"), "{body} {foot}");
        // 0.10 is newer than 0.9 (numbers, not text).
        assert!(semver("0.10.0") > semver("0.9.3"));
    }

    /// A call left out of the list would fail in the middle of something, on a core that lacks it.
    #[test]
    fn every_call_is_in_the_list() {
        let mut folders = ["src", "defaults"].map(|folder| std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join(folder)).to_vec();
        let (mut calls, mut commands) = (0, std::collections::BTreeSet::new());
        while let Some(folder) = folders.pop() {
            for path in std::fs::read_dir(folder).unwrap().flatten().map(|e| e.path()) {
                if path.is_dir() { folders.push(path); continue; }
                // Git on Windows may write CRLF.
                let text = std::fs::read_to_string(&path).unwrap_or_default().replace("\r\n", "\n");
                // Tests may run anything.
                let text = text.split("#[cfg(test)]\nmod tests").next().unwrap();
                for start in ["call(\"", "call(core, \"", "call(&core, \"", "call_timeout(\""] {
                    for method in text.split(start).skip(1).filter_map(|rest| rest.split('"').next()).filter(|m| m.contains('.')) {
                        assert!(USES.contains(&method), "{}: {method}", path.display());
                        calls += 1;
                    }
                }
                for start in ["apc([", "core_bin::command().args([", "core_bin::command().arg("] {
                    for rest in text.split(start).skip(1) {
                        let words = rest.split([']', ')']).next().unwrap().split('"').skip(1).step_by(2).filter(|w| !w.starts_with('-'));
                        let words: Vec<_> = words.take(2).collect();
                        let method = match words[..] {
                            // Of the program itself, of a network, which few have, or for a person to answer.
                            ["connect" | "update" | "server" | "network" | "invite" | "join", ..] | ["machine"] | ["machine", "login"] | [] => continue,
                            ["exec", ..] => "machine.exec".to_owned(),
                            ["machine", "ls"] => "machine.list".to_owned(),
                            ["machine", what] => format!("machine.{what}"),
                            ["file", "ls"] => "file.list".to_owned(),
                            [what, ..] => format!("terminal.{what}"),
                        };
                        assert!(USES.contains(&method.as_str()), "{}: {method}", path.display());
                        commands.insert(method);
                    }
                }
            }
        }
        assert!(calls > 20 && ["terminal.put", "terminal.rm", "machine.list"].iter().all(|m| commands.contains(*m)), "{calls} {commands:?}");
    }

    #[test]
    fn an_older_machines_error_says_how_to_update_it() {
        let error = |message: &str, hint: &str| RpcError(json!({ "message": message, "data": { "kind": "needs_update", "hint": hint } })).to_string();
        let old = error("devbox's apc is older: it knows neither recovery by hand nor outlive_parent of a running one", "update apc there; nothing was changed");
        assert!(old.ends_with("running one (apc machine update devbox)"), "{old}");
        assert_eq!(outdated(&format!("terminal.keep: {old}")), Some("devbox"));
        assert_eq!(outdated("devbox needs a core update; run apc machine update devbox"), Some("devbox"));
        assert_eq!(outdated("devbox is unreachable: timed out (apc machine ls shows when it comes back)"), None);
        assert_eq!(error("the running core is older than this apc", "apc server restart"), "the running core is older than this apc (apc server restart)");
    }
}
