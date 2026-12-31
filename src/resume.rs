//! Agents back in their own conversation after a crash, a restart or an update, here and on other
//! machines.
//!
//! apollo-core starts a lost kept terminal's program again from a command that somebody gave it.
//! What that command is only `apollo-agents` says, with the same rules for every client and for the
//! hooks. The app does what needs a client: it finds the agent in front of each terminal, writes on
//! it how it starts again (`apollo.resume`), and gives core the command when the conversation is
//! known. It never types, kills or starts anything in a terminal.
//!
//! The hook of an agent says which conversation it has open. Claude Code on this computer comes back
//! without one too, as long as the app is open: the app reads that in Claude's own files.
//!
//! Copilot and Pi report to core how they come back. With options that the crate doesn't know they
//! are left alone: they know better, such as which permissions were taken away since they started.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::environment;

use crate::apc::{Core, error_kind};
use apollo_agents::{Agent, Conversation, Os, hooks, is_shell, processes::{Owner, Processes, Sight}, resume::{self, CONVERSATION_LABEL, FOLDER_LABEL, NEW_LABEL, PID_LABEL, RESUME_LABEL}};
use serde_json::{Value, json};
use std::cell::OnceCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A terminal that the clients brought up, and what core lists in front there.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    address: String,
    front: Option<Front>,
    labels: BTreeMap<String, String>,
}

type Front = (u32, Vec<String>);

/// What the app asks core and the system for.
pub trait System {
    /// What `terminal.processes` answers. None: it can't tell now.
    fn processes(&self, terminal: &str) -> Option<Value>;
    /// The system of the terminal's machine. None: its core keeps no commands, or isn't known yet.
    fn os(&self, terminal: &str) -> Option<Os>;
    /// Its files and variables can be read by the app: it runs on this computer, and not in WSL.
    fn is_here(&self, terminal: &str) -> bool;
    /// A variable of a process here, empty without one. None: it can't be read.
    fn variable(&self, pid: u32, name: &str) -> Option<String>;
    fn label(&self, terminal: &str, labels: &[(&str, &str)]) -> anyhow::Result<()>;
    /// What a lost terminal starts again, as long as `pid` runs. None: only a shell.
    fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()>;
}

#[derive(Debug, Clone, PartialEq)]
pub struct Command {
    argv: Vec<String>,
    /// None: where its process ran.
    cwd: Option<String>,
    /// The conversation: core keeps one command for each.
    key: Option<String>,
}

/// The agent in front of a terminal, as its processes were looked at last.
struct Running {
    agent: Agent,
    who: Owner,
    /// Without a conversation. None: it can't come back as it is.
    start: Option<Vec<String>>,
    folder: String,
    /// What its hook said.
    conversation: Option<Conversation>,
    /// The hook's labels, for the command: Claude can't open a conversation without a message yet.
    labels: BTreeMap<String, String>,
    /// The processes of the terminal, each with its start.
    beside: Vec<(u32, u64)>,
}

#[derive(Default)]
struct Seen {
    /// What was in front and on the labels when the processes were looked at.
    looked: Option<(Front, [Option<String>; 4])>,
    /// It may change without core listing anything else.
    unsure: bool,
    /// How often it was looked at while that was so, and when it is again.
    looks: (u32, Option<std::time::Instant>),
    /// Also while another program is in front.
    agent: Option<(Agent, Owner)>,
    running: Option<Running>,
    /// The last text of the app's on `apollo.resume`: it writes each only once, whatever others do.
    wrote: Option<String>,
    /// What core was told last, and for which process.
    told: Option<((u32, u64), Option<Command>)>,
    /// The command that core didn't take for this process.
    refused: Option<((u32, u64), Command)>,
    /// The conversation that a newer terminal has instead of this one.
    lost: Option<String>,
    /// Where its agent writes down what its hook doesn't say.
    writes: Vec<File>,
}

/// A file that an agent writes when it opens a conversation, or when that has its first message: its
/// folder, whether it is in a folder of that, and its name.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct File { pub folder: PathBuf, pub below: bool, pub name: String }

/// By address.
#[derive(Default)]
pub struct Told {
    generation: u64,
    seen: HashMap<String, Seen>,
}

impl Told {
    /// What to look at again at once when it changes. Every few seconds is too late for a crash.
    pub fn files(&self) -> std::collections::BTreeSet<File> { self.seen.values().flat_map(|seen| seen.writes.iter().cloned()).collect() }

    /// The conversations that hooks told: by terminal the process that is in front there, and the id.
    pub fn conversations(&self) -> HashMap<String, (u32, String)> {
        self.seen.iter().filter_map(|(address, seen)| {
            Some((address.clone(), (seen.looked.as_ref()?.0.0, seen.running.as_ref()?.conversation.as_ref()?.id().to_owned())))
        }).collect()
    }
}

/// The listed terminal, if it is one the app may speak for. `live` has every other one.
pub fn pane(record: &Value, live: &HashMap<String, Value>) -> Option<Pane> {
    let address = record["address"].as_str()?;
    let labels: BTreeMap<String, String> = record["labels"].as_object()?.iter().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect();
    // One that a client started or that is in the layout: which client doesn't matter, all say the same.
    let ours = ["apollo.by", "apollo.pane"].iter().any(|name| labels.get(*name).is_some_and(|value| !value.is_empty()));
    if !ours || record["state"] != "live" || record["keep"] != true || crate::apc::of_apollo_tui(address, live) {
        return None;
    }
    let front = || {
        let argv = record.pointer("/foreground/argv")?.as_array()?.iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<_>>()?;
        Some((u32::try_from(record.pointer("/foreground/pid")?.as_u64()?).ok()?, argv))
    };
    Some(Pane { address: address.to_owned(), front: front(), labels })
}

/// The labels that a hook writes.
fn told_by_hook(labels: &BTreeMap<String, String>) -> [Option<String>; 4] {
    [CONVERSATION_LABEL, PID_LABEL, FOLDER_LABEL, NEW_LABEL].map(|name| labels.get(name).cloned())
}

/// Another number when an agent may have come or opened another conversation.
pub fn news(panes: &[Pane]) -> u64 {
    // In any order.
    panes.iter().map(|pane| {
        let mut hasher = DefaultHasher::new();
        (&pane.address, pane.front.as_ref().map(|(pid, _)| pid), told_by_hook(&pane.labels)).hash(&mut hasher);
        hasher.finish()
    }).fold(0, u64::wrapping_add)
}

fn number(value: &Value) -> Option<u32> { u32::try_from(value.as_u64()?).ok() }

fn listed(answer: &Value) -> impl Iterator<Item = &Value> { answer["processes"].as_array().into_iter().flatten() }

/// Whether `pid` is `of`, or was started by it or by what it started.
fn belongs(answer: &Value, pid: u32, of: u32) -> bool {
    let mut at = Some(pid);
    for _ in 0..64 {
        if at == Some(of) { return true; }
        at = at.and_then(|at| listed(answer).find(|p| number(&p["pid"]) == Some(at))).and_then(|p| number(&p["parent"]));
    }
    false
}

/// What only this computer can look up of its processes.
struct Lookup<'a>(&'a dyn System, bool);

impl apollo_agents::System for Lookup<'_> {
    fn told(&self, pid: u32) -> Option<Agent> {
        Agent::parse(&self.0.variable(pid, "APOLLO_AGENT").filter(|_| self.1)?)
    }
    fn real_path(&self, path: &str) -> Option<String> {
        std::fs::canonicalize(path).ok().filter(|_| self.1)?.to_str().map(str::to_owned)
    }
}

/// The agent that was started again with the conversation on the labels and has not said so yet: they
/// still name the process before it. It has the words that the label says for that: the id alone can
/// be a message of a person.
fn goes_on(pane: &Pane, agent: Agent, owner: Owner, answer: &Value) -> Option<(Conversation, u32)> {
    let before = pane.labels.get(PID_LABEL)?.parse::<u32>().ok()?;
    if listed(answer).any(|p| number(&p["pid"]) == Some(before)) { return None; }
    let conversation = Conversation::parse(pane.labels.get(CONVERSATION_LABEL)?).filter(|c| c.agent() == agent)?;
    const PLACE: &str = "{conversation}";
    let label: Value = serde_json::from_str(pane.labels.get(RESUME_LABEL)?).ok()?;
    let start: Vec<String> = serde_json::from_value(label["argv"].clone()).ok()?;
    let at = start.iter().position(|word| word.contains(PLACE)).filter(|at| *at > 0)?;
    let there = start[at].replace(PLACE, conversation.id());
    let opens = |words: &[String]| words[1] == there && (start[at] != PLACE || words[0] == start[at - 1]);
    let opened: Vec<u32> = listed(answer).filter_map(|p| {
        let (pid, argv): (u32, Vec<String>) = (number(&p["pid"])?, serde_json::from_value(p["argv"].clone()).ok()?);
        (belongs(answer, pid, owner.pid) && resume::runs(agent, &argv) && argv.windows(2).any(opens)).then_some(pid)
    }).collect();
    // npm's launcher has the same words. The hook takes one below the process on the label for an agent
    // inside of it, so the label must name the last.
    let mut last = opened.iter().filter(|pid| !opened.iter().any(|other| other != *pid && belongs(answer, *other, **pid)));
    let pid = *last.next().filter(|_| last.next().is_none())?;
    Some((conversation, pid))
}

/// Looks at the processes of a terminal, and what its agent needs to come back. Nothing changes while
/// it can't tell: a guess could bring the wrong one back.
fn look(pane: &Pane, front: &Front, os: Os, system: &dyn System, seen: &mut Seen) {
    let Some(answer) = system.processes(&pane.address) else { return };
    let is_here = system.is_here(&pane.address);
    let processes = Processes::read(&answer);
    let sight = processes.look_for(seen.agent, &Lookup(system, is_here));
    seen.looked = Some((front.clone(), told_by_hook(&pane.labels)));
    seen.unsure = matches!(sight, Sight::Behind | Sight::Unclear);
    let (agent, owner) = match sight {
        Sight::InFront(agent, owner) => (agent, owner),
        Sight::Behind | Sight::Unclear => return,
        Sight::Gone => {
            (seen.agent, seen.running, seen.told) = (None, None, None);
            return;
        }
    };
    seen.agent = Some((agent, owner));
    let argv_of = |pid: u32| -> Option<Vec<String>> { serde_json::from_value(listed(&answer).find(|p| number(&p["pid"]) == Some(pid))?["argv"].clone()).ok() };
    // Its hook names the nearest process above it. npm's launcher and the program it starts are both
    // the agent: from then on the one that the hook knows counts.
    let told = pane.labels.get(PID_LABEL).and_then(|pid| pid.parse().ok()).filter(|pid| belongs(&answer, *pid, owner.pid));
    let conversation = Conversation::of_terminal(&pane.labels, &processes).filter(|c| told.is_some() && c.agent() == agent);
    let goes_on = goes_on(pane, agent, owner, &answer);
    let who = told.filter(|pid| argv_of(*pid).is_some_and(|argv| resume::runs(agent, &argv))).or(goes_on.as_ref().map(|(_, pid)| *pid))
        .and_then(|pid| Some(Owner { pid, started_ms: listed(&answer).find(|p| number(&p["pid"]) == Some(pid))?["started_ms"].as_u64()?, group: None })).unwrap_or(owner);
    // One that starts or ends just then can't be read, and the list isn't whole: the process that the
    // hook named, or how the agent was started, may only be missing.
    let argv = argv_of(who.pid);
    if argv.is_none() || told.is_none() && answer["complete"] == false && pane.labels.contains_key(PID_LABEL) {
        (seen.running, seen.unsure) = (None, true);
        return;
    }
    let folder = match resume::folder_variable(agent) {
        None => Some(String::new()),
        Some(variable) => told.and_then(|pid| resume::told_folder(&pane.labels, pid)).map(str::to_owned)
            .or_else(|| system.variable(who.pid, variable).filter(|_| is_here))
            .or_else(|| goes_on.as_ref().and(pane.labels.get(FOLDER_LABEL).cloned().or_else(|| Some(String::new())))),
    };
    let Some(folder) = folder else {
        // Its hook says it with the conversation. Here it is the system that doesn't let the app look now.
        seen.unsure = is_here;
        if is_here { seen.looked = None; } else { (seen.running, seen.told) = (None, None); }
        return;
    };
    // It can be lost once more before its hook says the same.
    if let Some((conversation, pid)) = &goes_on {
        let (conversation, pid) = (conversation.to_string(), pid.to_string());
        if system.label(&pane.address, &[(CONVERSATION_LABEL, &conversation), (PID_LABEL, &pid), (FOLDER_LABEL, &folder), (NEW_LABEL, "")]).is_err() {
            (seen.looked, seen.running) = (None, None);
            return;
        }
    }
    let start = resume::start_again(agent, os, &argv.unwrap_or_default(), &folder);
    let mut labels = pane.labels.clone();
    if goes_on.is_some() { labels.remove(NEW_LABEL); }
    let beside = listed(&answer).filter_map(|p| Some((number(&p["pid"])?, p["started_ms"].as_u64()?))).collect();
    seen.running = Some(Running { agent, who, start, folder, conversation: conversation.or(goes_on.map(|(conversation, _)| conversation)), labels, beside });
}

/// A label up to its command, which names the process, and whether it has one.
fn parts(label: &str) -> Option<(&str, bool)> {
    label.split_once("\"argv\":").map(|(process, argv)| (process, argv != "[]}"))
}

/// Writes on the terminal how its agent starts again. The first client that sees the agent does, so
/// another one's word for this process stays, unless this app has it that no agent comes back.
fn write_label(pane: &Pane, text: String, system: &dyn System, seen: &mut Seen) -> bool {
    let there = pane.labels.get(RESUME_LABEL).and_then(|label| parts(label));
    if there == parts(&text) { return true; }
    if seen.wrote.as_ref() == Some(&text) { return true; }
    let done = system.label(&pane.address, &[(RESUME_LABEL, &text)]);
    if done.is_ok() { seen.wrote = Some(text); }
    done.is_ok()
}

fn claude_folder(running: &Running, home: &Path) -> PathBuf {
    if running.folder.is_empty() { home.join(".claude") } else { PathBuf::from(&running.folder) }
}

/// The files by which this Claude says more than its hook did.
fn writes(running: &Running, home: &Path) -> Vec<File> {
    let new = running.labels.get(NEW_LABEL).is_some_and(|new| !new.is_empty());
    if running.agent != Agent::Claude || running.conversation.is_some() && !new { return Vec::new(); }
    let folder = claude_folder(running, home);
    let mut files = vec![File { folder: folder.join("sessions"), below: false, name: format!("{}.json", running.who.pid) }];
    let session = session(&folder, &running.who).filter(|session| !session.started);
    files.extend(session.map(|session| File { folder: folder.join("projects"), below: true, name: format!("{}.jsonl", session.conversation.id()) }));
    files
}

/// Whether the hook missed the first message of this Claude: its label says that there is none, and its
/// file has one.
fn missed_a_message(running: &Running, is_here: bool, home: &Path) -> bool {
    running.agent == Agent::Claude && is_here && running.labels.get(NEW_LABEL).is_some_and(|new| !new.is_empty())
        && session(&claude_folder(running, home), &running.who).is_some_and(|session| session.started && Some(&session.conversation) == running.conversation.as_ref())
}

/// What core is to start again, if there is something to say. None: nothing is known, so it keeps
/// what it has.
fn wish(running: &Running, label: &str, is_here: bool, home: &Path) -> Option<Option<Command>> {
    let Some(start) = running.start.as_ref().filter(|_| parts(label).is_some_and(|(_, has)| has)) else { return Some(None) };
    let with = |conversation: &Conversation, cwd: Option<String>| resume::from_label(label, &running.who, conversation).map(|argv| Command { argv, cwd, key: Some(conversation.key()) });
    if let Some(conversation) = &running.conversation {
        let mut labels = running.labels.clone();
        labels.insert(RESUME_LABEL.into(), label.into());
        return Some(resume::from_labels(&labels, &running.who, conversation).map(|argv| Command { argv, cwd: None, key: Some(conversation.key()) }));
    }
    if running.agent != Agent::Claude || !is_here { return None; }
    let session = session(&claude_folder(running, home), &running.who)?;
    let cwd = Some(session.cwd).filter(|cwd| Path::new(cwd).is_absolute() && !cwd.chars().any(char::is_control))?;
    // It can't open one without a message.
    if !session.started { return Some(Some(Command { argv: start.clone(), cwd: Some(cwd), key: None })); }
    Some(with(&session.conversation, Some(cwd)))
}

/// Whether core has a command to take back. What a program reported stays, so only one that a client or
/// a hook set counts. An agent that `can` come back and hasn't said its conversation takes none from the
/// process that it goes on for, only from another one that still runs there.
fn has_one_of_ours(pane: &Pane, told: Option<&((u32, u64), Option<Command>)>, running: &Running, can: bool) -> bool {
    let counts = |process: (u32, u64)| !can || process != (running.who.pid, running.who.started_ms) && running.beside.contains(&process);
    let labeled = || {
        let label: Value = serde_json::from_str(pane.labels.get(RESUME_LABEL)?).ok()?;
        // Of Claude the app knows a conversation without its hook, of others nobody does.
        let known = pane.labels.contains_key(CONVERSATION_LABEL) || label["agent"] == "claude";
        Some(known && label["argv"].as_array().is_some_and(|argv| !argv.is_empty()) && counts((number(&label["pid"])?, label["started_ms"].as_u64()?)))
    };
    told.is_some_and(|(process, command)| command.is_some() && counts(*process)) || labeled() == Some(true)
}

/// Tells core how to bring back the agent in front in each pane; with `on` false (`restore_agents`),
/// that none comes back but those that Apollo TUI started, which has a setting of its own. Off the UI
/// thread. `generation` counts the cores the app was connected to.
pub fn tend(panes: &[Pane], on: bool, home: &Path, generation: u64, system: &dyn System, told: &mut Told) {
    if told.generation != generation {
        told.generation = generation;
        // Of a process from before, core would only forget the command.
        for seen in told.seen.values_mut() { (seen.looked, seen.running, seen.wrote, seen.told, seen.refused) = (None, None, None, None, None); }
    }
    let here: HashSet<&str> = panes.iter().map(|p| p.address.as_str()).collect();
    told.seen.retain(|address, _| here.contains(address.as_str()));
    let mut wishes: Vec<(&Pane, Owner, Command)> = Vec::new();
    for pane in panes {
        let Some(front) = &pane.front else { continue };
        let Some(os) = system.os(&pane.address) else { continue };
        let seen = told.seen.entry(pane.address.clone()).or_default();
        // Written before, by any client, for an agent that may not be in front now.
        let theirs = pane.labels.get("apollo.by").is_some_and(|by| by == "tui");
        if !on && !theirs && let Some((process, true)) = pane.labels.get(RESUME_LABEL).and_then(|label| parts(label)) {
            let text = format!("{process}\"argv\":[]}}");
            if seen.wrote.as_ref() != Some(&text) && system.resume(&pane.address, 0, None).is_ok() { write_label(pane, text, system, seen); }
            seen.told = None;
        }
        let changed = seen.looked.as_ref().is_none_or(|(before, labels)| before != front || *labels != told_by_hook(&pane.labels));
        if changed || !seen.unsure { seen.looks = (0, None); }
        if changed || seen.unsure && seen.looks.1.is_none_or(|again| std::time::Instant::now() >= again) {
            // A shell alone is no agent, and most of what changes is that one came back.
            let shell = front.1.first().is_some_and(|name| is_shell(name)) && front.1.iter().skip(1).all(|arg| arg.starts_with('-'));
            if shell && seen.agent.is_none() { continue; }
            look(pane, front, os, system, seen);
            // It can take long (`npx` loads the agent first): then less and less often.
            let times = seen.looks.0 + 1;
            let pause = Duration::from_secs((1 << times.saturating_sub(6).min(5)).min(30));
            seen.looks = (times, (times > 6).then(|| std::time::Instant::now() + pause));
        }
        // For every client, and for when the file can't be read: once there is a message, there is one.
        if seen.running.as_ref().is_some_and(|running| missed_a_message(running, system.is_here(&pane.address), home))
            && system.label(&pane.address, &[(NEW_LABEL, "")]).is_ok() && let Some(running) = &mut seen.running { running.labels.remove(NEW_LABEL); }
        seen.writes = seen.running.as_ref().filter(|_| on && system.is_here(&pane.address)).map(|running| writes(running, home)).unwrap_or_default();
        let Some(running) = &seen.running else { continue };
        let start = running.start.as_deref().filter(|_| on);
        let itself = matches!(running.agent, Agent::GithubCopilot | Agent::Pi) && on;
        // The others never come back, and nobody says a conversation of theirs.
        if itself && start.is_none() || !on && theirs || !hooks::AGENTS.contains(&running.agent) {
            seen.told = None;
            continue;
        }
        let (text, why) = resume::resume_label(running.agent, &running.who, start);
        if let Some(why) = why.filter(|_| on && seen.wrote.as_ref() != Some(&text)) {
            crate::logs::debug!("{} gets a shell after a restart, not its agent: {why}", crate::logs::terminal(&pane.address));
        }
        // Apollo TUI's setting is off, or it knows that this one can't come back.
        let theirs_not = || pane.labels.get(RESUME_LABEL).and_then(|label| parts(label)).is_some_and(|(process, has)| !has && parts(&text).is_some_and(|(ours, _)| ours == process));
        if theirs && theirs_not() {
            seen.told = None;
            continue;
        }
        let (who, wish) = (running.who, wish(running, &text, system.is_here(&pane.address), home));
        let word = match wish {
            Some(Some(command)) => Some(command),
            // Its report is the last word, or comes yet.
            None if itself => {
                seen.told = None;
                None
            }
            None if seen.told.as_ref().is_some_and(|(told, _)| *told == (who.pid, who.started_ms)) => None,
            // Of another process in this terminal nothing may come back in its place. Before the label:
            // that says whether there is something.
            nothing => {
                let done = seen.told.as_ref() == Some(&((who.pid, who.started_ms), None));
                if !done && (!on || has_one_of_ours(pane, seen.told.as_ref(), running, nothing.is_none())) && tell(&pane.address, who.pid, None, system) == Answer::Later { continue; }
                seen.told = Some(((who.pid, who.started_ms), None));
                None
            }
        };
        // Without its label the hook would take the command back.
        if !write_label(pane, text, system, seen) { continue; }
        if let Some(command) = word { wishes.push((pane, who, command)); }
    }
    // A conversation that two terminals have open comes back in the newest.
    let key = |pane: &Pane, command: &Command| Some((pane.address.rsplit_once('/').map(|(machine, _)| machine.to_owned()), command.key.clone()?));
    let held: Vec<_> = wishes.iter().filter_map(|(pane, who, command)| Some((key(pane, command)?, pane.address.as_str(), who.started_ms))).collect();
    let (keep, lost): (Vec<_>, Vec<_>) = wishes.into_iter().partition(|(pane, _, command)| key(pane, command).is_none_or(|key| {
        resume::who_keeps(held.iter().filter(|(other, ..)| *other == key).map(|(_, address, since)| (*address, *since))) == Some(&pane.address)
    }));
    let has = |told: &Told, pane: &Pane, who: &Owner, command: Option<&Command>| {
        told.seen[&pane.address].told.as_ref().is_some_and(|(process, last)| *process == (who.pid, who.started_ms) && last.as_ref() == command)
    };
    let gave_up = |told: &Told, pane: &Pane, who: &Owner, command: &Command| has(told, pane, who, None) && told.seen[&pane.address].lost == command.key;
    // The hook of an older one, which went to it just now, took it from the newest: that is told again.
    let moved: HashSet<_> = lost.iter().filter(|(pane, who, command)| !gave_up(told, pane, who, command)).filter_map(|(pane, _, command)| key(pane, command)).collect();
    let mut unsaved = HashSet::new();
    for (pane, who, command) in keep {
        let key = key(pane, &command);
        if has(told, pane, &who, Some(&command)) && !key.as_ref().is_some_and(|key| moved.contains(key)) { continue; }
        let (process, seen) = ((who.pid, who.started_ms), told.seen.get_mut(&pane.address).unwrap());
        // What the older one has is all there is, until this one has it.
        if seen.refused.as_ref().is_some_and(|(before, last)| *before == process && *last == command) {
            unsaved.extend(key);
            continue;
        }
        match tell(&pane.address, who.pid, Some(&command), system) {
            Answer::Done => (seen.told, seen.lost) = (Some((process, Some(command))), None),
            Answer::Never => {
                (seen.told, seen.refused) = (Some((process, None)), Some((process, command)));
                unsaved.extend(key);
            }
            Answer::Later => unsaved.extend(key),
        }
    }
    // Then the older one gives up what it had before, or it would come back in that.
    for (pane, who, command) in lost {
        if gave_up(told, pane, &who, &command) || key(pane, &command).is_some_and(|key| unsaved.contains(&key)) { continue; }
        let seen = told.seen.get_mut(&pane.address).unwrap();
        // Core took it from here itself when the newest was told.
        let taken = matches!(&seen.told, Some((_, Some(last))) if last.key == command.key);
        if taken || tell(&pane.address, who.pid, None, system) != Answer::Later { (seen.told, seen.lost) = (Some(((who.pid, who.started_ms), None)), command.key); }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Answer {
    /// Core has it now.
    Done,
    /// It never takes it: it can't keep such a command, or the process is gone.
    Never,
    /// The next pass tries again.
    Later,
}

fn tell(address: &str, pid: u32, command: Option<&Command>, system: &dyn System) -> Answer {
    let never = |e: &anyhow::Error| matches!(error_kind(e), Some("invalid_params" | "finished" | "not_found"));
    let (done, taken) = match system.resume(address, pid, command) {
        // One it can't keep must not leave an earlier one to come instead.
        Err(e) if error_kind(&e) == Some("invalid_params") && command.is_some() => (system.resume(address, pid, None), Answer::Never),
        done => (done, Answer::Done),
    };
    match done {
        Ok(()) => {
            crate::logs::ended(&format!("resume {address}"));
            taken
        }
        Err(e) if never(&e) => Answer::Never,
        Err(e) => {
            crate::logs::failing(&format!("resume {address}"), crate::logs::Level::Error, format_args!(
                "the conversation in {} would not come back after a restart: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref())
            ));
            Answer::Later
        }
    }
}

/// Opens a regular file. Anything else (a pipe would never end) is an error.
fn open(path: &Path) -> std::io::Result<std::fs::File> {
    let mut options = std::fs::OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::custom_flags(&mut options, libc::O_NONBLOCK);
    let file = options.open(path)?;
    if !file.metadata()?.is_file() {
        return Err(std::io::ErrorKind::InvalidInput.into());
    }
    Ok(file)
}

/// Linux counts start times from a boot time in whole seconds.
const SLACK: Duration = Duration::from_secs(if cfg!(target_os = "linux") { 1 } else { 0 });

/// Whether nothing is there. Any other error leaves it open.
fn is_absent(e: &std::io::Error) -> bool {
    matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory)
}

/// When a file was written, if the running process wrote it: one an earlier process with
/// its id left behind is older than it.
fn written(path: &Path, started_ms: u64) -> std::io::Result<Option<SystemTime>> {
    let meta = match std::fs::metadata(path) {
        Err(e) if is_absent(&e) => return Ok(None),
        meta => meta?,
    };
    Ok(Some(meta.modified()?).filter(|at| meta.is_file() && *at + SLACK >= UNIX_EPOCH + Duration::from_millis(started_ms)))
}

/// Whether a conversation's file has a record of this type: a message of the person's.
/// None: it can't be read. A long one is read only up to its first.
fn has_message(path: &Path, kind: &str) -> Option<bool> {
    #[derive(serde::Deserialize)]
    struct Record {
        #[serde(rename = "type")]
        kind: String,
    }
    let file = match open(path) {
        Ok(file) => file,
        // A file beside the folders it is looked for in (.DS_Store) has none either.
        Err(e) => return is_absent(&e).then_some(false),
    };
    for line in std::io::BufReader::new(file).split(b'\n') {
        // The last line can be half written.
        if serde_json::from_slice::<Record>(&line.ok()?).is_ok_and(|r| r.kind == kind) {
            return Some(true);
        }
    }
    Some(false)
}

/// What Claude Code writes about itself.
struct Session {
    conversation: Conversation,
    cwd: String,
    /// It has a message. One without can't be resumed: Claude just starts again.
    started: bool,
}

/// None: it can't be read just now, or isn't one of a person.
fn session(dir: &Path, who: &Owner) -> Option<Session> {
    let path = dir.join("sessions").join(format!("{}.json", who.pid));
    let file: Value = serde_json::from_reader(open(&path).ok()?.take(1 << 20)).ok()?;
    if written(&path, who.started_ms).ok()?.is_none() || file["pid"].as_u64() != Some(who.pid.into()) || file["kind"].as_str().is_some_and(|k| k != "interactive") || file["spare"] == true {
        return None;
    }
    // It names files too.
    let conversation = Conversation::new(Agent::Claude, file["sessionId"].as_str()?).filter(|c| !c.id().contains([':', '.']))?;
    let mut started = false;
    for project in std::fs::read_dir(dir.join("projects")).ok()? {
        // One that can't be read isn't an empty conversation: say nothing rather than start anew.
        started |= has_message(&project.ok()?.path().join(format!("{}.jsonl", conversation.id())), "user")?;
    }
    Some(Session { conversation, cwd: file["cwd"].as_str()?.to_owned(), started })
}

/// The core of this computer, and through it those of the others.
pub struct Cores { core: Arc<Core>, machines: OnceCell<Value> }

impl Cores {
    pub fn new(core: &Arc<Core>) -> Cores { Cores { core: core.clone(), machines: OnceCell::new() } }
}

impl System for Cores {
    fn processes(&self, terminal: &str) -> Option<Value> {
        self.core.call("terminal.processes", json!({"terminal": terminal})).ok()
    }
    fn os(&self, terminal: &str) -> Option<Os> {
        let Some((machine, _)) = terminal.split_once('/') else {
            let hello = &self.core.hello;
            // One that runs as administrator keeps none.
            return (hello["resume_commands"] != false).then(|| hello.pointer("/facts/os").and_then(Value::as_str).map_or(Os::HERE, Os::read));
        };
        let machines = self.machines.get_or_init(|| self.core.call("machine.list", json!({})).unwrap_or_default());
        machines["machines"].as_array()?.iter().find(|m| m["name"] == machine)?.pointer("/facts/os")?.as_str().map(Os::read)
    }
    fn is_here(&self, terminal: &str) -> bool { !terminal.contains('/') && crate::wsl::active().is_none() }
    fn variable(&self, pid: u32, name: &str) -> Option<String> {
        Some(environment(pid)?.remove(name).unwrap_or_default())
    }
    fn label(&self, terminal: &str, labels: &[(&str, &str)]) -> anyhow::Result<()> {
        self.core.call("terminal.label", json!({"terminal": terminal, "labels": labels.iter().copied().collect::<BTreeMap<_, _>>()})).map(drop)
    }
    fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()> {
        let params = match command {
            Some(Command { argv, cwd, key }) => json!({"terminal": terminal, "argv": argv, "cwd": cwd, "how": "shell", "pid": pid, "key": key}),
            // For 0 whatever runs there, else only while this process does.
            None => json!({"terminal": terminal, "argv": null, "pid": (pid != 0).then_some(pid)}),
        };
        self.core.call("terminal.resume", params).map(drop)
    }
}

#[cfg(unix)]
fn pairs<'a>(strings: impl Iterator<Item = &'a [u8]>) -> HashMap<String, String> {
    strings.filter_map(|s| std::str::from_utf8(s).ok()?.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
}

/// The variables a process was started with: never print them. None: they can't be read.
#[cfg(target_os = "linux")]
fn environment(pid: u32) -> Option<HashMap<String, String>> {
    Some(pairs(std::fs::read(format!("/proc/{pid}/environ")).ok()?.split(|b| *b == 0)))
}

#[cfg(target_os = "macos")]
fn environment(pid: u32) -> Option<HashMap<String, String>> {
    let mut name = [libc::CTL_KERN, libc::KERN_PROCARGS2, i32::try_from(pid).ok()?];
    let mut size = 0usize;
    let mut read = |buffer: *mut libc::c_void, size: &mut usize| unsafe {
        libc::sysctl(name.as_mut_ptr(), name.len() as u32, buffer, size, std::ptr::null_mut(), 0) == 0
    };
    if !read(std::ptr::null_mut(), &mut size) {
        return None;
    }
    let mut bytes = vec![0u8; size];
    if !read(bytes.as_mut_ptr().cast(), &mut size) {
        return None;
    }
    bytes.truncate(size);
    procargs(&bytes)
}

/// `argc`, the program's path, zeros, then `argc` arguments and the environment.
#[cfg(target_os = "macos")]
fn procargs(bytes: &[u8]) -> Option<HashMap<String, String>> {
    let (argc, rest) = bytes.split_first_chunk::<4>()?;
    let argc = usize::try_from(i32::from_ne_bytes(*argc)).ok()?;
    let path = rest.iter().position(|b| *b == 0)?;
    let start = path + rest[path..].iter().position(|b| *b != 0)?;
    Some(pairs(rest[start..].split(|b| *b == 0).skip(argc).take_while(|s| !s.is_empty())))
}

#[cfg(test)]
pub(crate) use tests::{crash, path_with, pids, stand_in};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apc::RpcError;
    use std::cell::{Cell, RefCell};

    const ID: &str = "98eb3f24-ff28-46d9-b8ef-923a94959ad1";
    const OTHER: &str = "0baf6529-a466-4813-ad07-5edfed0205d8";
    /// Folders the agent works in.
    const WORK: &str = if cfg!(windows) { r"C:\work" } else { "/work" };
    const MOVED: &str = if cfg!(windows) { r"C:\moved" } else { "/moved" };

    struct Fake {
        /// By terminal, as core lists them, each with its variables.
        processes: BTreeMap<String, Vec<(Value, BTreeMap<String, String>)>>,
        labels: RefCell<BTreeMap<String, BTreeMap<String, String>>>,
        os: Os,
        /// Its variables can't be read now.
        hidden: Vec<u32>,
        /// The core lists no processes now.
        blind: bool,
        /// One of the processes can't be read now.
        partial: bool,
        /// The core takes no command now.
        busy: bool,
        /// The terminal of which it takes none.
        deaf: Option<&'static str>,
        /// A word that the core takes in no command.
        refused: Option<&'static str>,
        asked: Cell<usize>,
        /// What it was told, or that there is no command.
        said: RefCell<Vec<(String, u32, Option<Command>)>>,
    }

    impl System for Fake {
        fn processes(&self, terminal: &str) -> Option<Value> {
            self.asked.set(self.asked.get() + 1);
            (!self.blind).then(|| json!({"processes": self.processes[terminal].iter().map(|(p, _)| p).collect::<Vec<_>>(), "complete": !self.partial}))
        }
        fn os(&self, _: &str) -> Option<Os> { Some(self.os) }
        fn is_here(&self, terminal: &str) -> bool { !terminal.contains('/') }
        fn variable(&self, pid: u32, name: &str) -> Option<String> {
            if self.hidden.contains(&pid) { return None; }
            Some(self.processes.values().flatten().find(|(p, _)| p["pid"] == pid)?.1.get(name).cloned().unwrap_or_default())
        }
        fn label(&self, terminal: &str, labels: &[(&str, &str)]) -> anyhow::Result<()> {
            self.hook(terminal, labels);
            Ok(())
        }
        fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()> {
            let fail = |kind: &str| Err(RpcError(json!({"message": "no", "data": {"kind": kind}})).into());
            if self.busy || self.deaf == Some(terminal) { return fail("unavailable"); }
            let runs = self.processes[terminal].iter().any(|(p, _)| p["pid"] == pid);
            if pid != 0 && !runs || command.is_some_and(|c| c.argv.iter().any(|a| Some(a.as_str()) == self.refused)) { return fail("invalid_params"); }
            self.said.borrow_mut().push((terminal.into(), pid, command.cloned()));
            Ok(())
        }
    }

    /// The shell is 10, and what a test starts 20 and more. Each started later than the one before it.
    fn running(argv: &[&str]) -> Fake {
        let fake = Fake { processes: BTreeMap::new(), labels: Default::default(), os: Os::HERE, hidden: vec![], blind: false, partial: false, busy: false, deaf: None, refused: None, asked: Cell::new(0), said: Default::default() };
        fake.with("t1", 10, 1, &["-zsh"]).with("t1", 20, 10, argv)
    }

    fn started(pid: u32) -> u64 { 1_000_000 + u64::from(pid) * 1000 }

    impl Fake {
        fn with(mut self, terminal: &str, pid: u32, parent: u32, argv: &[&str]) -> Self {
            let name = argv[0].rsplit(['/', '\\']).next();
            self.processes.entry(terminal.into()).or_default().push((json!({"pid": pid, "parent": parent, "group": pid, "name": name, "argv": argv, "started_ms": started(pid)}), BTreeMap::new()));
            self
        }
        fn change(&mut self, pid: u32) -> &mut (Value, BTreeMap<String, String>) { self.processes.values_mut().flatten().find(|(p, _)| p["pid"] == pid).unwrap() }
        fn moved(mut self, folder: &str) -> Self { self.change(20).1.insert("CLAUDE_CONFIG_DIR".into(), folder.into()); self }
        fn end(&mut self, pid: u32) { for list in self.processes.values_mut() { list.retain(|(p, _)| p["pid"] != pid); } }
        fn hook(&self, terminal: &str, labels: &[(&str, &str)]) {
            self.labels.borrow_mut().entry(terminal.into()).or_default().extend(labels.iter().map(|(k, v)| (k.to_string(), v.to_string())));
        }
        fn opened(&self, terminal: &str, pid: u32, conversation: &str) { self.hook(terminal, &[(CONVERSATION_LABEL, conversation), (PID_LABEL, &pid.to_string())]); }
        /// This one is in front in its terminal.
        fn front(&mut self, terminal: &str, pid: u32) -> Pane {
            let mut front = None;
            for (process, _) in self.processes.get_mut(terminal).unwrap() {
                process["foreground"] = (process["group"] == pid || process["pid"] == pid).into();
                if process["pid"] == pid { front = Some((pid, serde_json::from_value(process["argv"].clone()).unwrap())); }
            }
            Pane { address: terminal.into(), front, labels: self.labels.borrow().get(terminal).cloned().unwrap_or_default() }
        }
        fn tend(&mut self, home: &Path, on: bool, fronts: &[(&str, u32)], told: &mut Told) {
            let panes: Vec<_> = fronts.iter().map(|(terminal, pid)| self.front(terminal, *pid)).collect();
            tend(&panes, on, home, 1, self, told);
        }
        fn pass(&mut self, home: &Path, on: bool, front: u32, told: &mut Told) { self.tend(home, on, &[("t1", front)], told); }
        /// What starts if the terminal is lost now: the last word, while its process runs.
        fn back_in(&self, terminal: &str) -> Option<Command> {
            let said = self.said.borrow();
            let (at, (_, pid, command)) = said.iter().enumerate().rfind(|(_, (t, ..))| t == terminal)?;
            // One terminal at most has a conversation.
            let taken = command.as_ref().is_some_and(|c| c.key.is_some() && said[at + 1..].iter().any(|(_, _, other)| other.as_ref().is_some_and(|other| other.key == c.key)));
            command.clone().filter(|_| !taken && self.processes[terminal].iter().any(|(p, _)| p["pid"] == *pid))
        }
        fn back(&self) -> Option<Command> { self.back_in("t1") }
        fn told(&self) -> usize { self.said.borrow().len() }
        fn once(&mut self, home: &Path) -> Option<Command> {
            self.pass(home, true, 20, &mut Told::default());
            self.back()
        }
        fn label_of(&self, terminal: &str) -> String { self.labels.borrow()[terminal].get(RESUME_LABEL).cloned().unwrap_or_default() }
    }

    fn words(argv: &[&str]) -> Vec<String> { argv.iter().map(|a| a.to_string()).collect() }

    /// Of Claude, from its files.
    fn command(argv: &[&str], id: Option<&str>) -> Option<Command> {
        let resume = id.into_iter().flat_map(|id| ["--resume", id]);
        Some(Command { argv: words(&argv.iter().copied().chain(resume).collect::<Vec<_>>()), cwd: Some(WORK.into()), key: id.map(|id| format!("claude/{id}")) })
    }

    fn resume_of(id: &str) -> Option<Command> { command(&["claude"], Some(id)) }

    struct Home(PathBuf);
    impl std::ops::Deref for Home { type Target = Path; fn deref(&self) -> &Path { &self.0 } }
    impl Drop for Home { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn home(name: &str) -> Home {
        // With its drive, on Windows.
        let dir = std::path::absolute(crate::test_tmp().join(format!("apollo-resume-{name}-{}", std::process::id()))).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        for folder in [".claude/sessions", ".claude/projects/-work", ".claude/projects/-other"] { std::fs::create_dir_all(dir.join(folder)).unwrap(); }
        std::fs::write(dir.join(".claude/projects/.DS_Store"), "").unwrap();
        Home(dir)
    }

    /// Two Claudes with a conversation each: 20 has ID, 30 has OTHER.
    fn two(name: &str) -> Home {
        let home = home(name);
        write_session(&home.join(".claude"), 20, ID, true);
        write_session(&home.join(".claude"), 30, OTHER, true);
        home
    }

    const META: &str = "{\"type\":\"mode\"}\n";

    fn write_session(dir: &Path, pid: u32, id: &str, message: bool) {
        std::fs::write(dir.join(format!("sessions/{pid}.json")), json!({"pid": pid, "kind": "interactive", "sessionId": id, "cwd": WORK}).to_string()).unwrap();
        std::fs::write(dir.join(format!("projects/-work/{id}.jsonl")), if message { format!("{META}{{\"type\":\"user\"}}\n") } else { META.into() }).unwrap();
    }

    #[test]
    fn claude_comes_back_with_its_options_and_without_its_first_message() {
        let home = two("claude");
        let mut system = running(&["claude", "--model", "opus", "--permission-mode", "plan", "--resume", OTHER, "--tools", "", "--verbose", "delete everything"]);
        assert_eq!(system.once(&home), command(&["claude", "--model", "opus", "--permission-mode", "plan", "--tools", "", "--verbose"], Some(ID)));
        // The hook puts its conversation there, also when the app is closed.
        let label: Value = serde_json::from_str(&system.label_of("t1")).unwrap();
        assert_eq!((&label["pid"], &label["started_ms"], label["argv"].as_array().unwrap().last().unwrap()), (&json!(20), &json!(started(20)), &json!("{conversation}")));
    }

    /// Of every kind the crate knows, on any machine: what its hook says is enough, and the variable
    /// that moves its folder is told too.
    #[test]
    fn every_agent_comes_back_by_what_its_hook_says_here_and_on_another_machine() {
        let home = home("hooks");
        for terminal in ["t1", "box/t1"] {
            for (argv, conversation, expected) in [
                (&["claude", "--model", "opus"][..], "claude/x1", &["claude", "--model", "opus", "--resume", "x1"][..]),
                (&["codex", "--yolo"], "codex/x2", &["codex", "resume", "x2", "--yolo"]),
                (&["opencode"], "opencode/x3", &["opencode", "--session", "x3"]),
                (&["pi"], "pi//work/a b.jsonl", &["pi", "--session", "/work/a b.jsonl"]),
                (&["copilot"], "copilot/x4", &["copilot", "--resume=x4"]),
                (&["agy"], "agy/x5", &["agy", "--conversation", "x5"]),
            ] {
                let mut system = running(argv);
                system.os = Os::Linux;
                let list = system.processes.remove("t1").unwrap();
                system.processes.insert(terminal.into(), list);
                let mut told = Told::default();
                system.tend(&home, true, &[(terminal, 20)], &mut told);
                assert_eq!(system.back_in(terminal), None, "{argv:?}: nobody said its conversation");
                system.opened(terminal, 20, conversation);
                for _ in 0..2 { system.tend(&home, true, &[(terminal, 20)], &mut told); }
                assert_eq!(system.back_in(terminal), Some(Command { argv: words(expected), cwd: None, key: Some(conversation.into()) }), "{terminal}");
                assert_eq!(told.conversations()[terminal], (20, conversation.split_once('/').unwrap().1.to_owned()));
                // It opens another one.
                let told_before = system.told();
                system.opened(terminal, 20, &conversation.replace(['1', '2', '3', '4', '5'], "9"));
                system.tend(&home, true, &[(terminal, 20)], &mut told);
                assert_eq!(system.told(), told_before + usize::from(!conversation.starts_with("pi/")));
            }
        }
    }

    /// Claude can't open a conversation without a message, and its hook says so on any machine.
    #[test]
    fn a_conversation_without_a_message_begins_again_with_the_options() {
        let home = home("empty");
        let (mut system, mut told) = (running(&["claude", "--model", "opus"]), Told::default());
        system.opened("t1", 20, "claude/x1");
        // One of another process says nothing.
        for (new, expected) in [("20", &["claude", "--model", "opus"][..]), ("", &["claude", "--model", "opus", "--resume", "x1"]), ("19", &["claude", "--model", "opus", "--resume", "x1"])] {
            system.hook("t1", &[(NEW_LABEL, new)]);
            for _ in 0..2 { system.pass(&home, true, 20, &mut told); }
            assert_eq!(system.back(), Some(Command { argv: words(expected), cwd: None, key: Some("claude/x1".into()) }), "{new:?}");
        }
        assert_eq!(system.told(), 2);
    }

    #[test]
    fn an_agent_whose_folder_nobody_said_waits_for_its_hook() {
        let home = home("folder");
        let mut system = running(&["codex"]);
        system.os = Os::Linux;
        let list = system.processes.remove("t1").unwrap();
        system.processes.insert("box/t1".into(), list);
        let mut told = Told::default();
        // The label is of the agent that ran there before.
        system.hook("box/t1", &[(CONVERSATION_LABEL, "codex/old"), (PID_LABEL, "19"), (FOLDER_LABEL, "/old")]);
        system.tend(&home, true, &[("box/t1", 20)], &mut told);
        assert_eq!((system.told(), system.label_of("box/t1")), (0, String::new()));
        system.hook("box/t1", &[(CONVERSATION_LABEL, "codex/new"), (PID_LABEL, "20"), (FOLDER_LABEL, "/moved")]);
        system.tend(&home, true, &[("box/t1", 20)], &mut told);
        assert_eq!(system.back_in("box/t1").unwrap().argv, words(&["env", "CODEX_HOME=/moved", "codex", "resume", "new"]));
        assert!(system.label_of("box/t1").contains("CODEX_HOME=/moved"));
    }

    /// npm's launcher leads, and the program it starts runs the hook.
    #[test]
    fn a_hook_below_the_launcher_of_its_agent_counts() {
        let home = home("launcher");
        let mut system = running(&["node", "/lib/node_modules/@openai/codex/bin/codex.js", "--yolo"]).with("t1", 21, 20, &["/lib/vendor/codex", "--yolo"]);
        system.change(21).0["group"] = 20.into();
        let mut told = Told::default();
        system.pass(&home, true, 20, &mut told);
        assert!(system.label_of("t1").contains("\"pid\":20,"));
        system.opened("t1", 21, "codex/x");
        system.pass(&home, true, 20, &mut told);
        assert!(system.label_of("t1").contains("\"pid\":21,"), "the hook looks for its own process: {}", system.label_of("t1"));
        assert_eq!(system.back().unwrap().argv, words(&["codex", "resume", "x", "--yolo"]));
        assert_eq!(system.said.borrow().last().unwrap().1, 21);
    }

    #[test]
    fn only_a_change_is_told_and_processes_are_read_once() {
        let (home, mut told) = (two("change"), Told::default());
        let dir = home.join(".claude");
        let mut system = running(&["claude"]);
        for _ in 0..3 { system.pass(&home, true, 20, &mut told); }
        assert_eq!((system.told(), system.asked.get(), system.back()), (1, 1, resume_of(ID)));
        for (message, expected) in [(false, command(&["claude"], None)), (true, resume_of(OTHER))] {
            write_session(&dir, 20, OTHER, message);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), expected, "a new conversation is empty until its first message");
        }
        std::fs::write(dir.join("sessions/20.json"), json!({"pid": 20, "sessionId": OTHER, "cwd": MOVED}).to_string()).unwrap();
        system.pass(&home, true, 20, &mut told);
        assert_eq!((system.back().unwrap().cwd.as_deref(), system.told(), system.asked.get()), (Some(MOVED), 4, 1));
        // Another core, or the same after a crash, is told again.
        let pane = system.front("t1", 20);
        tend(&[pane], true, &home, 2, &system, &mut told);
        assert_eq!((system.told(), system.asked.get()), (5, 2));
    }

    #[test]
    fn news_is_another_agent_or_another_conversation() {
        let mut system = running(&["claude"]).with("t2", 30, 10, &["codex"]);
        let now = |system: &mut Fake, front: u32| { let panes = [system.front("t1", front), system.front("t2", 30)]; (news(&panes), news(&[panes[1].clone(), panes[0].clone()])) };
        let (before, other_way) = now(&mut system, 20);
        assert_eq!(before, other_way);
        system.hook("t1", &[(RESUME_LABEL, "x")]);
        assert_eq!(now(&mut system, 20).0, before, "not the app's own label");
        assert_ne!(now(&mut system, 10).0, before);
        system.opened("t2", 30, "codex/x");
        assert_ne!(now(&mut system, 20).0, before);
    }

    #[test]
    fn a_program_that_reports_for_itself_is_left_alone_with_options_nobody_knows() {
        let home = two("itself");
        for argv in [&["copilot", "--allow-all"][..], &["node", "/opt/homebrew/bin/copilot", "--allow-all"], &["pi", "--extension", "x"]] {
            let (mut system, mut told) = (running(&["claude"]).with("t1", 30, 10, argv), Told::default());
            system.pass(&home, true, 30, &mut told);
            assert_eq!((system.told(), system.labels.borrow().len()), (0, 0), "{argv:?}: the hook must not take back what it reported");
            system.pass(&home, true, 20, &mut told);
            system.pass(&home, true, 30, &mut told);
            assert_eq!(system.told(), 1, "{argv:?}");
            // Claude in front again has to be told again.
            system.pass(&home, true, 20, &mut told);
            assert_eq!((system.told(), system.back()), (2, resume_of(ID)), "{argv:?}");
        }
    }

    #[test]
    fn an_agent_in_front_again_is_told_once() {
        let (home, mut told) = (two("again"), Told::default());
        let mut system = running(&["claude"]).with("t1", 30, 10, &["vim"]);
        for front in [20, 10, 30, 20, 20] { system.pass(&home, true, front, &mut told); }
        assert_eq!((system.told(), system.back()), (1, resume_of(ID)));
        // It ended, and another one is there.
        system.end(20);
        system.pass(&home, true, 10, &mut told);
        let mut system = system.with("t1", 40, 10, &["claude"]);
        write_session(&home.join(".claude"), 40, ID, true);
        system.pass(&home, true, 40, &mut told);
        assert_eq!((system.told(), system.back()), (2, resume_of(ID)));
    }

    #[test]
    fn files_an_earlier_process_left_are_not_this_ones() {
        let home = home("stale");
        write_session(&home.join(".claude"), 20, ID, true);
        let mut later = running(&["claude"]);
        later.change(20).0["started_ms"] = (crate::model::now_ms() + 60_000).into();
        assert_eq!(later.once(&home), None);
        let path = home.join(".claude/sessions/20.json");
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1000)).unwrap();
        let at = |started_ms| written(&path, started_ms).unwrap().is_some();
        assert!(at(1_000_000));
        assert_eq!(at(1_000_500), cfg!(target_os = "linux"), "only Linux rounds start times");
        assert!(!at(1_002_000));
        std::fs::remove_file(&path).unwrap();
        std::fs::create_dir(&path).unwrap();
        assert_eq!(running(&["claude"]).once(&home), None, "a session is a file");
    }

    #[test]
    fn a_moved_folder_comes_back_with_the_agent() {
        let home = home("moved");
        let dir = home.join("alternate");
        for folder in ["sessions", "projects/-work"] { std::fs::create_dir_all(dir.join(folder)).unwrap(); }
        write_session(&dir, 20, ID, true);
        let variable = format!("CLAUDE_CONFIG_DIR={}", dir.display());
        let expected = command(&["env", &variable, "claude"], Some(ID));
        assert_eq!(running(&["claude"]).moved(dir.to_str().unwrap()).once(&home), expected.filter(|_| !cfg!(windows)), "Windows has no `env`");
        assert_eq!(running(&["claude"]).moved("alternate").once(&home), None, "a relative one depends on where it was set");
    }

    #[test]
    fn what_cannot_come_back_as_it_was_does_not_come_back() {
        let home = two("strict");
        for argv in [&["claude", "--new-option"][..], &["claude", "--model"], &["claude", "--append-system-prompt", "two\nlines"], &["opencode", "--auto"]] {
            let mut system = running(argv);
            system.opened("t1", 20, &format!("{}/{ID}", argv[0]));
            // Another client had it come back.
            system.hook("t1", &[(RESUME_LABEL, &format!("{{\"agent\":\"{}\",\"pid\":20,\"started_ms\":{},\"argv\":[\"x\"]}}", argv[0], started(20)))]);
            assert_eq!(system.once(&home), None, "{argv:?}");
            assert_eq!(system.told(), 1, "what the core may have is taken back");
            assert!(system.label_of("t1").ends_with("\"argv\":[]}"), "and by the hook too");
        }
        // Another client had the same agent come back.
        let mut system = running(&["gemini"]);
        assert_eq!((system.once(&home), system.told()), (None, 0), "one that never does");
    }

    #[test]
    fn a_command_the_core_refuses_leaves_no_earlier_one() {
        let (home, mut told) = (two("refused"), Told::default());
        let mut system = running(&["claude"]);
        system.refused = Some(OTHER);
        for (id, expected) in [(ID, resume_of(ID)), (OTHER, None), (OTHER, None)] {
            write_session(&home.join(".claude"), 20, id, true);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), expected);
        }
        assert_eq!(system.told(), 2, "and it is not asked again and again");
    }

    #[test]
    fn an_agent_without_a_real_session_does_not_come_back() {
        let home = two("silent");
        for session in [json!({"pid": 20, "kind": "print", "sessionId": ID, "cwd": WORK}), json!({"pid": 20, "sessionId": "../../x", "cwd": WORK}), json!({"pid": 7, "sessionId": ID, "cwd": WORK}), json!({"pid": 20, "sessionId": ID, "cwd": "work"})] {
            std::fs::write(home.join(".claude/sessions/20.json"), session.to_string()).unwrap();
            assert_eq!(running(&["claude"]).once(&home), None, "{session}");
        }
    }

    #[test]
    fn terminals_of_both_clients_count_and_no_popup_of_apollo_tui() {
        let record = |labels: Value| json!({"address": "t1", "state": "live", "keep": true, "pid": 10, "parent": null, "labels": labels, "foreground": {"pid": 20, "argv": ["claude"]}});
        let ours = record(json!({"apollo.by": "app"}));
        let front = Some((20, words(&["claude"])));
        assert_eq!(pane(&ours, &HashMap::new()), Some(Pane { address: "t1".into(), front, labels: BTreeMap::from([("apollo.by".into(), "app".into())]) }));
        for (path, value) in [("/state", json!("finished")), ("/keep", json!(false)), ("/labels", json!({}))] {
            let mut other = ours.clone();
            *other.pointer_mut(path).unwrap() = value;
            assert_eq!(pane(&other, &HashMap::new()), None, "{path}");
        }
        let mut there = ours.clone();
        there["address"] = "box/t1".into();
        assert!(pane(&there, &HashMap::new()).is_some());
        // Lost, or not read yet: still one of them.
        let mut lost = ours.clone();
        lost["foreground"] = Value::Null;
        assert_eq!(pane(&lost, &HashMap::new()).unwrap().front, None);
        for labels in [json!({"apollo.pane": "w1:p1"}), json!({"apollo.pane": "w1:p1", "apollo.by": "tui"})] { assert!(pane(&record(labels), &HashMap::new()).is_some()); }
        let theirs = record(json!({"apollo.by": "app", "tui.popup": "1"}));
        assert_eq!(pane(&theirs, &HashMap::from([("t1".to_owned(), theirs.clone())])), None);
        let mut helper = ours.clone();
        helper["parent"] = "t2".into();
        let live = |labels: Value| HashMap::from([
            ("t1".to_owned(), helper.clone()),
            ("t2".to_owned(), json!({"address": "t2", "labels": {}, "parent": "t3"})),
            ("t3".to_owned(), json!({"address": "t3", "labels": labels, "parent": "t2"})),
        ]);
        assert_eq!(pane(&helper, &live(json!({"tui.helper": "x"}))), None);
        assert!(pane(&helper, &live(json!({"tuition": "x"}))).is_some());
    }

    #[test]
    fn programs_that_only_name_an_agent_are_none() {
        let home = two("names");
        for argv in [&["vim", "claude"][..], &["node", "server.js", "claude"], &["node", "/bin/copilot-relay"], &["zsh"]] {
            let mut system = running(argv);
            system.pass(&home, true, 20, &mut Told::default());
            assert_eq!((system.told(), system.labels.borrow().len()), (0, 0), "{argv:?}");
        }
    }

    #[test]
    fn the_agent_in_front_comes_back_beside_others_and_from_within_them() {
        let home = two("front");
        for parent in [10, 20] {
            let (mut system, mut told) = (running(&["claude"]).with("t1", 30, parent, &["claude"]), Told::default());
            for (front, expected) in [(20, ID), (30, OTHER), (30, OTHER), (20, ID), (30, OTHER)] {
                system.pass(&home, true, front, &mut told);
                assert_eq!(system.back(), resume_of(expected), "{front} in front, 30 started by {parent}");
            }
            assert_eq!(system.told(), 4, "one word a change");
        }
    }

    #[test]
    fn one_that_cannot_come_back_leaves_no_other_to_come_instead() {
        let home = two("instead");
        let changes: [(&str, fn(&mut (Value, BTreeMap<String, String>))); 4] = [
            ("an unknown option", |p| p.0["argv"] = json!(["claude", "--new-option"])),
            ("a relative folder", |p| { p.1.insert("CLAUDE_CONFIG_DIR".into(), "relative".into()); }),
            ("no session", |p| p.0["started_ms"] = (crate::model::now_ms() + 60_000).into()),
            ("no hook", |p| p.0["argv"] = json!(["codex"])),
        ];
        for (what, change) in changes {
            // Beside the other, and the one that started it.
            for (front, other, parent) in [(30, 20, 10), (20, 30, 20)] {
                let mut system = running(&["claude"]).with("t1", 30, parent, &["claude"]);
                let mut told = Told::default();
                change(system.change(front));
                system.pass(&home, true, other, &mut told);
                assert!(system.back().is_some());
                system.pass(&home, true, front, &mut told);
                assert_eq!(system.back(), None, "{what}, {front} in front");
            }
        }
    }

    #[test]
    fn whatever_goes_wrong_is_right_again_by_the_next_good_pass() {
        let home = two("wrong");
        let faults: [(&str, fn(&mut Fake)); 3] = [
            ("a core that takes nothing", |f| f.busy = true),
            ("the new one can't be read", |f| f.hidden = vec![30]),
            ("no process list", |f| f.blind = true),
        ];
        for (what, fault) in faults {
            for reopened in [false, true] {
                let mut system = running(&["claude"]).with("t1", 30, 20, &["claude"]);
                let mut told = Told::default();
                system.pass(&home, true, 20, &mut told);
                if reopened { told = Told::default(); }
                fault(&mut system);
                for _ in 0..2 {
                    system.pass(&home, true, 30, &mut told);
                    assert_eq!(system.back(), resume_of(ID), "{what}: nothing half done");
                }
                system = Fake { hidden: vec![], blind: false, busy: false, ..system };
                system.pass(&home, true, 30, &mut told);
                assert_eq!(system.back(), resume_of(OTHER), "{what}, reopened: {reopened}");
            }
        }
    }

    #[test]
    fn a_session_that_cannot_be_read_for_a_moment_keeps_its_command() {
        let home = two("moment");
        let (mut system, mut told) = (running(&["claude"]), Told::default());
        system.pass(&home, true, 20, &mut told);
        std::fs::rename(home.join(".claude"), home.join("away")).unwrap();
        for _ in 0..2 {
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), resume_of(ID));
        }
    }

    /// What core lists in front on Windows once it brought one back, and with npm's `.cmd`.
    #[test]
    fn an_agent_is_found_behind_what_started_it_on_windows() {
        let home = home("behind");
        let helper = |argv: &[&str], parent: u32| {
            let mut fake = Fake { os: Os::Windows, ..running(argv) }.with("t1", 40, 10, &[r"C:\core\apollo-core.exe", "__resume", "x.json"]);
            fake.change(20).0["parent"] = parent.into();
            fake
        };
        for (mut system, expected) in [
            (helper(&["claude.exe"], 40), true),
            (helper(&["claude.exe"], 41).with("t1", 41, 40, &["cmd.exe", "/c", "claude.cmd"]), true),
            (helper(&["claude.exe"], 40).with("t1", 30, 40, &["claude.exe"]), false),
            (helper(&["claude.exe"], 10), false),
        ] {
            // It has no process groups.
            for (process, _) in system.processes.get_mut("t1").unwrap() { process["group"] = Value::Null; }
            system.opened("t1", 20, "claude/x");
            system.pass(&home, true, 40, &mut Told::default());
            assert_eq!(system.back().map(|c| c.argv), expected.then(|| words(&["claude", "--resume", "x"])));
        }
    }

    #[test]
    fn a_conversation_in_two_terminals_comes_back_in_the_newest() {
        let home = two("twice");
        write_session(&home.join(".claude"), 30, ID, true);
        let mut system = running(&["claude"]).with("t2", 11, 1, &["-zsh"]).with("t2", 30, 11, &["claude"]).with("box/t1", 50, 1, &["claude"]);
        let both = |system: &Fake| (system.back_in("t1"), system.back_in("t2"));
        let mut told = Told::default();
        system.pass(&home, true, 20, &mut told);
        assert_eq!(both(&system), (resume_of(ID), None));
        let panes = [("t1", 20), ("t2", 30)];
        system.busy = true;
        system.tend(&home, true, &panes, &mut told);
        assert_eq!(both(&system), (resume_of(ID), None));
        system.busy = false;
        for _ in 0..2 { system.tend(&home, true, &panes, &mut told); }
        assert_eq!((both(&system), system.told()), ((None, resume_of(ID)), 2), "in one step, and once: {:?}", system.said);
        // A new window decides the same.
        system.tend(&home, true, &panes, &mut Told::default());
        assert_eq!(both(&system), (None, resume_of(ID)));
        // Another machine has its own core.
        system.opened("box/t1", 50, &format!("claude/{ID}"));
        system.tend(&home, true, &[("t1", 20), ("t2", 30), ("box/t1", 50)], &mut told);
        assert_eq!(system.said.borrow().last().unwrap().0, "box/t1");
        // Put aside with Ctrl+Z there, it still has the conversation. Ended, it hasn't.
        let shell = [("t1", 20), ("t2", 11)];
        let before = system.told();
        system.tend(&home, true, &shell, &mut told);
        assert_eq!(system.told(), before);
        system.end(30);
        system.tend(&home, true, &shell, &mut told);
        assert_eq!(both(&system), (resume_of(ID), None));
    }

    /// An older terminal that goes to the conversation of a newer one gets a shell, not the one it left.
    #[test]
    fn a_terminal_that_goes_to_the_conversation_of_a_newer_one_loses_its_own() {
        let home = two("moves");
        let mut system = running(&["claude"]).with("t2", 11, 1, &["-zsh"]).with("t2", 30, 11, &["claude"]);
        let (mut told, panes) = (Told::default(), [("t1", 20), ("t2", 30)]);
        let both = |system: &Fake| (system.back_in("t1"), system.back_in("t2"));
        system.tend(&home, true, &panes, &mut told);
        assert_eq!(both(&system), (resume_of(ID), resume_of(OTHER)));
        write_session(&home.join(".claude"), 20, OTHER, true);
        // Its hook was first, and took it from the newer one.
        system.said.borrow_mut().push(("t1".into(), 20, resume_of(OTHER)));
        // Until the newer one has it, nothing is taken from the older one.
        system.deaf = Some("t2");
        system.tend(&home, true, &panes, &mut told);
        assert_eq!((both(&system), system.told()), ((resume_of(OTHER), None), 3));
        system.deaf = None;
        for _ in 0..3 { system.tend(&home, true, &panes, &mut told); }
        assert_eq!((both(&system), system.told()), ((None, resume_of(OTHER)), 5), "in this order, and once: {:?}", system.said);
        // Without a hook, and in a new window: core still has the one that it left.
        let mut system = Fake { said: Default::default(), ..system };
        system.said.borrow_mut().push(("t1".into(), 20, resume_of(ID)));
        system.tend(&home, true, &panes, &mut Told::default());
        assert_eq!(both(&system), (None, resume_of(OTHER)));
        // The newer one ended.
        system.end(30);
        system.tend(&home, true, &[("t1", 20), ("t2", 11)], &mut told);
        assert_eq!(both(&system), (resume_of(OTHER), None));
    }

    /// The newer one can't have it, so what the older one has is all there is.
    #[test]
    fn a_conversation_is_only_given_up_for_a_terminal_that_has_it() {
        let home = two("gives-up");
        write_session(&home.join(".claude"), 20, OTHER, true);
        let mut system = running(&["claude"]).with("t2", 11, 1, &["-zsh"]).with("t2", 30, 11, &["claude", "--verbose"]);
        system.refused = Some("--verbose");
        let (mut told, panes) = (Told::default(), [("t1", 20), ("t2", 30)]);
        system.said.borrow_mut().push(("t1".into(), 20, resume_of(OTHER)));
        for _ in 0..3 { system.tend(&home, true, &panes, &mut told); }
        assert_eq!((system.back_in("t1"), system.back_in("t2")), (resume_of(OTHER), None), "{:?}", system.said);
        assert_eq!(system.told(), 2, "it is asked once");
    }

    /// An older terminal goes from one conversation that a newer one has to another one of those.
    #[test]
    fn a_second_switch_leaves_the_conversation_with_the_newer_terminal() {
        const THIRD: &str = "33333333-2222-3333-4444-555555555555";
        let home = two("switches");
        let dir = home.join(".claude");
        write_session(&dir, 40, THIRD, true);
        write_session(&dir, 20, OTHER, true);
        let mut system = running(&["claude"]).with("t2", 11, 1, &["-zsh"]).with("t2", 30, 11, &["claude"]).with("t3", 12, 1, &["-zsh"]).with("t3", 40, 12, &["claude"]);
        let (mut told, panes) = (Told::default(), [("t1", 20), ("t2", 30), ("t3", 40)]);
        system.tend(&home, true, &panes, &mut told);
        write_session(&dir, 20, THIRD, true);
        // Its hook was first, and took it from the newer one.
        system.said.borrow_mut().push(("t1".into(), 20, resume_of(THIRD)));
        for _ in 0..3 { system.tend(&home, true, &panes, &mut told); }
        assert_eq!(["t1", "t2", "t3"].map(|t| system.back_in(t)), [None, resume_of(OTHER), resume_of(THIRD)], "{:?}", system.said);
    }

    /// After a crash core's helper starts it by `cmd`, and stays in front the whole time.
    #[test]
    fn npms_claude_that_starts_just_now_on_windows_is_looked_for_again() {
        let home = home("windows-starts");
        write_session(&home.join(".claude"), 20, ID, true);
        let mut told = Told::default();
        let mut system = Fake { os: Os::Windows, processes: BTreeMap::new(), ..running(&["x"]) }.with("t1", 10, 1, &["pwsh.exe"]).with("t1", 15, 10, &[r"C:\core\apollo-core.exe", "__resume", "x.json"]).with("t1", 16, 15, &["cmd.exe", "/d", "/c", r"C:\npm\claude.CMD --resume x"]);
        for starts in [true, false] {
            if starts {
                // One that takes long is not asked for all the time.
                let mut told = Told::default();
                let front = |system: &mut Fake| {
                    let pane = system.front("t1", 15);
                    for (process, _) in system.processes.get_mut("t1").unwrap() { process["group"] = Value::Null; }
                    pane
                };
                for _ in 0..50 { let pane = front(&mut system); tend(&[pane], true, &home, 1, &system, &mut told); }
                assert_eq!(system.asked.replace(0), 7);
            }
            if !starts { system = system.with("t1", 20, 16, &["node", r"C:\npm\\node_modules\@anthropic-ai\claude-code\cli.js", "--resume", ID]); }
            for _ in 0..2 {
                let pane = system.front("t1", 15);
                for (process, _) in system.processes.get_mut("t1").unwrap() { process["group"] = Value::Null; }
                tend(&[pane], true, &home, 1, &system, &mut told);
            }
            if starts { assert!(system.told() == 0 && system.labels.borrow().is_empty(), "what core has stays: {:?} {:?}", system.said, system.labels); }
        }
        assert_eq!((system.back().map(|command| command.argv), system.told()), (Some(words(&["claude", "--resume", ID])), 1));
    }

    /// Core lists what its hook said, and the hook missed the first message.
    #[test]
    fn a_first_message_that_the_hook_missed_counts() {
        let home = home("missed");
        let mut system = running(&["claude"]);
        system.opened("t1", 20, &format!("claude/{ID}"));
        system.hook("t1", &[(NEW_LABEL, "20")]);
        let mut told = Told::default();
        for (message, comes_back) in [(false, false), (true, true)] {
            write_session(&home.join(".claude"), 20, ID, message);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back().unwrap().argv.contains(&ID.to_owned()), comes_back, "{:?}", system.said);
        }
        // Its file can't be read any more, and another window looks: it stays so.
        std::fs::remove_file(home.join(".claude/sessions/20.json")).unwrap();
        for told in [&mut told, &mut Told::default()] {
            system.pass(&home, true, 20, told);
            assert!(system.back().unwrap().argv.contains(&ID.to_owned()), "{:?}", system.said);
        }
    }

    /// Its session file says another conversation, and that one's file its first message: nothing else
    /// has to be watched, and nothing for one whose hook says it all.
    #[test]
    fn the_files_of_an_agent_without_its_hook_are_watched() {
        let home = home("files");
        let mut system = running(&["claude"]);
        let mut told = Told::default();
        let file = |folder: &str, below, name: String| File { folder: home.join(".claude").join(folder), below, name };
        let sessions = file("sessions", false, "20.json".into());
        for (message, files) in [(false, vec![file("projects", true, format!("{ID}.jsonl")), sessions.clone()]), (true, vec![sessions.clone()])] {
            write_session(&home.join(".claude"), 20, ID, message);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(told.files().into_iter().collect::<Vec<_>>(), files);
        }
        system.pass(&home, false, 20, &mut told);
        assert!(told.files().is_empty(), "none comes back");
        system.opened("t1", 20, &format!("claude/{ID}"));
        system.pass(&home, true, 20, &mut told);
        assert!(told.files().is_empty(), "its hook says it");
        // The hook says that it has no message yet, and can miss that one.
        write_session(&home.join(".claude"), 20, ID, false);
        system.hook("t1", &[(NEW_LABEL, "20")]);
        system.pass(&home, true, 20, &mut told);
        assert_eq!(told.files().len(), 2);
    }

    /// npm's Claude Code as Windows lists it: no groups, and one program in front.
    #[test]
    fn npms_claude_comes_back_on_windows() {
        let home = home("windows");
        write_session(&home.join(".claude"), 20, ID, true);
        let node = [r"C:\Program Files\nodejs/node.exe", r"C:\npm\prefix/node_modules/@anthropic-ai/claude-code/cli.js", "--model", "opus", "--permission-mode", "plan", "the first message"];
        for (shell, parent) in [(&["pwsh.exe"][..], 10), (&["cmd.exe"], 15)] {
            let mut system = Fake { os: Os::Windows, processes: BTreeMap::new(), ..running(&["x"]) }.with("t1", 10, 1, shell).with("t1", 15, 10, &["cmd.exe", "/c", "claude.cmd"]).with("t1", 20, parent, &node);
            let mut told = Told::default();
            let pane = system.front("t1", 20);
            for list in system.processes.values_mut() { for (process, _) in list { process["group"] = Value::Null; } }
            tend(&[pane], true, &home, 1, &system, &mut told);
            assert!(system.back().is_some_and(|command| command.argv.ends_with(&words(&["--model", "opus", "--permission-mode", "plan", "--resume", ID]))), "{:?}", system.said);
        }
    }

    /// Core started it again, and its hook said nothing yet: it can be lost once more before that.
    #[test]
    fn an_agent_that_was_started_again_keeps_its_conversation_before_its_hook_says_it() {
        let home = home("again-and-again");
        for terminal in ["t1", "box/t1"] {
            for (argv, conversation, folder, expected, start) in [
                (&["claude", "--verbose", "--resume", "x1"][..], "claude/x1", "", &["claude", "--verbose", "--resume", "x1"][..], r#""--resume","{conversation}""#),
                (&["codex", "resume", "x2", "--yolo"], "codex/x2", "/moved", &["env", "CODEX_HOME=/moved", "codex", "resume", "x2", "--yolo"], r#""resume","{conversation}""#),
                (&["copilot", "--resume=x3"], "copilot/x3", "", &["copilot", "--resume=x3"], r#""--resume={conversation}""#),
            ] {
                let agent = conversation.split_once('/').unwrap().0;
                let mut system = Fake { processes: BTreeMap::new(), os: Os::Linux, ..running(argv) }.with(terminal, 10, 1, &["-zsh"]).with(terminal, 40, 10, argv);
                if !folder.is_empty() { system.change(40).1.insert("CODEX_HOME".into(), folder.into()); }
                let resume = format!("{{\"agent\":\"{agent}\",\"pid\":20,\"started_ms\":{},\"argv\":[\"{agent}\",{start}]}}", started(20));
                let before = [(CONVERSATION_LABEL, conversation), (PID_LABEL, "20"), (FOLDER_LABEL, folder), (NEW_LABEL, "20"), (RESUME_LABEL, &resume)];
                system.hook(terminal, &before);
                let mut told = Told::default();
                // Core can't list one that starts just then: the app looks again.
                system.partial = true;
                system.tend(&home, true, &[(terminal, 40)], &mut told);
                assert_eq!((system.told(), &system.labels.borrow()[terminal][RESUME_LABEL]), (0, &resume), "nothing half done");
                system.partial = false;
                for _ in 0..3 { system.tend(&home, true, &[(terminal, 40)], &mut told); }
                let labels = system.labels.borrow()[terminal].clone();
                assert_eq!((labels[CONVERSATION_LABEL].as_str(), labels[PID_LABEL].as_str(), labels[FOLDER_LABEL].as_str()), (conversation, "40", folder), "{terminal}");
                assert!(labels[RESUME_LABEL].contains("\"pid\":40,") && labels[NEW_LABEL].is_empty());
                assert_eq!(system.said.borrow()[..], [(terminal.to_owned(), 40, Some(Command { argv: words(expected), cwd: None, key: Some(conversation.into()) }))]);
                assert_eq!(told.conversations()[terminal].0, 40);

                // Another conversation, or none: what core has stays until the agent says which.
                system.hook(terminal, &before);
                system.hook(terminal, &[(CONVERSATION_LABEL, &format!("{agent}/other"))]);
                system.said.borrow_mut().clear();
                let mut told = Told::default();
                for _ in 0..3 { system.tend(&home, true, &[(terminal, 40)], &mut told); }
                assert_eq!((system.told(), system.labels.borrow()[terminal][PID_LABEL].as_str()), (0, "20"), "{argv:?}");
            }
        }
        // npm's launcher has the same words. The hook looks for the program, and takes one below the
        // process on the label for an agent inside of it.
        let line = ["/opt/bin/codex", "resume", "x"];
        let mut system = running(&["node", "/opt/node_modules/@openai/codex/bin/codex.js", "resume", "x"]).with("t1", 21, 20, &line);
        system.change(21).0["group"] = 20.into();
        system.opened("t1", 9, "codex/x");
        system.hook("t1", &[(RESUME_LABEL, r#"{"agent":"codex","pid":9,"started_ms":1,"argv":["codex","resume","{conversation}"]}"#)]);
        system.pass(&home, true, 20, &mut Told::default());
        assert_eq!((system.labels.borrow()["t1"][PID_LABEL].as_str(), system.said.borrow().last().unwrap().1), ("21", 21));
        // A message of a person that is the id of the one before opens nothing.
        for argv in [&["claude", ID][..], &["claude", "--name", ID], &["claude", &format!("--name={ID}")]] {
            let mut system = running(argv);
            system.opened("t1", 9, &format!("claude/{ID}"));
            system.hook("t1", &[(RESUME_LABEL, r#"{"agent":"claude","pid":9,"started_ms":1,"argv":["claude","--resume","{conversation}"]}"#)]);
            system.pass(&home, true, 20, &mut Told::default());
            assert_eq!((system.labels.borrow()["t1"][PID_LABEL].as_str(), system.told()), ("9", 0), "{argv:?}");
        }
    }

    /// What the app knew is of the process before.
    #[test]
    fn a_core_that_started_again_keeps_its_commands_until_the_agent_is_seen() {
        let (home, mut told) = (two("restart"), Told::default());
        let mut system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.told(), 1);
        system.end(20);
        let mut system = system.with("t1", 40, 10, &["claude", "--resume", ID]);
        system.blind = true;
        for _ in 0..2 {
            let pane = system.front("t1", 40);
            tend(&[pane], true, &home, 2, &system, &mut told);
        }
        assert_eq!(system.told(), 1, "{:?}", system.said);
    }

    /// Copilot and Pi report how they come back, and no other program is asked what it reported.
    #[test]
    fn a_command_that_no_client_set_is_never_taken_back() {
        let home = home("theirs");
        for argv in [&["copilot"][..], &["pi"], &["codex"], &["claude"], &["claude", "--new-option"], &["opencode", "--auto"]] {
            let (mut system, mut told) = (running(argv), Told::default());
            for _ in 0..2 { system.pass(&home, true, 20, &mut told); }
            // A new window, which finds the label of the one before.
            for _ in 0..2 { system.pass(&home, true, 20, &mut Told::default()); }
            assert_eq!(system.told(), 0, "{argv:?}");
            assert!(!system.label_of("t1").is_empty(), "its hook needs it: {argv:?}");
        }
        // After an agent that a client spoke for, their own report is the last word. Of others core has that one's.
        for (argv, told_then) in [(&["copilot"][..], 1), (&["pi"], 1), (&["codex"], 2)] {
            write_session(&home.join(".claude"), 20, ID, true);
            for reopened in [false, true] {
                let (mut system, mut told) = (running(&["claude"]).with("t1", 30, 10, argv), Told::default());
                system.pass(&home, true, 20, &mut told);
                if reopened { told = Told::default(); }
                for _ in 0..2 { system.pass(&home, true, 30, &mut told); }
                assert_eq!(system.told(), told_then, "{argv:?}, reopened: {reopened}");
            }
        }
    }

    /// `restore_agents` is this app's: what Apollo TUI started comes back as its own setting says.
    #[test]
    fn turned_off_what_apollo_tui_started_is_left_alone() {
        let home = two("tui");
        for (by, stays) in [("tui", true), ("app", false)] {
            let mut system = running(&["claude"]);
            system.hook("t1", &[("apollo.by", by)]);
            system.pass(&home, true, 20, &mut Told::default());
            let (before, label, mut told) = (system.told(), system.label_of("t1"), Told::default());
            for front in [20, 10, 20] { system.pass(&home, false, front, &mut told); }
            assert_eq!((system.back().is_some(), system.told() == before, system.label_of("t1") == label), (stays, stays, stays), "{by}");
            // Apollo TUI's own setting is off: it says so for this process, and this app stays out of it.
            let off = format!("{}\"argv\":[]}}", label.split_once("\"argv\":").unwrap().0);
            let mut system = Fake { said: Default::default(), ..system };
            system.hook("t1", &[(RESUME_LABEL, &off)]);
            for _ in 0..2 { system.pass(&home, true, 20, &mut told); }
            assert_eq!((system.back().is_none(), system.label_of("t1") == off), (stays, stays), "{by}");
        }
    }

    #[test]
    fn turned_off_none_comes_back() {
        let home = two("off");
        for kind in ["claude", "copilot"] {
            let mut system = running(&[kind]).with("t1", 30, 10, &["vim"]);
            system.opened("t1", 20, &format!("{kind}/{ID}"));
            // An earlier run of the app told the core. This one starts turned off, whatever is in front.
            for front in [20, 10, 30] {
                system.pass(&home, true, 20, &mut Told::default());
                assert!(system.back().is_some() && system.label_of("t1").contains("{conversation}"));
                let mut told = Told::default();
                system.pass(&home, false, front, &mut told);
                let before = system.told();
                for _ in 0..3 { system.pass(&home, false, front, &mut told); }
                assert_eq!((system.back(), system.told()), (None, before), "{kind}, {front} in front");
                // Nor by its hook, when no window is open.
                assert!(system.label_of("t1").ends_with("\"argv\":[]}"));
                // Turned on again.
                system.pass(&home, true, 20, &mut told);
                assert!(system.back().is_some());
            }
        }
        // While the core takes nothing, it is still to be told.
        let (mut system, mut told) = (running(&["claude"]), Told::default());
        system.pass(&home, true, 20, &mut told);
        system.busy = true;
        system.pass(&home, false, 20, &mut told);
        assert_eq!(system.back(), resume_of(ID));
        system.busy = false;
        system.pass(&home, false, 20, &mut told);
        assert_eq!(system.back(), None);
    }

    #[test]
    fn a_terminal_is_forgotten_when_it_goes() {
        let (home, mut told) = (two("forgotten"), Told::default());
        let mut system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        tend(&[Pane { front: None, ..system.front("t1", 20) }], true, &home, 1, &system, &mut told);
        assert_eq!(told.seen.len(), 1, "not while what is in front can't be read");
        system.tend(&home, true, &[], &mut told);
        assert_eq!(told.seen.len(), 0);
    }

    #[cfg(unix)]
    #[test]
    fn a_pipe_in_place_of_a_file_does_not_stall() {
        let home = home("pipe");
        let path = home.join("pipe");
        let name = std::ffi::CString::new(path.to_str().unwrap()).unwrap();
        assert_eq!(unsafe { libc::mkfifo(name.as_ptr(), 0o600) }, 0);
        assert!(open(&path).is_err() && has_message(&path, "x").is_none());
    }

    #[test]
    fn only_a_record_of_the_persons_is_a_message() {
        let home = home("records");
        let path = home.join("log");
        for (text, expected) in [
            ("{\"type\": \"user\", \"message\":\"hello\"}\n", true), ("{\"type\":\"mode\"}\n\n{\"message\":1,\"type\":\"user\"}", true),
            ("{\"type\":\"metadata\",\"source\":{\"type\":\"user\"}}\n", false), ("{\"type\":\"text\",\"text\":\"\\\"type\\\":\\\"user\\\"\"}\n", false),
            ("{\"type\":\"user\"", false), ("", false),
        ] {
            std::fs::write(&path, text).unwrap();
            assert_eq!(has_message(&path, "user"), Some(expected), "{text}");
        }
        assert_eq!(has_message(&home.join("missing"), "user"), Some(false));
    }

    #[test]
    fn a_process_tells_its_variables() {
        assert_eq!(environment(std::process::id()).unwrap().remove("PATH"), std::env::var("PATH").ok());
        assert!(environment(i32::MAX as u32 - 3).is_none());
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn process_arguments_are_not_its_environment() {
        let mut bytes = 4i32.to_ne_bytes().to_vec();
        bytes.extend(b"/bin/claude\0\0\0\0claude\0--tools\0\0HOME=argument\0HOME=/h\0A=1\0\0junk=1\0");
        let env = procargs(&bytes).unwrap();
        assert_eq!((env["HOME"].as_str(), env["A"].as_str(), env.len()), ("/h", "1", 2));
        assert!(procargs(&bytes[..3]).is_none());
    }

    #[test]
    fn the_core_is_asked_and_told_in_its_words() {
        let calls = Arc::new(std::sync::Mutex::new(Vec::new()));
        let seen = calls.clone();
        let core = |hello: Value| {
            let seen = seen.clone();
            crate::apc::stand_in(hello, move |method, params, _| {
                seen.lock().unwrap().push((method.to_owned(), params.clone()));
                Ok(json!({"machines": [{"name": "box", "facts": {"os": "windows"}}, {"name": "new", "facts": null}]}))
            })
        };
        assert_eq!(Cores::new(&core(json!({"resume_commands": false}))).os("t1"), None, "a core that keeps none is not asked");
        let cores = Cores::new(&core(json!({"resume_commands": true, "facts": {"os": "linux"}})));
        assert_eq!(["t1", "box/t1", "new/t1", "gone/t1"].map(|t| cores.os(t)), [Some(Os::Linux), Some(Os::Windows), None, None]);
        assert!(cores.is_here("t1") && !cores.is_here("box/t1"));
        cores.processes("box/t1").unwrap();
        cores.label("t1", &[(RESUME_LABEL, "text")]).unwrap();
        cores.resume("box/t1", 20, resume_of(ID).as_ref()).unwrap();
        cores.resume("t1", 20, None).unwrap();
        assert_eq!(*calls.lock().unwrap(), [
            ("machine.list".to_owned(), json!({})),
            ("terminal.processes".to_owned(), json!({"terminal": "box/t1"})),
            ("terminal.label".to_owned(), json!({"terminal": "t1", "labels": {"apollo.resume": "text"}})),
            ("terminal.resume".to_owned(), json!({"terminal": "box/t1", "argv": ["claude", "--resume", ID], "cwd": WORK, "how": "shell", "pid": 20, "key": format!("claude/{ID}")})),
            ("terminal.resume".to_owned(), json!({"terminal": "t1", "argv": null, "pid": 20})),
        ]);
    }

    /// The command that core has for a terminal, and for which process.
    fn word(told: &Told, terminal: &str) -> Option<((u32, u64), Command)> {
        let (who, command) = told.seen.get(terminal)?.told.as_ref()?;
        Some((*who, command.clone()?))
    }

    fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
        let end = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(found) = ready() { return found; }
            assert!(std::time::Instant::now() < end, "never: {what}{}", crate::on_core::screens());
            std::thread::sleep(Duration::from_millis(200));
        }
    }

    /// Of core, and of what holds its terminals.
    pub(crate) fn pids(core: &Core) -> (u64, Vec<u64>) {
        let status = core.call("server.status", json!({})).unwrap();
        let holders = status["holders"].as_array().unwrap().iter().map(|h| h["pid"].as_u64().unwrap()).collect();
        (status["pid"].as_u64().unwrap(), holders)
    }

    /// The core and what holds its terminals, killed at once, as when the computer fails.
    pub(crate) fn crash(core: &Core) {
        let (core, holders) = pids(core);
        std::iter::once(core).chain(holders).for_each(crate::on_core::kill);
    }

    /// The PATH with this folder first.
    pub(crate) fn path_with(folder: &Path) -> String {
        let path = std::env::var_os("PATH").unwrap();
        std::env::join_paths(std::iter::once(folder.into()).chain(std::env::split_paths(&path))).unwrap().into_string().unwrap()
    }

    /// The folder with a script in place of an agent, whose next conversation is the one in `next`. It
    /// keeps the files that Claude Code keeps, runs its hook if one is installed, and writes down its
    /// arguments.
    #[cfg(unix)]
    pub(crate) fn stand_in(home: &Path, kind: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join(kind), format!("#!/bin/sh\nexec perl -e 'exec {{ \"/bin/sh\" }} \"{kind}\", @ARGV' \"$HOME/bin/agent-{kind}\" \"$@\"\n")).unwrap();
        std::fs::write(bin.join(format!("agent-{kind}")), r#"
id=$(cat "$HOME/next"); all=$*
while [ $# -gt 0 ]; do case $1 in --resume | resume) id=$2;; esac; shift; done
# Then it is slow, and says nothing yet.
quiet=; [ ! -e "$HOME/quiet" ] || quiet=1
if [ KIND = claude ] && [ -z "$quiet" ]; then
  mkdir -p "$HOME/.claude/sessions" "$HOME/.claude/projects/p"
  echo '{"type":"user"}' >>"$HOME/.claude/projects/p/$id.jsonl"
  echo "{\"pid\":$$,\"sessionId\":\"$id\",\"cwd\":\"$PWD\",\"kind\":\"interactive\"}" >"$HOME/.claude/sessions/$$.json"
fi
for hook in "$HOME/.KIND/apollo-agent-state.sh" "$HOME/.KIND/hooks/apollo-agent-state.sh"; do
  [ ! -e "$hook" ] || [ -n "$quiet" ] || printf '{"hook_event_name":"SessionStart","session_id":"%s","transcript_path":"/x"}' "$id" | bash "$hook" session
done
echo "$APC_TERMINAL_ID $all" >>"$HOME/started"
while [ ! -e "$HOME/end-$id" ]; do sleep 0.2; done
"#.replace("KIND", kind)).unwrap();
        std::fs::set_permissions(bin.join(kind), std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    /// The same, as npm installs the agent on Windows. Core gives every program there the home of the account.
    #[cfg(windows)]
    pub(crate) fn stand_in(home: &Path, kind: &str) -> PathBuf {
        let bin = home.join("bin");
        let script = if kind == "claude" { r"node_modules\@anthropic-ai\claude-code\cli.js" } else { r"node_modules\@openai\codex\bin\codex.js" };
        std::fs::create_dir_all(bin.join(script).parent().unwrap()).unwrap();
        std::fs::write(bin.join(format!("{kind}.cmd")), format!("@node \"%~dp0{script}\" %*\r\n")).unwrap();
        std::fs::write(bin.join(kind), format!("#!/bin/sh\nexec node '{}' \"$@\"\n", bin.join(script).display())).unwrap();
        std::fs::write(bin.join(script), r#"
const fs = require("fs"), { join } = require("path"), home = HOME, all = process.argv.slice(2);
const at = all.findIndex((word) => ["--resume", "resume"].includes(word));
const id = at < 0 ? fs.readFileSync(join(home, "next"), "utf8").trim() : all[at + 1];
const quiet = fs.existsSync(join(home, "quiet"));
if ("KIND" === "claude" && !quiet) {
  for (const folder of ["sessions", "projects/p"]) fs.mkdirSync(join(home, ".claude", folder), { recursive: true });
  fs.appendFileSync(join(home, ".claude/projects/p", `${id}.jsonl`), '{"type":"user"}\n');
  fs.writeFileSync(join(home, ".claude/sessions", `${process.pid}.json`), JSON.stringify({ pid: process.pid, sessionId: id, cwd: process.cwd(), kind: "interactive" }));
}
for (const folder of ["", "hooks"]) {
  const hook = join(home, ".KIND", folder, "apollo-agent-state.ps1");
  if (quiet || !fs.existsSync(hook)) continue;
  const input = JSON.stringify({ hook_event_name: "SessionStart", session_id: id, transcript_path: "/x" });
  require("child_process").spawnSync("powershell", ["-NoProfile", "-ExecutionPolicy", "Bypass", "-File", hook, "session"], { input });
}
fs.appendFileSync(join(home, "started"), `${process.env.APC_TERMINAL_ID} ${all.join(" ")}\n`);
process.stdin.resume();
setInterval(() => { if (fs.existsSync(join(home, `end-${id}`))) process.exit(); }, 200);
"#.replace("KIND", kind).replace("HOME", &json!(home).to_string())).unwrap();
        bin
    }

    /// With a script in place of Claude Code. `scripts/on-core <test program>` runs it.
    #[test]
    fn a_conversation_comes_back_once_after_a_crash_on_a_real_core() {
        if std::env::var_os("APOLLO_ON_CORE").is_none() { return }
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
        crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
        let home = crate::mods::home();
        let bin = stand_in(&home, "claude");
        let started = || std::fs::read_to_string(home.join("started")).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();

        let core = Core::connect().unwrap();
        let path = path_with(&bin);
        // Core brings a command back only in PowerShell there, which is what a new tab has.
        let shell: &[&str] = if cfg!(windows) { &[] } else { &["/bin/sh", "-i"] };
        let open = |id: &str, line: &str| {
            std::fs::write(home.join("next"), id).unwrap();
            let run = json!({"argv": shell, "cwd": home, "literal": true, "keep": true, "env": {"PATH": path}, "labels": {"apollo.by": "app"}});
            let terminal = core.call("terminal.run", run).unwrap()["address"].as_str().unwrap().to_owned();
            let before = started().len();
            core.call("terminal.send", json!({"terminal": terminal, "text": line})).unwrap();
            until("its agent", || (started().len() > before).then_some(()));
            terminal
        };
        const THIRD: &str = "11111111-2222-3333-4444-555555555555";
        let first = open(ID, "claude --verbose");
        let second = open(ID, &format!("claude --resume {ID}"));
        let ended = open(OTHER, "claude");
        let alone = open(THIRD, "claude --model opus 'the first message'");
        // One the app told the core of, before it was started again with this turned off.
        const OFF: &str = "22222222-3333-4444-5555-666666666666";
        let off = open(OFF, "claude");
        let says = |on: bool| until("a word on it", || {
            let mut told = Told::default();
            let record = core.call("terminal.get", json!({"terminal": off})).unwrap();
            tend(&[pane(&record, &HashMap::new())?], on, &home, 1, &Cores::new(&core), &mut told);
            // Turned off, its label says so, whatever is in front.
            if on { word(&told, &off).map(drop) } else { told.seen[&off].wrote.as_ref().filter(|text| text.ends_with("\"argv\":[]}")).map(drop) }
        });
        says(true);
        // It is put aside by then. No shell of Windows can do that.
        if cfg!(unix) {
            core.call("terminal.keys", json!({"terminal": off, "keys": ["ctrl+z"]})).unwrap();
            until("the shell in front", || {
                let record = core.call("terminal.get", json!({"terminal": off})).unwrap();
                pane(&record, &HashMap::new())?.front.filter(|(_, argv)| argv[0] != "claude").map(drop)
            });
        }
        says(false);
        let mut told = Told::default();
        let mut pass = || {
            let list = core.call("terminal.list", json!({})).unwrap();
            let panes: Vec<_> = list["terminals"].as_array().unwrap().iter().filter(|t| t["address"] != off.as_str()).filter_map(|t| pane(t, &HashMap::new())).collect();
            tend(&panes, true, &home, 1, &Cores::new(&core), &mut told);
            panes.iter().filter(|p| word(&told, &p.address).is_some()).count()
        };
        until("the core knows three of the four", || (pass() == 3).then_some(()));
        std::fs::write(home.join(format!("end-{OTHER}")), "").unwrap();
        // The core lets go of one that ended after two seconds.
        std::thread::sleep(Duration::from_secs(5));
        assert_eq!(started().len(), 5);

        crash(&core);
        let core = until("the core again", || Core::connect().ok());
        let mut back = until("both agents", || Some(started()).filter(|s| s.len() >= 7))[5..].to_vec();
        until("every shell", || {
            let list = core.call("terminal.list", json!({})).unwrap();
            [&first, &second, &ended, &alone, &off].iter().all(|a| list["terminals"].as_array().unwrap().iter().any(|t| t["address"] == ***a && t["pid"].is_u64())).then_some(())
        });
        std::thread::sleep(Duration::from_secs(2));
        assert_eq!(started().len(), 7, "{:?}", started());
        back.sort();
        let mut expected = [format!("{second} --resume {ID}"), format!("{alone} --model opus --resume {THIRD}")];
        expected.sort();
        assert_eq!(back, expected);
    }

    /// What core said last, for a test that gives up.
    #[derive(Default)]
    struct Last(RefCell<String>);
    impl Drop for Last { fn drop(&mut self) { if std::thread::panicking() { eprintln!("{}", self.0.borrow()); } } }

    /// The whole way round, twice: Claude Code, or npm's package of a stand-in for it, on a core
    /// of its own. `scripts/test-resume` runs it. `RESUME_LIVE` is the line that starts it.
    #[test]
    #[ignore = "starts an agent on an isolated APC_SESSION=test-* core and crashes it"]
    fn claude_returns_to_its_conversation_after_a_crash() {
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("test-"));
        crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
        let mut core = Core::connect().unwrap();
        // The machine's own shell, as in a new tab.
        let run = json!({"argv": [], "cwd": env!("CARGO_MANIFEST_DIR"), "keep": true, "labels": {"apollo.by": "app"}});
        let run = core.call("terminal.run", run).unwrap();
        let t = run["address"].as_str().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        core.call("terminal.send", json!({"terminal": t, "text": std::env::var("RESUME_LIVE").unwrap()})).unwrap();
        let home = crate::mods::home();
        let mut before: Option<((u32, u64), Command)> = None;
        // Twice: what is brought back must be able to come back too.
        for round in ["set", "back in the same conversation", "back again"] {
            let (mut told, last) = (Told::default(), Last::default());
            before = until(round, || {
                let record = core.call("terminal.get", json!({"terminal": t})).ok()?;
                *last.0.borrow_mut() = format!("{record:#}\n{:#}", core.call("terminal.processes", json!({"terminal": t})).unwrap_or_default());
                tend(&[pane(&record, &HashMap::new())?], true, &home, 1, &Cores::new(&core), &mut told);
                let (who, command) = word(&told, t)?;
                let same = before.as_ref().is_none_or(|(last, before)| who != *last && before.argv == command.argv);
                (same && command.key.is_some()).then_some(Some((who, command)))
            });
            eprintln!("RESULT {round}: {:?}", before.as_ref().unwrap().1.argv);
            // The core gives up on one lost within ten seconds of coming back.
            std::thread::sleep(Duration::from_secs(12));
            crash(&core);
            // CI's Windows user is an administrator, and one that this test started would be too: such a
            // core brings nothing back. The first one was started the same way.
            if let Some(script) = std::env::var_os("RESUME_UNELEVATED") {
                let start = format!("{} server start", crate::core_bin::path().display());
                let ran = std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]).arg(script).arg(start).status().unwrap();
                assert!(ran.success(), "{ran}");
                until("the core started", || std::process::Command::new(crate::core_bin::path()).args(["server", "status"]).output().unwrap().status.success().then_some(()));
            }
            core = until("the core again", || Core::connect().ok());
        }
        core.call("terminal.kill", json!({"terminal": t})).unwrap();
    }
}
