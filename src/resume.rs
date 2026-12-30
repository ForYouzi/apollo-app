//! Claude Code back in its own conversation after a crash or a restart.
//!
//! apollo-core starts a lost kept terminal's program again from a command that the program
//! reported (OSC 7577) or a client set. Claude Code reports none, so the app sets it: it finds
//! the conversation from Claude's own files, by process id. The core checks that the process
//! belongs to that terminal, and forgets the command once Claude exits on its own. The app
//! never types, kills or starts anything in a terminal.
//!
//! Programs that report for themselves (Copilot, pi) are left alone: they know better, such
//! as which permissions were taken away since they started.
//!
//! Claude comes back exactly as it was started or not at all: with an option this file
//! doesn't know, or one the core can't keep, the pane gets a shell, as without this. A
//! conversation open in two terminals comes back in one of them.
//!
//! Terminals on this computer only, and not in WSL: the files and the variable that moves
//! them are read here.

#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows::environment;

use crate::apc::{Core, error_kind};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// What the core keeps at most.
const LONGEST: usize = 8192;
const MOST_ARGS: usize = 64;

/// A terminal of the app's, and what the core lists in front there.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    address: String,
    front: Option<(u32, Vec<String>)>,
}

/// A running process, as `terminal.processes` has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Process {
    pid: u32,
    parent: u32,
    started_ms: u64,
    argv: Vec<String>,
}

/// What the app asks the core and the system for.
pub trait System {
    /// Every process of a terminal. None: it can't tell now.
    fn processes(&self, terminal: &str) -> Option<Vec<Process>>;
    /// A variable of a process, empty without one. None: it can't be read. The core doesn't tell
    /// variables, so this is read here.
    fn variable(&self, pid: u32, name: &str) -> Option<String>;
    /// What a lost terminal starts again, as long as `pid` runs. None: only a shell.
    fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()>;
}

type Command = (Vec<String>, String);

/// How to start a Claude again, and in which conversation: none while it has no message.
#[derive(Debug, Clone, PartialEq)]
struct Return {
    command: Command,
    conversation: Option<String>,
}

/// The Claude in front of a terminal: found once, as long as the core lists the same there.
struct Agent {
    listed: (u32, Vec<String>),
    process: Process,
    /// Its CLAUDE_CONFIG_DIR.
    moved: String,
}

/// What the core was last told about a terminal.
struct Word {
    who: (u32, u64),
    back: Option<Return>,
    /// Another program was in front since, or it is another core: it may have heard otherwise.
    old: bool,
}

/// A terminal, its Claude by process and start time, and what the core is to know of it.
type Wish = (String, (u32, u64), Option<Return>);

fn conversation(back: &Option<Return>) -> Option<&str> {
    back.as_ref()?.conversation.as_deref()
}

/// By address.
#[derive(Default)]
pub struct Told {
    generation: u64,
    agents: HashMap<String, Agent>,
    words: HashMap<String, Word>,
}

/// The listed terminal, if it is one the app may speak for. `live` has every other one.
pub fn pane(record: &Value, live: &HashMap<String, Value>) -> Option<Pane> {
    let address = record["address"].as_str().filter(|a| !a.contains('/'))?;
    let ours = record.pointer("/labels/apollo.space").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if !ours || record["state"] != "live" || record["keep"] != true || crate::apc::of_apollo_tui(address, live) {
        return None;
    }
    let front = || {
        let argv = record.pointer("/foreground/argv")?.as_array()?.iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<_>>()?;
        Some((u32::try_from(record.pointer("/foreground/pid")?.as_u64()?).ok()?, argv))
    };
    Some(Pane { address: address.to_owned(), front: front() })
}

/// The program `argv` runs, its folder with a `/` at each end, and where it stands: npm
/// installs run as `node <script>`.
fn program(argv: &[String]) -> Option<(String, String, usize)> {
    let split = |path: &str| {
        let path = if cfg!(windows) { path.replace('\\', "/").to_lowercase() } else { path.to_owned() };
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", &path));
        (name.strip_suffix(".exe").filter(|_| cfg!(windows)).unwrap_or(name).to_owned(), format!("/{folder}/"))
    };
    let (name, folder) = split(argv.first()?);
    if !matches!(name.as_str(), "node" | "bun") {
        return Some((name, folder, 0));
    }
    let at = argv.iter().skip(1).position(|a| !a.starts_with('-'))? + 1;
    let (name, folder) = split(&argv[at]);
    Some((name, folder, at))
}

/// Where Claude Code stands in `argv`, if that is what it runs.
fn claude(argv: &[String]) -> Option<usize> {
    let (name, folder, at) = program(argv)?;
    (name == "claude" || name == "cli.js" && folder.contains("/@anthropic-ai/claude-code/")).then_some(at)
}

/// It says itself how it comes back.
fn reports_itself(argv: &[String]) -> bool {
    program(argv).is_some_and(|(name, folder, _)| matches!(name.as_str(), "copilot" | "pi") || folder.contains("/@github/copilot/"))
}

/// What the core lists in front on Windows while Claude runs behind it: its own helper,
/// which started it again, and npm's `claude.cmd`.
fn starts_another(argv: &[String]) -> bool {
    cfg!(windows) && program(argv).is_some_and(|(name, ..)| name == "cmd" || matches!(name.as_str(), "apc" | "apollo-core") && argv.get(1).is_some_and(|a| a == "__resume"))
}

/// The process in front, past those that only started it.
fn front(listed: u32, here: &[Process]) -> u32 {
    let mut pid = listed;
    for _ in 0..4 {
        if !here.iter().any(|p| p.pid == pid && starts_another(&p.argv)) {
            return pid;
        }
        let mut children = here.iter().filter(|p| p.parent == pid);
        match (children.next(), children.next()) {
            (Some(child), None) => pid = child.pid,
            _ => return listed,
        }
    }
    listed
}

/// The options Claude can come back with, by how they take values, and those that only
/// picked a conversation or started it (`gone`), which must not be used twice.
struct Options {
    alone: &'static [&'static str],
    one: &'static [&'static str],
    /// One value, then any that don't look like options.
    many: &'static [&'static str],
    maybe: &'static [&'static str],
    gone_alone: &'static [&'static str],
    gone_one: &'static [&'static str],
    gone_maybe: &'static [&'static str],
}

const CLAUDE: Options = Options {
    alone: &[
        "--allow-account-switch", "--allow-dangerously-skip-permissions", "--dangerously-skip-permissions", "--ax-screen-reader",
        "--bare", "--brief", "--chrome", "--no-chrome", "--disable-slash-commands", "--exclude-dynamic-system-prompt-sections",
        "--ide", "--restricted", "--safe-mode", "--strict-mcp-config", "--verbose",
    ],
    one: &[
        "--model", "--permission-mode", "--effort", "--agent", "--agents", "--append-system-prompt", "--append-system-prompt-file",
        "--system-prompt", "--system-prompt-file", "--system-prompt-snapshot", "--settings", "--setting-sources", "--fallback-model",
        "--plugin-dir", "--plugin-url", "--autocompact", "--debug-file", "--remote-control-session-name-prefix",
    ],
    many: &["--add-dir", "--allowedTools", "--allowed-tools", "--disallowedTools", "--disallowed-tools", "--tools", "--mcp-config", "--betas"],
    maybe: &["--debug", "-d", "--prompt-suggestions", "--remote-control"],
    gone_alone: &["--continue", "-c", "--fork-session"],
    // The conversation keeps the name it has now.
    gone_one: &["--name", "-n", "--session-id"],
    gone_maybe: &["--resume", "-r", "--from-pr", "--worktree", "-w"],
};

/// The options to start Claude with again, without a first message. None: one isn't
/// known here, so what it allows or takes away can't be promised.
fn kept(args: &[String]) -> Option<Vec<String>> {
    let o = &CLAUDE;
    let (mut out, mut args) = (Vec::new(), args.iter().peekable());
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            continue;
        }
        if let Some((name, _)) = arg.split_once('=') {
            if [o.one, o.many, o.maybe].iter().any(|l| l.contains(&name)) {
                out.push(arg.clone());
            } else if ![o.gone_one, o.gone_maybe].iter().any(|l| l.contains(&name)) {
                return None;
            }
            continue;
        }
        let has = |list: &[&str]| list.contains(&arg.as_str());
        let mut taken = vec![arg.clone()];
        // A required value is the next word, even one that looks like an option.
        if has(o.one) || has(o.many) || has(o.gone_one) {
            taken.push(args.next()?.clone());
        }
        if has(o.maybe) || has(o.gone_maybe) {
            taken.extend(args.next_if(|a| !a.starts_with('-')).cloned());
        }
        if has(o.many) {
            while let Some(value) = args.next_if(|a| !a.starts_with('-')) {
                taken.push(value.clone());
            }
        }
        if [o.alone, o.one, o.many, o.maybe].iter().any(|l| has(l)) {
            out.append(&mut taken);
        } else if ![o.gone_alone, o.gone_one, o.gone_maybe].iter().any(|l| has(l)) {
            return None;
        }
    }
    Some(out)
}

/// Conversation ids name files and go on a command line: only real ones count.
fn is_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12]) && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_hexdigit()))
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
fn written(path: &Path, process: &Process) -> std::io::Result<Option<SystemTime>> {
    let meta = match std::fs::metadata(path) {
        Err(e) if is_absent(&e) => return Ok(None),
        meta => meta?,
    };
    Ok(Some(meta.modified()?).filter(|at| meta.is_file() && *at + SLACK >= UNIX_EPOCH + Duration::from_millis(process.started_ms)))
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

struct Session {
    id: String,
    cwd: String,
    /// It has a message. One without can't be resumed: Claude just starts again.
    started: bool,
}

fn session(dir: &Path, process: &Process) -> Option<Session> {
    let path = dir.join("sessions").join(format!("{}.json", process.pid));
    let file: Value = serde_json::from_reader(open(&path).ok()?.take(1 << 20)).ok()?;
    if written(&path, process).ok()?.is_none() || file["pid"].as_u64() != Some(process.pid.into()) || file["kind"].as_str().is_some_and(|k| k != "interactive") || file["spare"] == true {
        return None;
    }
    let id = file["sessionId"].as_str().filter(|id| is_id(id))?.to_owned();
    let mut started = false;
    for project in std::fs::read_dir(dir.join("projects")).ok()? {
        // One that can't be read isn't an empty conversation: say nothing rather than start anew.
        started |= has_message(&project.ok()?.path().join(format!("{id}.jsonl")), "user")?;
    }
    Some(Session { id, cwd: file["cwd"].as_str()?.to_owned(), started })
}

/// How to bring this Claude back. None: it can't be read just now. Some(None): it can't come
/// back as it is.
fn back(agent: &Agent, home: &Path) -> Option<Option<Return>> {
    let Agent { process, moved, .. } = agent;
    // Its folder, when a variable moved it, must come back too.
    let dir = if moved.is_empty() { home.join(".claude") } else { PathBuf::from(moved) };
    let at = claude(&process.argv)?;
    if !dir.is_absolute() {
        return Some(None);
    }
    let session = session(&dir, process)?;
    let back = || {
        // `env` starts it with the folder a one-time variable gave it. Windows has none.
        let mut argv: Vec<String> = match moved.as_str() {
            "" => Vec::new(),
            _ if cfg!(windows) => return None,
            dir => vec!["env".into(), format!("CLAUDE_CONFIG_DIR={dir}")],
        };
        argv.push("claude".into());
        argv.extend(kept(&process.argv[at + 1..])?);
        if session.started {
            argv.extend(["--resume".into(), session.id.clone()]);
        }
        let cwd = Some(session.cwd.clone()).filter(|d| Path::new(d).is_absolute())?;
        let fits = argv.len() <= MOST_ARGS && argv.iter().map(String::len).sum::<usize>() <= LONGEST;
        (fits && argv.iter().chain([&cwd]).all(|a| !a.chars().any(char::is_control)))
            .then(|| Return { command: (argv, cwd), conversation: session.started.then(|| session.id.clone()) })
    };
    Some(back())
}

/// The Claude in front of this terminal. None: it can't tell now. Some(None): none is.
fn agent(pane: &Pane, listed: &(u32, Vec<String>), system: &dyn System) -> Option<Option<Agent>> {
    if claude(&listed.1).is_none() && !starts_another(&listed.1) {
        return Some(None);
    }
    // The core's list has every argument; what it lists in front can lack empty ones.
    let here = system.processes(&pane.address)?;
    let pid = front(listed.0, &here);
    let process = here.into_iter().find(|p| p.pid == pid)?;
    if claude(&process.argv).is_none() {
        return Some(None);
    }
    let moved = system.variable(pid, "CLAUDE_CONFIG_DIR")?;
    Some(Some(Agent { listed: listed.clone(), process, moved }))
}

/// Tells the core how to bring back the Claude in front in each pane; with `on` false
/// (`restore_agents`), that none comes back, once for each terminal: an earlier run of the app may
/// have told it. Off the UI thread. `generation` counts the cores the app was connected to.
pub fn tend(panes: &[Pane], on: bool, home: &Path, generation: u64, system: &dyn System, told: &mut Told) {
    if told.generation != generation {
        told.generation = generation;
        told.agents.clear();
        told.words.values_mut().for_each(|word| word.old = true);
    }
    let here: HashSet<&str> = panes.iter().map(|p| p.address.as_str()).collect();
    told.agents.retain(|address, _| here.contains(address.as_str()));
    told.words.retain(|address, _| here.contains(address.as_str()));
    let mut backs: Vec<Wish> = Vec::new();
    for pane in panes {
        let Some(listed) = &pane.front else { continue };
        if reports_itself(&listed.1) {
            // What it reports counts now, and isn't the app's to take back.
            told.words.remove(&pane.address);
            continue;
        }
        if !on {
            // The core has a command only while its Claude runs, in front or put aside.
            if told.words.get(&pane.address).is_none_or(|word| word.old) && let Some(here) = system.processes(&pane.address) {
                match here.iter().find(|p| claude(&p.argv).is_some()) {
                    Some(p) => backs.push((pane.address.clone(), (p.pid, p.started_ms), None)),
                    None => drop(told.words.insert(pane.address.clone(), Word { who: (0, 0), back: None, old: false })),
                }
            }
            continue;
        }
        // One behind another program may change without the core listing it.
        if !told.agents.get(&pane.address).is_some_and(|a| a.listed == *listed && claude(&listed.1).is_some()) {
            // What isn't certain waits for the next pass: a guess could bring the wrong one back.
            let Some(found) = agent(pane, listed, system) else { continue };
            told.agents.remove(&pane.address);
            let Some(found) = found else {
                if let Some(word) = told.words.get_mut(&pane.address) { word.old = true; }
                continue;
            };
            told.agents.insert(pane.address.clone(), found);
        }
        let agent = &told.agents[&pane.address];
        let who = (agent.process.pid, agent.process.started_ms);
        // Its files can't be read just now: it still has what it had.
        let back = back(agent, home).unwrap_or_else(|| told.words.get(&pane.address).filter(|w| w.who == who).and_then(|w| w.back.clone()));
        backs.push((pane.address.clone(), who, back));
    }
    let front: HashSet<String> = backs.iter().map(|(address, ..)| address.clone()).collect();
    if on {
        one_of_each(&mut backs, system, told);
    } else {
        backs.extend(told.words.iter().filter(|(address, _)| !front.contains(*address)).map(|(address, word)| (address.clone(), word.who, None)));
    }
    backs.retain(|(address, who, back)| told.words.get(address).is_none_or(|w| w.old && front.contains(address) || w.who != *who || w.back != *back));
    // What is taken back goes first, so no conversation is ever kept for two terminals.
    backs.sort_by_key(|(.., back)| back.is_some());
    let mut held = HashSet::new();
    for (address, who, back) in backs {
        if conversation(&back).is_some_and(|c| held.contains(c)) {
            continue;
        }
        let command = back.as_ref().map(|b| &b.command);
        let done = match system.resume(&address, who.0, command) {
            // One it can't keep must not leave an earlier one to come instead.
            Err(e) if error_kind(&e) == Some("invalid_params") && command.is_some() => system.resume(&address, who.0, None),
            done => done,
        };
        match done {
            Ok(()) => {
                crate::logs::ended(&format!("resume {address}"));
                told.words.insert(address, Word { who, back, old: false });
            }
            Err(e) if matches!(error_kind(&e), Some("finished" | "not_found")) => drop(told.words.remove(&address)),
            // The next pass tries again.
            Err(e) => {
                crate::logs::failing(&format!("resume {address}"), crate::logs::Level::Error, format_args!(
                    "the conversation in {} would not come back after a restart: {}", crate::logs::terminal(&address), crate::logs::why(e.as_ref())
                ));
                if let Some(word) = told.words.get_mut(&address) {
                    word.old = true;
                    held.extend(conversation(&word.back).map(str::to_owned));
                }
            }
        }
    }
}

/// Leaves every conversation to one terminal, the one it was opened in last: two that come back
/// in it would write over each other. Also one put aside with Ctrl+Z counts.
fn one_of_each(backs: &mut Vec<Wish>, system: &dyn System, told: &mut Told) {
    let wanted: HashSet<&str> = backs.iter().filter_map(|(.., back)| conversation(back)).collect();
    let aside: Vec<_> = told.words.iter()
        .filter(|(address, word)| !backs.iter().any(|(a, ..)| a == *address) && conversation(&word.back).is_some_and(|c| wanted.contains(c)))
        .map(|(address, word)| (address.clone(), word.who, word.back.clone())).collect();
    for (address, who, back) in aside {
        // It may be over since: then the core has forgotten it, and nothing is in the way.
        if system.processes(&address).is_some_and(|here| !here.iter().any(|p| (p.pid, p.started_ms) == who)) {
            told.words.remove(&address);
        } else {
            backs.push((address, who, back));
        }
    }
    let mut last: HashMap<String, (u64, String)> = HashMap::new();
    for (address, (_, started), back) in backs.iter() {
        let Some(conversation) = conversation(back) else { continue };
        let last = last.entry(conversation.to_owned()).or_default();
        *last = std::mem::take(last).max((*started, address.clone()));
    }
    for (address, _, back) in backs {
        if conversation(back).is_some_and(|c| last[c].1 != *address) { *back = None; }
    }
}

/// The core, and this computer.
pub struct Here(Arc<Core>);

impl Here {
    /// None where nothing can come back: this core keeps no commands (as administrator), or
    /// its programs run in WSL, where neither their files nor their variables can be read here.
    pub fn new(core: &Arc<Core>) -> Option<Here> {
        (core.hello["resume_commands"] != false && crate::wsl::active().is_none()).then(|| Here(core.clone()))
    }
}

/// The core's answer to `terminal.processes`.
fn processes(answer: &Value) -> Vec<Process> {
    let number = |v: &Value| v.as_u64().and_then(|n| u32::try_from(n).ok());
    let words = |v: &Value| v.as_array().into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)).collect();
    answer["processes"].as_array().into_iter().flatten().filter_map(|p| {
        Some(Process { pid: number(&p["pid"])?, parent: number(&p["parent"])?, started_ms: p["started_ms"].as_u64()?, argv: words(&p["argv"]) })
    }).collect()
}

impl System for Here {
    fn processes(&self, terminal: &str) -> Option<Vec<Process>> {
        Some(processes(&self.0.call("terminal.processes", json!({"terminal": terminal})).ok()?))
    }
    fn variable(&self, pid: u32, name: &str) -> Option<String> {
        Some(environment(pid)?.remove(name).unwrap_or_default())
    }
    fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()> {
        let params = match command {
            Some((argv, cwd)) => json!({"terminal": terminal, "argv": argv, "cwd": cwd, "how": "shell", "pid": pid}),
            None => json!({"terminal": terminal, "argv": null}),
        };
        self.0.call("terminal.resume", params).map(drop)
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

/// Whether a process with this number runs on this computer. When nobody can say, it does.
#[cfg(unix)]
pub fn runs(pid: u32) -> bool {
    let Ok(pid) = libc::pid_t::try_from(pid) else { return true };
    // SAFETY: signal 0 only asks.
    unsafe { libc::kill(pid, 0) == 0 || std::io::Error::last_os_error().raw_os_error() != Some(libc::ESRCH) }
}

#[cfg(windows)]
pub use windows::runs;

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

#[cfg(all(test, unix))]
pub(crate) use tests::{claude_stand_in, crash, pids};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::apc::RpcError;
    use std::cell::{Cell, RefCell};
    use std::collections::BTreeMap;

    const ID: &str = "98eb3f24-ff28-46d9-b8ef-923a94959ad1";
    const OTHER: &str = "0baf6529-a466-4813-ad07-5edfed0205d8";
    /// Folders the agent works in.
    const WORK: &str = if cfg!(windows) { r"C:\work" } else { "/work" };
    const MOVED: &str = if cfg!(windows) { r"C:\moved" } else { "/moved" };

    /// A core with the terminals t1 (mostly) and t2. The shell is 10, the program in front mostly 20.
    #[derive(Default)]
    struct Fake {
        /// With what CLAUDE_CONFIG_DIR is there.
        processes: BTreeMap<u32, (Process, String)>,
        second: Vec<u32>,
        /// Its variables can't be read now.
        hidden: Vec<u32>,
        /// The core lists no processes now.
        blind: bool,
        /// The core takes no command now.
        busy: bool,
        asked: Cell<usize>,
        /// Every command it was given, or that there is none.
        said: RefCell<Vec<(String, u32, Option<Command>)>>,
    }

    impl System for Fake {
        fn processes(&self, terminal: &str) -> Option<Vec<Process>> {
            self.asked.set(self.asked.get() + 1);
            (!self.blind).then(|| self.on(terminal).cloned().collect())
        }
        fn variable(&self, pid: u32, name: &str) -> Option<String> {
            assert_eq!(name, "CLAUDE_CONFIG_DIR");
            (!self.hidden.contains(&pid)).then(|| self.processes[&pid].1.clone())
        }
        fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()> {
            let fail = |kind: &str| Err(RpcError(json!({"message": "no", "data": {"kind": kind}})).into());
            if self.busy { return fail("unavailable"); }
            let ours = |(argv, _): &Command| argv.iter().map(String::len).sum::<usize>() <= LONGEST && argv.len() <= MOST_ARGS && argv[0] != "refused";
            if command.is_some_and(|c| !ours(c) || !self.on(terminal).any(|p| p.pid == pid)) { return fail("invalid_params"); }
            self.said.borrow_mut().push((terminal.into(), pid, command.cloned()));
            Ok(())
        }
    }

    fn process(pid: u32, parent: u32, argv: &[&str]) -> Process {
        Process { pid, parent, started_ms: 1_000_000, argv: argv.iter().map(|a| a.to_string()).collect() }
    }

    fn running(argv: &[&str]) -> Fake {
        Fake::default().with(process(10, 1, &["-zsh"])).with(process(20, 10, argv))
    }

    fn at(address: &str, pid: u32, argv: &[&str]) -> Pane {
        Pane { address: address.into(), front: Some((pid, argv.iter().map(|a| a.to_string()).collect())) }
    }

    impl Fake {
        fn with(mut self, process: Process) -> Self { self.processes.insert(process.pid, (process, String::new())); self }
        fn set(mut self, change: impl FnOnce(&mut Process)) -> Self { change(&mut self.processes.get_mut(&20).unwrap().0); self }
        fn on(&self, terminal: &str) -> impl Iterator<Item = &Process> {
            self.processes.values().map(|(p, _)| p).filter(move |p| self.second.contains(&p.pid) == (terminal == "t2"))
        }
        fn pane(&self, address: &str, pid: u32) -> Pane { Pane { address: address.into(), front: Some((pid, self.processes[&pid].0.argv.clone())) } }
        fn tend(&self, home: &Path, on: bool, panes: &[Pane], told: &mut Told) { tend(panes, on, home, 1, self, told); }
        fn pass(&self, home: &Path, on: bool, front: u32, told: &mut Told) { self.tend(home, on, &[self.pane("t1", front)], told); }
        /// What starts if the terminal is lost now: the last word, while its process runs.
        fn back_in(&self, terminal: &str) -> Option<Command> {
            let said = self.said.borrow();
            let (_, pid, command) = said.iter().rfind(|(t, ..)| t == terminal)?;
            command.clone().filter(|_| self.processes.contains_key(pid))
        }
        fn back(&self) -> Option<Command> { self.back_in("t1") }
        fn told(&self) -> usize { self.said.borrow().len() }
        fn once(&self, home: &Path) -> Option<Command> {
            self.pass(home, true, 20, &mut Told::default());
            self.back()
        }
    }

    fn command(argv: &[&str]) -> Option<Command> {
        Some((argv.iter().map(|a| a.to_string()).collect(), WORK.into()))
    }

    fn resume(id: &str) -> Option<Command> {
        command(&["claude", "--resume", id])
    }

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

    fn later() -> u64 {
        crate::model::now_ms() + 60_000
    }

    #[test]
    fn claude_comes_back_with_its_options_and_without_its_first_message() {
        let home = two("claude");
        let system = running(&["claude", "--model", "opus", "--permission-mode", "plan", "--resume", OTHER, "--tools", "", "--add-dir", "/a", "/b", "--verbose", "delete everything"]);
        assert_eq!(system.once(&home), command(&["claude", "--model", "opus", "--permission-mode", "plan", "--tools", "", "--add-dir", "/a", "/b", "--verbose", "--resume", ID]));
    }

    #[test]
    fn only_a_change_is_told_and_processes_are_read_once() {
        let (home, mut told) = (two("change"), Told::default());
        let dir = home.join(".claude");
        let system = running(&["claude"]);
        for _ in 0..3 { system.pass(&home, true, 20, &mut told); }
        assert_eq!((system.told(), system.asked.get(), system.back()), (1, 1, resume(ID)));
        for (message, expected) in [(false, command(&["claude"])), (true, resume(OTHER))] {
            write_session(&dir, 20, OTHER, message);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), expected, "a new conversation is empty until its first message");
        }
        std::fs::write(dir.join("sessions/20.json"), json!({"pid": 20, "sessionId": OTHER, "cwd": MOVED}).to_string()).unwrap();
        system.pass(&home, true, 20, &mut told);
        assert_eq!((system.back().unwrap().1.as_str(), system.told(), system.asked.get()), (MOVED, 4, 1));
        // Another core, or the same after a crash, is told again.
        tend(&[system.pane("t1", 20)], true, &home, 2, &system, &mut told);
        assert_eq!((system.told(), system.asked.get()), (5, 2));
    }

    #[test]
    fn an_empty_conversation_starts_again_as_it_was_started() {
        let home = home("empty");
        write_session(&home.join(".claude"), 20, ID, false);
        assert_eq!(running(&["claude", "--model", "opus", "hello"]).once(&home), command(&["claude", "--model", "opus"]));
    }

    #[test]
    fn a_program_that_reports_for_itself_is_left_alone() {
        let home = two("itself");
        for argv in [&["copilot", "--yolo"][..], &["node", "/opt/homebrew/bin/copilot"], &["node", "/lib/@github/copilot/npm-loader.js"], &["pi"]] {
            let (system, mut told) = (running(&["claude"]).with(process(30, 10, argv)), Told::default());
            system.pass(&home, true, 30, &mut told);
            system.pass(&home, false, 30, &mut told);
            assert_eq!((system.told(), system.asked.get()), (0, 0), "{argv:?} alone");
            // A Claude put aside for it: its report counts, and turning this off takes back nothing.
            system.pass(&home, true, 20, &mut told);
            for on in [true, false] { system.pass(&home, on, 30, &mut told); }
            assert_eq!(system.told(), 1, "{argv:?}");
            // Claude in front again has to be told again.
            system.pass(&home, true, 20, &mut told);
            assert_eq!((system.told(), system.back()), (2, resume(ID)), "{argv:?}");
        }
    }

    #[test]
    fn claude_in_front_again_is_told_again() {
        let (home, mut told) = (two("again"), Told::default());
        // An editor may report what to start again too.
        let system = running(&["claude"]).with(process(30, 10, &["vim"]));
        for (front, told_by_then) in [(20, 1), (10, 1), (30, 1), (20, 2), (20, 2)] {
            system.pass(&home, true, front, &mut told);
            assert_eq!(system.told(), told_by_then, "{front} in front");
        }
    }

    #[test]
    fn files_an_earlier_process_left_are_not_this_ones() {
        let home = home("stale");
        write_session(&home.join(".claude"), 20, ID, true);
        assert_eq!(running(&["claude"]).set(|p| p.started_ms = later()).once(&home), None);
        let path = home.join(".claude/sessions/20.json");
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1000)).unwrap();
        let at = |started_ms| written(&path, &Process { started_ms, ..process(1, 0, &[]) }).unwrap().is_some();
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
        let at = |dir: &str| {
            let mut system = running(&["claude"]);
            system.processes.get_mut(&20).unwrap().1 = dir.into();
            system.once(&home)
        };
        let variable = format!("CLAUDE_CONFIG_DIR={}", dir.display());
        let expected = command(&["env", &variable, "claude", "--resume", ID]);
        assert_eq!(at(dir.to_str().unwrap()), expected.filter(|_| !cfg!(windows)), "Windows has no `env`");
        assert_eq!(at("alternate"), None, "a relative one depends on where it was set");
    }

    #[test]
    fn what_cannot_come_back_as_it_was_does_not_come_back() {
        let home = two("strict");
        let long = "x".repeat(LONGEST);
        let many: Vec<String> = (0..70).map(|n| format!("/{n}")).collect();
        let many: Vec<&str> = ["claude", "--add-dir"].into_iter().chain(many.iter().map(|s| s.as_str())).collect();
        for argv in [&["claude", "--new-option"][..], &["claude", "--new-option=x"], &["claude", "--print"], &["claude", "--model"], &["claude", "--append-system-prompt", "two\nlines"], &["claude", "--append-system-prompt", &long], &many] {
            let system = running(argv);
            assert_eq!(system.once(&home), None, "{:?}", &argv[..2]);
            assert_eq!(system.told(), 1, "what the core may have is taken back");
        }
    }

    #[test]
    fn a_command_the_core_refuses_leaves_no_earlier_one() {
        struct Refuses(Fake);
        impl System for Refuses {
            fn processes(&self, terminal: &str) -> Option<Vec<Process>> { self.0.processes(terminal) }
            fn variable(&self, pid: u32, name: &str) -> Option<String> { self.0.variable(pid, name) }
            fn resume(&self, terminal: &str, pid: u32, command: Option<&Command>) -> anyhow::Result<()> {
                let refused = (vec!["refused".into()], WORK.into());
                self.0.resume(terminal, pid, command.map(|c| if c.0.iter().any(|a| a == OTHER) { &refused } else { c }))
            }
        }
        let (home, mut told) = (two("refused"), Told::default());
        let system = Refuses(running(&["claude"]));
        for (id, expected) in [(ID, resume(ID)), (OTHER, None), (OTHER, None)] {
            write_session(&home.join(".claude"), 20, id, true);
            tend(&[system.0.pane("t1", 20)], true, &home, 1, &system, &mut told);
            assert_eq!(system.0.back(), expected);
        }
        assert_eq!(system.0.told(), 2, "and it is not asked again and again");
    }

    #[test]
    fn a_value_is_never_read_as_an_option() {
        let keep = |args: &[&str]| kept(&args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        let some = |args: &[&str]| Some(args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(keep(&["--name", "--dangerously-skip-permissions"]), some(&[]));
        assert_eq!(keep(&["--append-system-prompt", "--dangerously-skip-permissions", "hi"]), some(&["--append-system-prompt", "--dangerously-skip-permissions"]));
        assert_eq!(keep(&["--append-system-prompt", "", "first message"]), some(&["--append-system-prompt", ""]));
        assert_eq!(keep(&["--effort=high", "-c", "--fork-session", "-n", "old name", "--debug", "--", "--verbose"]), some(&["--effort=high", "--debug"]));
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
    fn only_the_apps_own_local_terminals_count() {
        let record = |labels: Value| json!({"address": "t1", "state": "live", "keep": true, "pid": 10, "parent": null, "labels": labels, "foreground": {"pid": 20, "argv": ["claude"]}});
        let ours = record(json!({"apollo.space": "s"}));
        assert_eq!(pane(&ours, &HashMap::new()), Some(at("t1", 20, &["claude"])));
        for (path, value) in [("/address", json!("vps/t1")), ("/state", json!("finished")), ("/keep", json!(false)), ("/labels", json!({}))] {
            let mut other = ours.clone();
            *other.pointer_mut(path).unwrap() = value;
            assert_eq!(pane(&other, &HashMap::new()), None, "{path}");
        }
        // Lost, or not read yet: still one of the app's.
        let mut lost = ours.clone();
        lost["foreground"] = Value::Null;
        assert_eq!(pane(&lost, &HashMap::new()), Some(Pane { address: "t1".into(), front: None }));
        // Apollo TUI brings back its own, and what those started.
        let theirs = record(json!({"apollo.space": "s", "tui.pane": "1"}));
        assert_eq!(pane(&theirs, &HashMap::from([("t1".to_owned(), theirs.clone())])), None);
        let mut helper = ours.clone();
        helper["parent"] = "t2".into();
        let live = |labels: Value| HashMap::from([
            ("t1".to_owned(), helper.clone()),
            ("t2".to_owned(), json!({"address": "t2", "labels": {}, "parent": "t3"})),
            ("t3".to_owned(), json!({"address": "t3", "labels": labels, "parent": "t2"})),
        ]);
        assert_eq!(pane(&helper, &live(json!({"tui.space": "x"}))), None);
        assert!(pane(&helper, &live(json!({"tuition": "x"}))).is_some());
    }

    #[test]
    fn claude_is_told_from_programs_that_only_name_it() {
        let words = |argv: &[&str]| argv.iter().map(|a| a.to_string()).collect::<Vec<_>>();
        for argv in [&["vim", "claude"][..], &["bash", "claude"], &["node", "server.js", "claude"], &["node", "/bin/copilot-relay"], &["zsh"]] {
            assert_eq!(claude(&words(argv)), None, "{argv:?}");
        }
        assert!(claude(&words(&["node", "/lib/node_modules/@anthropic-ai/claude-code/cli.js"])).is_some());
        for argv in [&[r"C:\Users\me\.local\bin\Claude.EXE"][..], &["node.exe", r"C:\npm\node_modules\@anthropic-ai\claude-code\cli.js"]] {
            assert_eq!(claude(&words(argv)).is_some(), cfg!(windows), "{argv:?}");
        }
        for argv in [&[r"C:\core\apollo-core.exe", "__resume", "x.json"][..], &[r"C:\WINDOWS\system32\cmd.exe", "/c", "claude.cmd"]] {
            assert_eq!(starts_another(&words(argv)), cfg!(windows), "{argv:?}");
        }
    }

    #[test]
    fn the_agent_in_front_comes_back_beside_others_and_from_within_them() {
        let home = two("front");
        for parent in [10, 20] {
            let (system, mut told) = (running(&["claude"]).with(process(30, parent, &["claude"])), Told::default());
            for (front, expected) in [(20, ID), (30, OTHER), (30, OTHER), (20, ID), (30, OTHER)] {
                system.pass(&home, true, front, &mut told);
                assert_eq!(system.back(), resume(expected), "{front} in front, 30 started by {parent}");
            }
            assert_eq!(system.told(), 4, "one word a change");
        }
    }

    #[test]
    fn one_that_cannot_come_back_leaves_no_other_to_come_instead() {
        let home = two("instead");
        let changes: [(&str, fn(&mut (Process, String))); 3] = [
            ("an unknown option", |p| p.0.argv.push("--new-option".into())),
            ("a relative folder", |p| p.1 = "relative".into()),
            ("no session", |p| p.0.started_ms = later()),
        ];
        for (what, change) in changes {
            // Beside the other, and the one that started it.
            for (front, other, parent) in [(30, 20, 10), (20, 30, 20)] {
                let mut system = running(&["claude"]).with(process(30, parent, &["claude"]));
                let mut told = Told::default();
                change(system.processes.get_mut(&front).unwrap());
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
                let mut system = running(&["claude"]).with(process(30, 20, &["claude"]));
                let mut told = Told::default();
                system.pass(&home, true, 20, &mut told);
                if reopened { told = Told::default(); }
                fault(&mut system);
                for _ in 0..2 {
                    system.pass(&home, true, 30, &mut told);
                    assert_eq!(system.back(), resume(ID), "{what}: nothing half done");
                }
                system = Fake { hidden: vec![], blind: false, busy: false, ..system };
                system.pass(&home, true, 30, &mut told);
                assert_eq!(system.back(), resume(OTHER), "{what}, reopened: {reopened}");
            }
        }
    }

    #[test]
    fn a_session_that_cannot_be_read_for_a_moment_keeps_its_command() {
        let home = two("moment");
        let (system, mut told) = (running(&["claude"]), Told::default());
        system.pass(&home, true, 20, &mut told);
        std::fs::rename(home.join(".claude"), home.join("away")).unwrap();
        for _ in 0..2 {
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), resume(ID));
        }
    }

    /// What the core lists in front there once it brought one back, and with npm's `.cmd`.
    #[cfg(windows)]
    #[test]
    fn claude_is_found_behind_what_started_it() {
        let home = two("behind");
        let helper = || process(40, 10, &[r"C:\core\apollo-core.exe", "__resume", "x.json"]);
        for (system, expected) in [
            (running(&["claude"]).set(|p| p.parent = 40).with(helper()), resume(ID)),
            (running(&["claude"]).set(|p| p.parent = 41).with(helper()).with(process(41, 40, &["cmd.exe", "/c", "claude.cmd"])), resume(ID)),
            (running(&["claude"]).set(|p| p.parent = 40).with(helper()).with(process(30, 40, &["claude"])), None),
            (running(&["claude"]).with(helper()), None),
        ] {
            system.pass(&home, true, 40, &mut Told::default());
            assert_eq!(system.back(), expected);
        }
    }

    #[test]
    fn a_conversation_in_two_terminals_comes_back_in_the_last_one() {
        let home = two("twice");
        write_session(&home.join(".claude"), 30, ID, true);
        let mut system = running(&["claude"]).with(Process { started_ms: 2_000_000, ..process(30, 11, &["claude"]) });
        system.second = vec![30];
        let both = |system: &Fake| (system.back_in("t1"), system.back_in("t2"));
        let mut told = Told::default();
        system.pass(&home, true, 20, &mut told);
        assert_eq!(both(&system), (resume(ID), None));
        // Opened there too. While the first can't be taken back, the second isn't told.
        let panes = [system.pane("t1", 20), system.pane("t2", 30)];
        system.busy = true;
        system.tend(&home, true, &panes, &mut told);
        assert_eq!(both(&system), (resume(ID), None));
        system.busy = false;
        for _ in 0..2 { system.tend(&home, true, &panes, &mut told); }
        assert_eq!(both(&system), (None, resume(ID)));
        assert_eq!(system.told(), 3, "taken back first, then told: {:?}", system.said);
        // A new window decides the same.
        system.tend(&home, true, &panes, &mut Told::default());
        assert_eq!(both(&system), (None, resume(ID)));
        // Put aside with Ctrl+Z there, it still has the conversation. Ended, it hasn't.
        let shell = [system.pane("t1", 20), at("t2", 11, &["-zsh"])];
        system.tend(&home, true, &shell, &mut told);
        assert_eq!(both(&system), (None, resume(ID)));
        system.processes.remove(&30);
        system.tend(&home, true, &shell, &mut told);
        assert_eq!(both(&system), (resume(ID), None));
    }

    #[test]
    fn a_conversation_opened_again_elsewhere_moves_there() {
        let home = two("moves");
        write_session(&home.join(".claude"), 30, ID, true);
        let mut system = running(&["claude"]).with(Process { started_ms: 2_000_000, ..process(30, 11, &["claude"]) });
        system.second = vec![30];
        let mut told = Told::default();
        system.pass(&home, true, 20, &mut told);
        // The first was put aside: the second takes the conversation from it all the same.
        system.tend(&home, true, &[system.pane("t1", 10), system.pane("t2", 30)], &mut told);
        assert_eq!((system.back_in("t1"), system.back_in("t2")), (None, resume(ID)));
        // One without a message is no conversation yet: both start new.
        for pid in [20, 30] { write_session(&home.join(".claude"), pid, OTHER, false); }
        system.tend(&home, true, &[system.pane("t1", 20), system.pane("t2", 30)], &mut told);
        assert_eq!((system.back_in("t1"), system.back_in("t2")), (command(&["claude"]), command(&["claude"])));
    }

    #[test]
    fn turned_off_none_comes_back() {
        let home = two("off");
        let mut system = running(&["claude"]);
        // An earlier run of the app told the core. This one starts turned off, and says it once.
        system.pass(&home, true, 20, &mut Told::default());
        assert_eq!(system.back(), resume(ID));
        let mut told = Told::default();
        for _ in 0..3 { system.pass(&home, false, 20, &mut told); }
        assert_eq!((system.back(), system.told(), system.asked.get()), (None, 2, 2));
        // The same with it put aside, for the shell or an editor. A terminal without one is asked about once.
        for front in [10, 30] {
            let mut system = running(&["claude"]).with(process(30, 10, &["vim"])).with(process(40, 1, &["-zsh"]));
            system.second = vec![40];
            system.pass(&home, true, 20, &mut Told::default());
            let mut told = Told::default();
            for _ in 0..3 { system.tend(&home, false, &[system.pane("t1", front), system.pane("t2", 40)], &mut told); }
            assert_eq!((system.back(), system.told(), system.asked.get()), (None, 2, 3), "{front} in front");
            // Turned on again.
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), resume(ID));
        }
        system.said.borrow_mut().clear();
        system.pass(&home, true, 20, &mut told);
        std::fs::remove_file(home.join(".claude/sessions/20.json")).unwrap();
        system.busy = true;
        system.pass(&home, false, 20, &mut told);
        assert_eq!(system.back(), resume(ID));
        system.busy = false;
        for front in [10, 20] { system.pass(&home, false, front, &mut told); }
        assert_eq!((system.back(), system.told()), (None, 2), "also without its session, or put aside");
        write_session(&home.join(".claude"), 20, ID, true);
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), resume(ID), "and on again");
    }

    #[test]
    fn a_terminal_is_forgotten_when_it_goes() {
        let (home, mut told) = (two("forgotten"), Told::default());
        let system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        system.tend(&home, true, &[Pane { address: "t1".into(), front: None }], &mut told);
        assert_eq!((told.words.len(), told.agents.len()), (1, 1), "not while what is in front can't be read");
        system.tend(&home, true, &[], &mut told);
        assert_eq!((told.words.len(), told.agents.len()), (0, 0));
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
                Ok(json!({"processes": [
                    {"pid": 20, "parent": 10, "group": 20, "foreground": true, "name": "claude", "argv": ["claude", "--tools", ""], "cwd": "/", "started_ms": 5},
                    // Refused by the system: another person's.
                    {"pid": 21, "parent": 20, "name": "sudo"},
                ], "complete": false}))
            })
        };
        assert!(Here::new(&core(json!({"resume_commands": false}))).is_none(), "a core that keeps none is not asked");
        let here = Here::new(&core(json!({"resume_commands": true}))).unwrap();
        assert_eq!(here.processes("t1"), Some(vec![Process { started_ms: 5, ..process(20, 10, &["claude", "--tools", ""]) }]));
        here.resume("t1", 20, resume(ID).as_ref()).unwrap();
        here.resume("t1", 20, None).unwrap();
        assert_eq!(*calls.lock().unwrap(), [
            ("terminal.processes".to_owned(), json!({"terminal": "t1"})),
            ("terminal.resume".to_owned(), json!({"terminal": "t1", "argv": ["claude", "--resume", ID], "cwd": WORK, "how": "shell", "pid": 20})),
            ("terminal.resume".to_owned(), json!({"terminal": "t1", "argv": null})),
        ]);
    }

    fn until<T>(what: &str, mut ready: impl FnMut() -> Option<T>) -> T {
        let end = std::time::Instant::now() + Duration::from_secs(60);
        loop {
            if let Some(found) = ready() { return found; }
            assert!(std::time::Instant::now() < end, "never: {what}");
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
        let (kill, before): (_, &[&str]) = if cfg!(windows) { ("taskkill", &["/F", "/PID"]) } else { ("kill", &["-s", "KILL"]) };
        let (core, holders) = pids(core);
        for pid in std::iter::once(core).chain(holders) {
            assert!(std::process::Command::new(kill).args(before).arg(pid.to_string()).status().unwrap().success());
        }
    }

    /// The folder with a script in place of Claude Code, whose next conversation is the one in `next`.
    #[cfg(unix)]
    pub(crate) fn claude_stand_in(home: &Path) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let bin = home.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        // It is called `claude`, keeps the files Claude Code keeps, and writes down its arguments.
        std::fs::write(bin.join("claude"), "#!/bin/sh\nexec perl -e 'exec { \"/bin/sh\" } \"claude\", @ARGV' \"$HOME/bin/agent\" \"$@\"\n").unwrap();
        std::fs::write(bin.join("agent"), r#"
id=$(cat "$HOME/next"); [ "$1" = --resume ] && id=$2
mkdir -p "$HOME/.claude/sessions" "$HOME/.claude/projects/p"
echo '{"type":"user"}' >>"$HOME/.claude/projects/p/$id.jsonl"
echo "{\"pid\":$$,\"sessionId\":\"$id\",\"cwd\":\"$PWD\",\"kind\":\"interactive\"}" >"$HOME/.claude/sessions/$$.json"
echo "$APC_TERMINAL_ID $*" >>"$HOME/started"
while [ ! -e "$HOME/end-$id" ]; do sleep 0.2; done
"#).unwrap();
        std::fs::set_permissions(bin.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
        bin
    }

    /// With a script in place of Claude Code. `scripts/on-core <test program>` runs it.
    #[cfg(unix)]
    #[test]
    fn a_conversation_comes_back_once_after_a_crash_on_a_real_core() {
        if std::env::var_os("APOLLO_ON_CORE").is_none() { return }
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("dev-"), "never the person's core");
        crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
        let home = crate::mods::home();
        let bin = claude_stand_in(&home);
        let started = || std::fs::read_to_string(home.join("started")).unwrap_or_default().lines().map(str::to_owned).collect::<Vec<_>>();

        let core = Core::connect().unwrap();
        let path = format!("{}:{}", bin.display(), std::env::var("PATH").unwrap());
        let open = |id: &str, line: &str| {
            std::fs::write(home.join("next"), id).unwrap();
            let run = json!({"argv": ["/bin/sh", "-i"], "cwd": home, "literal": true, "keep": true, "env": {"PATH": path}, "labels": {"apollo.space": "s"}});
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
            tend(&[pane(&record, &HashMap::new())?], on, &home, 1, &Here::new(&core).unwrap(), &mut told);
            told.words.values().next().filter(|w| w.back.is_some() == on).map(drop)
        });
        says(true);
        // It is put aside by then.
        core.call("terminal.keys", json!({"terminal": off, "keys": ["ctrl+z"]})).unwrap();
        until("the shell in front", || {
            let record = core.call("terminal.get", json!({"terminal": off})).unwrap();
            pane(&record, &HashMap::new())?.front.filter(|(_, argv)| claude(argv).is_none()).map(drop)
        });
        says(false);
        let mut told = Told::default();
        let mut pass = || {
            let list = core.call("terminal.list", json!({})).unwrap();
            let panes: Vec<_> = list["terminals"].as_array().unwrap().iter().filter(|t| t["address"] != off.as_str()).filter_map(|t| pane(t, &HashMap::new())).collect();
            tend(&panes, true, &home, 1, &Here::new(&core).unwrap(), &mut told);
            told.words.values().filter(|w| w.back.is_some()).count()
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

    /// The whole way round, twice: Claude Code, or npm's package of a stand-in for it, on a core
    /// of its own. `scripts/test-resume` runs it. `RESUME_LIVE` is the line that starts it.
    #[test]
    #[ignore = "starts an agent on an isolated APC_SESSION=test-* core and crashes it"]
    fn claude_returns_to_its_conversation_after_a_crash() {
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("test-"));
        crate::core_bin::use_core(crate::core_bin::find(None).unwrap().expect("apollo-core on PATH"));
        let mut core = Core::connect().unwrap();
        // The machine's own shell, as in a new tab.
        let run = json!({"argv": [], "cwd": env!("CARGO_MANIFEST_DIR"), "keep": true, "labels": {"apollo.space": "s"}});
        let run = core.call("terminal.run", run).unwrap();
        let t = run["address"].as_str().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        core.call("terminal.send", json!({"terminal": t, "text": std::env::var("RESUME_LIVE").unwrap()})).unwrap();
        let home = crate::mods::home();
        let mut before: Option<((u32, u64), Command)> = None;
        // Twice: what is brought back must be able to come back too.
        for round in ["set", "back in the same conversation", "back again"] {
            let mut told = Told::default();
            before = until(round, || {
                let record = core.call("terminal.get", json!({"terminal": t})).ok()?;
                tend(&[pane(&record, &HashMap::new())?], true, &home, 1, &Here::new(&core).unwrap(), &mut told);
                let word = told.words.values().next()?;
                let (argv, cwd) = word.back.as_ref()?.command.clone();
                let same = before.as_ref().is_none_or(|(last, command)| word.who != *last && command.0 == argv);
                (same && argv.iter().any(|a| a == "--resume")).then(|| Some((word.who, (argv, cwd))))
            });
            eprintln!("RESULT {round}: {:?}", before.as_ref().unwrap().1.0);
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
