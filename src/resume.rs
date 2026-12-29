//! Claude Code back in its own conversation after a restart (#38).
//!
//! apollo-core (0.1.23 and later) starts a lost kept terminal's program again from the
//! command that program reported with OSC 7577. Claude Code reports none, so the app does
//! it for it, as the protocol allows a helper to: it finds the conversation from Claude's
//! own files, by process id, and writes the report to the pane's terminal. The core checks
//! the token and that the process belongs to that terminal, and forgets the command once
//! Claude exits on its own. The app never types, kills or starts anything in a terminal. An
//! older core gives no token, and then nothing is written.
//!
//! Programs that report for themselves (Copilot, pi) are left alone: they know better, such
//! as which permissions were taken away since they started.
//!
//! Claude comes back exactly as it was started or not at all: with an option this file
//! doesn't know, or one a report can't carry, the pane gets a shell, as without this.
//!
//! Terminals on this computer only, and not in WSL.

#[cfg(windows)]
pub mod windows;

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, HashMap};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const TOKEN: &str = "OSC7577_TOKEN";
/// What the core reads at most, prefix and terminator included.
const LONGEST: usize = 8192;
const MOST_ARGS: usize = 64;
/// A terminal is told again after this long: the agent's own output can garble a report, and
/// another window can tell it otherwise.
const AGAIN: u64 = 60;

/// A terminal of the app's with Claude in front, or a program it may have been left for.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    address: String,
    /// The terminal's first process, and the one in front.
    root: u32,
    front: u32,
}

/// A running process. It holds an environment: never print it.
#[derive(Clone)]
pub struct Process {
    pid: u32,
    parent: u32,
    /// The terminal device it is attached to; on Windows, the process that is its console.
    device: (u32, u32),
    started: SystemTime,
    argv: Vec<String>,
    env: HashMap<String, String>,
}

/// What the app asks the system for. None: it can't tell.
pub trait System {
    fn process(&self, pid: u32) -> Option<Process>;
    /// Whether the process that started then is over, for certain.
    fn gone(&self, pid: u32, started: SystemTime) -> bool;
    /// Every process on a terminal device.
    fn on(&self, device: (u32, u32)) -> Option<Vec<Process>>;
    /// Writes to the terminal `pid` is on, if it is still the process that started then.
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()>;
}

type Command = (Vec<String>, String);

/// A terminal, its Claudes, and what the core was last told about them.
struct Terminal {
    root: (u32, SystemTime),
    device: (u32, u32),
    /// Every Claude on it with a token, till it is over: when it started, and the token.
    agents: BTreeMap<u32, (SystemTime, String)>,
    /// The one to start again, by process and start time.
    front: Option<((u32, SystemTime), Command)>,
    /// The agents and the one in front as last told, and when.
    said: Option<(Vec<(u32, SystemTime)>, Option<((u32, SystemTime), Command)>, u64)>,
}

/// By address.
#[derive(Default)]
pub struct Told(HashMap<String, Terminal>);

/// The listed terminal, if it is one the app may report for.
pub fn pane(record: &Value) -> Option<Pane> {
    let address = record["address"].as_str().filter(|a| !a.contains('/'))?;
    let ours = record.pointer("/labels/apollo.space").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if !ours || record["state"] != "live" || record["keep"] != true {
        return None;
    }
    // Only which program it is: the core's Linux list leaves empty arguments out.
    let argv: Vec<String> = record.pointer("/foreground/argv")?.as_array()?.iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<_>>()?;
    if !(claude(&argv).is_some() || reports_itself(&argv) || starts_another(&argv)) {
        return None;
    }
    let number = |v: Option<&Value>| v.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    Some(Pane { address: address.to_owned(), root: number(record.get("pid"))?, front: number(record.pointer("/foreground/pid"))? })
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

/// A Claude left for one of these must not come back in its place.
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
    Ok(Some(meta.modified()?).filter(|at| meta.is_file() && *at + SLACK >= process.started))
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

/// How to start the conversation of this Claude again. None: it can't be read just now.
/// Some(None): it can't come back as it is.
fn conversation(process: &Process, home: &Path) -> Option<Option<Command>> {
    // Its folder, when a variable moved it, must come back too.
    let moved = process.env.get("CLAUDE_CONFIG_DIR").filter(|d| !d.is_empty());
    let dir = moved.map_or_else(|| home.join(".claude"), PathBuf::from);
    let at = claude(&process.argv)?;
    if !dir.is_absolute() {
        return Some(None);
    }
    let session = session(&dir, process)?;
    let command = || {
        // `env` starts it with the folder a one-time variable gave it. Windows has none.
        let mut argv: Vec<String> = match moved {
            Some(_) if cfg!(windows) => return None,
            Some(dir) => vec!["env".into(), format!("CLAUDE_CONFIG_DIR={dir}")],
            None => Vec::new(),
        };
        argv.push("claude".into());
        argv.extend(kept(&process.argv[at + 1..])?);
        if session.started {
            argv.extend(["--resume".into(), session.id.clone()]);
        }
        let cwd = Some(session.cwd.clone()).filter(|d| Path::new(d).is_absolute())?;
        (argv.len() <= MOST_ARGS && argv.iter().chain([&cwd]).all(|a| !a.chars().any(char::is_control))).then_some((argv, cwd))
    };
    Some(command())
}

fn is_token(token: &str) -> bool {
    (22..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn frame(pid: u32, command: Option<&Command>, token: &str, now: u64) -> Option<Vec<u8>> {
    let encode = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let command = match command {
        Some((argv, cwd)) => format!("argv={}:cwd={}", argv.iter().map(|a| encode(a)).collect::<Vec<_>>().join(","), encode(cwd)),
        None => "clear=1".into(),
    };
    let body = format!("pid={pid}:time={now}:{command}");
    let mac = Sha256::new().chain_update(&body).chain_update(":").chain_update(token).finalize();
    let frame = format!("\x1b]7577;{body}:mac={mac:x}\x1b\\").into_bytes();
    (frame.len() <= LONGEST).then_some(frame)
}

/// Tells the core about a terminal, whole: which agent to start again, and that no other is.
/// The core would choose among several by its own rules (one that started another goes first).
/// Nothing is sent while that is what it was told less than a minute ago.
fn tell(address: &str, t: &mut Terminal, now: &dyn Fn() -> u64, system: &dyn System) {
    let agents: Vec<_> = t.agents.iter().map(|(pid, (started, _))| (*pid, *started)).collect();
    let at = now();
    if t.said.as_ref().is_some_and(|(a, front, before)| *a == agents && *front == t.front && at < before + AGAIN) || t.agents.is_empty() {
        return;
    }
    let others = t.agents.iter().filter(|(pid, _)| t.front.as_ref().is_none_or(|((front, _), _)| front != *pid));
    let clears = others.map(|(pid, (_, token))| frame(*pid, None, token, at));
    let report = t.front.iter().map(|((pid, _), command)| frame(*pid, Some(command), &t.agents[pid].1, at));
    // In one write: the core never has a part of it for long.
    let Some(frames) = clears.chain(report).collect::<Option<Vec<_>>>() else { return };
    t.said = match system.write(t.root.0, t.root.1, t.device, &frames.concat()) {
        Ok(()) => Some((agents, t.front.clone(), at)),
        // A busy one is told on the next pass.
        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => None,
        Err(e) => {
            tracing::warn!("{address}: cannot tell the core how to bring its agent back: {e}");
            None
        }
    };
}

/// Tells the core how to bring back the Claude in front in each pane; with `on` false
/// (`restore_agents`), that none comes back in the terminals it was told about. Off the UI
/// thread. `now`, in seconds, is asked for each terminal: the core takes no report older
/// than a minute.
pub fn tend(panes: &[Pane], on: bool, home: &Path, now: &dyn Fn() -> u64, system: &dyn System, told: &mut Told) {
    let over = |t: &mut Terminal| t.agents.retain(|pid, (started, _)| !system.gone(*pid, *started));
    if !on {
        for (address, t) in &mut told.0 {
            over(t);
            t.front = None;
            tell(address, t, now, system);
        }
    }
    for pane in panes.iter().filter(|_| on) {
        // What isn't certain waits for the next pass: a guess could bring the wrong one back.
        let Some(root) = system.process(pane.root) else { continue };
        let Some(here) = system.on(root.device) else { continue };
        let t = told.0.entry(pane.address.clone()).or_insert_with(|| Terminal { root: (root.pid, root.started), device: root.device, agents: BTreeMap::new(), front: None, said: None });
        if t.root != (root.pid, root.started) || t.device != root.device {
            *t = Terminal { root: (root.pid, root.started), device: root.device, agents: BTreeMap::new(), front: None, said: None };
        }
        over(t);
        for p in &here {
            if claude(&p.argv).is_some() && let Some(token) = p.env.get(TOKEN).filter(|t| is_token(t)) {
                t.agents.insert(p.pid, (p.started, token.clone()));
            }
        }
        let Some(front) = system.process(front(pane.front, &here)) else { continue };
        t.front = match conversation(&front, home) {
            Some(command) => command.map(|c| ((front.pid, front.started), c)),
            // Its files can't be read just now: it still has what it had.
            None => t.front.take().filter(|((pid, _), _)| *pid == front.pid),
        }
        // Either way only for one listed on this terminal now (not in a tmux or ssh inside)
        // with a token, and that fits. What it was once only takes a command back.
        .filter(|((pid, started), c)| {
            let token = here.iter().find(|p| (p.pid, p.started) == (*pid, *started) && claude(&p.argv).is_some()).and_then(|p| p.env.get(TOKEN)).filter(|t| is_token(t));
            token.is_some_and(|t| frame(*pid, Some(c), t, now()).is_some())
        });
        tell(&pane.address, t, now, system);
    }
    for t in told.0.values_mut() { over(t) }
    told.0.retain(|_, t| !t.agents.is_empty());
}

pub struct Here;

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl System for Here {
    fn process(&self, pid: u32) -> Option<Process> {
        unix::process(pid)
    }
    fn gone(&self, pid: u32, started: SystemTime) -> bool {
        unix::stat(pid).map_or_else(|why| why == unix::Missing::Over, |s| s.started != started)
    }
    fn on(&self, device: (u32, u32)) -> Option<Vec<Process>> {
        unix::on(device)
    }
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        unix::write(pid, started, device, bytes)
    }
}

/// In WSL the terminals' processes are the guest's: their ids mean nothing here.
#[cfg(windows)]
impl System for Here {
    fn process(&self, pid: u32) -> Option<Process> {
        crate::wsl::active().is_none().then(|| windows::process(pid))?
    }
    fn gone(&self, pid: u32, started: SystemTime) -> bool {
        windows::gone(pid, started)
    }
    fn on(&self, device: (u32, u32)) -> Option<Vec<Process>> {
        windows::on(device)
    }
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        windows::write(pid, started, device, bytes)
    }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use super::Process;
    use std::collections::HashMap;
    use std::io::{Error, ErrorKind, Write};
    use std::os::fd::AsRawFd;
    use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
    use std::path::PathBuf;
    use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

    /// Why a process can't be looked up. One that ended but isn't collected yet is over.
    #[derive(PartialEq)]
    pub enum Missing {
        Over,
        /// Another person's (sudo), which macOS hides: no agent of ours.
        Hidden,
        Unknown,
    }

    pub struct Stat {
        parent: u32,
        device: (u32, u32),
        pub started: SystemTime,
        ours: bool,
    }

    fn pairs<'a>(strings: impl Iterator<Item = &'a [u8]>) -> HashMap<String, String> {
        strings.filter_map(|s| std::str::from_utf8(s).ok()?.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    fn missing(e: Error) -> Missing {
        match e.raw_os_error() {
            Some(libc::ESRCH | libc::ENOENT) => Missing::Over,
            Some(libc::EPERM | libc::EACCES) => Missing::Hidden,
            _ => Missing::Unknown,
        }
    }

    pub fn process(pid: u32) -> Option<Process> {
        let before = stat(pid).ok()?;
        let (argv, env) = match words(pid) {
            Some(words) => words,
            None if !before.ours => Default::default(),
            None => return None,
        };
        // The id can go to another process between the reads.
        let after = stat(pid).ok()?;
        (after.started == before.started).then_some(Process { pid, parent: after.parent, device: after.device, started: after.started, argv, env })
    }

    /// None if one that is still there can't be read.
    fn all(pids: impl Iterator<Item = u32>) -> Option<Vec<Process>> {
        pids.filter_map(|pid| match process(pid) {
            None if matches!(stat(pid), Err(Missing::Over | Missing::Hidden)) => None,
            process => Some(process),
        }).collect()
    }

    #[cfg(target_os = "linux")]
    fn words(pid: u32) -> Option<(Vec<String>, HashMap<String, String>)> {
        let command = std::fs::read(format!("/proc/{pid}/cmdline")).ok()?;
        let argv = command.strip_suffix(b"\0")?.split(|b| *b == 0).map(|a| String::from_utf8(a.into()).ok()).collect::<Option<_>>()?;
        Some((argv, pairs(std::fs::read(format!("/proc/{pid}/environ")).ok()?.split(|b| *b == 0))))
    }

    #[cfg(target_os = "macos")]
    fn words(pid: u32) -> Option<(Vec<String>, HashMap<String, String>)> {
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
    pub fn procargs(bytes: &[u8]) -> Option<(Vec<String>, HashMap<String, String>)> {
        let (argc, rest) = bytes.split_first_chunk::<4>()?;
        let argc = usize::try_from(i32::from_ne_bytes(*argc)).ok()?;
        let path = rest.iter().position(|b| *b == 0)?;
        let start = path + rest[path..].iter().position(|b| *b != 0)?;
        let mut strings = rest[start..].split(|b| *b == 0);
        let argv: Vec<String> = strings.by_ref().take(argc).map(|a| String::from_utf8(a.into()).ok()).collect::<Option<_>>()?;
        (argv.len() == argc).then(|| (argv, pairs(strings.take_while(|s| !s.is_empty()))))
    }

    #[cfg(target_os = "linux")]
    pub fn stat(pid: u32) -> Result<Stat, Missing> {
        static BOOT: std::sync::LazyLock<Option<u64>> = std::sync::LazyLock::new(|| {
            std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
        });
        let text = std::fs::read(format!("/proc/{pid}/stat")).map_err(missing)?;
        let ours = std::fs::metadata(format!("/proc/{pid}")).map_err(missing)?.uid() == unsafe { libc::geteuid() };
        let stat = String::from_utf8_lossy(&text);
        // The name, in parentheses, can hold anything. After it: state, parent, group,
        // session, tty, and fifteen fields on, the start in ticks since boot.
        let fields: Vec<&str> = stat[stat.rfind(')').ok_or(Missing::Unknown)? + 1..].split_ascii_whitespace().collect();
        if matches!(fields.first(), Some(&("Z" | "X"))) {
            return Err(Missing::Over);
        }
        let number = |i: usize| fields.get(i).and_then(|f| f.parse::<i64>().ok()).ok_or(Missing::Unknown);
        let tty = number(4)? as u32;
        let hertz = i64::from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).max(1);
        let started = UNIX_EPOCH + Duration::from_secs(BOOT.ok_or(Missing::Unknown)?) + Duration::from_millis((number(19)? * 1000 / hertz) as u64);
        Ok(Stat { parent: number(1)? as u32, device: ((tty >> 8) & 0xfff, (tty & 0xff) | ((tty >> 12) & 0xfff00)), started, ours })
    }

    #[cfg(target_os = "macos")]
    pub fn stat(pid: u32) -> Result<Stat, Missing> {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // The kernel writes a fixed-size record; reject failed or partial reads.
        if unsafe { libc::proc_pidinfo(i32::try_from(pid).map_err(|_| Missing::Over)?, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) } != size {
            return Err(missing(Error::last_os_error()));
        }
        let info = unsafe { info.assume_init() };
        let started = UNIX_EPOCH + Duration::from_secs(info.pbi_start_tvsec) + Duration::from_micros(info.pbi_start_tvusec);
        if info.pbi_status == libc::SZOMB {
            return Err(Missing::Over);
        }
        Ok(Stat { parent: info.pbi_ppid, device: split(info.e_tdev as i32), started, ours: info.pbi_uid == unsafe { libc::geteuid() } })
    }

    #[cfg(target_os = "macos")]
    fn split(device: i32) -> (u32, u32) {
        (((device >> 24) & 0xff) as u32, (device & 0xff_ffff) as u32)
    }

    #[cfg(target_os = "linux")]
    pub fn on(device: (u32, u32)) -> Option<Vec<Process>> {
        let mut pids = Vec::new();
        for entry in std::fs::read_dir("/proc").ok()? {
            let Some(pid) = entry.ok()?.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
            match stat(pid) {
                Ok(s) if s.device == device => pids.push(pid),
                Ok(_) | Err(Missing::Over | Missing::Hidden) => {}
                Err(Missing::Unknown) => return None,
            }
        }
        all(pids.into_iter())
    }

    #[cfg(target_os = "macos")]
    pub fn on((major, minor): (u32, u32)) -> Option<Vec<Process>> {
        const PROC_TTY_ONLY: u32 = 3;
        let mut pids = vec![0i32; 256];
        loop {
            let size = size_of_val(pids.as_slice());
            let read = usize::try_from(unsafe { libc::proc_listpids(PROC_TTY_ONLY, (major << 24) | minor, pids.as_mut_ptr().cast(), size as i32) }).ok().filter(|n| *n > 0)?;
            // A full list can be a cut one.
            if read < size {
                pids.truncate(read / size_of::<i32>());
                return all(pids.into_iter().filter_map(|pid| u32::try_from(pid).ok()).filter(|pid| *pid > 0));
            }
            pids.resize(pids.len() * 2, 0);
        }
    }

    fn device(meta: &std::fs::Metadata) -> Option<(u32, u32)> {
        #[cfg(target_os = "macos")]
        let own = split(meta.rdev() as i32);
        #[cfg(target_os = "linux")]
        let own = (libc::major(meta.rdev()), libc::minor(meta.rdev()));
        meta.file_type().is_char_device().then_some(own)
    }

    fn path(wanted: (u32, u32)) -> Option<PathBuf> {
        let (dir, prefix) = if cfg!(target_os = "macos") { ("/dev", "ttys") } else { ("/dev/pts", "") };
        std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(prefix))).map(|e| e.path())
            .find(|path| std::fs::metadata(path).is_ok_and(|m| device(&m) == Some(wanted)))
    }

    /// Starts only on a terminal with nothing waiting, so a report nearly always goes in
    /// whole. One cut short all the same is ended with CAN, however long that has to wait,
    /// so it can't swallow the agent's own output.
    pub fn write(pid: u32, started: SystemTime, wanted: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        let still = || stat(pid).is_ok_and(|s| s.device == wanted && s.started == started);
        // Asked first: opening another program's terminal can block while that one is closing.
        if !still() {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let path = path(wanted).ok_or(ErrorKind::NotFound)?;
        let mut file = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(path)?;
        let meta = file.metadata()?;
        // And after opening: while the process is on this device, no other terminal can get it.
        if !still() || device(&meta) != Some(wanted) || meta.uid() != unsafe { libc::geteuid() } {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut waiting: libc::c_int = 0;
        if unsafe { libc::ioctl(file.as_raw_fd(), libc::TIOCOUTQ as _, &mut waiting) } == 0 && waiting > 0 {
            return Err(ErrorKind::WouldBlock.into());
        }
        let (mut rest, end) = (bytes, Instant::now() + Duration::from_secs(1));
        while !rest.is_empty() {
            let error = match file.write(rest) {
                Ok(0) => Error::from(ErrorKind::WriteZero),
                Ok(n) => { rest = &rest[n..]; continue }
                Err(e) if e.kind() == ErrorKind::Interrupted => continue,
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => { std::thread::sleep(Duration::from_millis(10)); continue }
                Err(e) => e,
            };
            if rest.len() < bytes.len() {
                std::thread::spawn(move || {
                    // Waits for room, or for the terminal to close.
                    unsafe { libc::fcntl(file.as_raw_fd(), libc::F_SETFL, libc::O_WRONLY) };
                    let _ = file.write_all(b"\x18");
                });
            }
            return Err(error);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::{Cell, RefCell};
    use std::time::UNIX_EPOCH;

    const ID: &str = "98eb3f24-ff28-46d9-b8ef-923a94959ad1";
    const OTHER: &str = "0baf6529-a466-4813-ad07-5edfed0205d8";
    const TOKEN_VALUE: &str = "dummy-token-replace-me";
    const TTY: (u32, u32) = (16, 5);
    /// Folders the agent works in.
    const WORK: &str = if cfg!(windows) { r"C:\work" } else { "/work" };
    const MOVED: &str = if cfg!(windows) { r"C:\moved" } else { "/moved" };
    const NOW: u64 = 1_795_543_200;

    /// A computer with one terminal, and the core behind it as apollo-core 0.1.23 keeps its
    /// records. The shell is 10, the program in front mostly 20.
    #[derive(Default)]
    struct Fake {
        processes: BTreeMap<u32, Process>,
        /// Can't be looked up now, though it runs.
        hidden: Vec<u32>,
        /// The process list can't be read.
        blind: bool,
        full: bool,
        /// The agent's output garbles what is written: it goes out and never arrives.
        garbled: bool,
        clock: Cell<u64>,
        writes: Cell<usize>,
        /// By process: the order it came in, what to start, and the time it was sent.
        core: RefCell<HashMap<u32, (usize, Option<Command>, u64)>>,
    }

    impl System for Fake {
        fn process(&self, pid: u32) -> Option<Process> { self.processes.get(&pid).filter(|_| !self.hidden.contains(&pid)).cloned() }
        fn gone(&self, pid: u32, started: SystemTime) -> bool { self.processes.get(&pid).is_none_or(|p| p.started != started) }
        fn on(&self, device: (u32, u32)) -> Option<Vec<Process>> {
            if self.blind { return None; }
            self.processes.values().filter(|p| p.device == device).map(|p| self.process(p.pid)).collect()
        }
        fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
            assert_eq!((pid, device), (10, TTY));
            assert_eq!(self.processes[&pid].started, started);
            if self.full { return Err(std::io::ErrorKind::WouldBlock.into()); }
            self.writes.set(self.writes.get() + 1);
            if self.garbled { return Ok(()); }
            let text = String::from_utf8(bytes.into()).unwrap();
            for frame in text.split_inclusive("\x1b\\") {
                assert!(frame.len() <= LONGEST);
                let body = frame.strip_prefix("\x1b]7577;").unwrap().strip_suffix("\x1b\\").unwrap();
                let (body, mac) = body.rsplit_once(":mac=").unwrap();
                assert_eq!(mac, format!("{:x}", Sha256::digest(format!("{body}:{TOKEN_VALUE}"))));
                let field = |key: &str| body.split(':').find_map(|p| p.strip_prefix(key)).map(str::to_owned);
                let decode = |s: &str| String::from_utf8(base64::engine::general_purpose::STANDARD.decode(s).unwrap()).unwrap();
                let command = field("argv=").map(|argv| (argv.split(',').map(decode).collect(), decode(&field("cwd=").unwrap())));
                assert_eq!(command.is_none(), body.ends_with(":clear=1"));
                let time: u64 = field("time=").unwrap().parse().unwrap();
                assert!(self.clock.get().abs_diff(time) <= 60, "the core takes no older report");
                let mut core = self.core.borrow_mut();
                let order = core.len() + self.writes.get() * 100;
                core.insert(field("pid=").unwrap().parse().unwrap(), (order, command, time));
            }
            Ok(())
        }
    }

    fn process(pid: u32, parent: u32, argv: &[&str]) -> Process {
        Process { pid, parent, device: TTY, started: UNIX_EPOCH + Duration::from_secs(1000), argv: argv.iter().map(|a| a.to_string()).collect(), env: HashMap::from([(TOKEN.into(), TOKEN_VALUE.into())]) }
    }

    fn running(argv: &[&str]) -> Fake {
        Fake { clock: Cell::new(NOW), ..Fake::default() }.with(process(10, 1, &["-zsh"])).with(process(20, 10, argv))
    }

    impl Fake {
        fn with(mut self, process: Process) -> Self { self.processes.insert(process.pid, process); self }
        fn set(mut self, change: impl FnOnce(&mut Process)) -> Self { change(self.processes.get_mut(&20).unwrap()); self }
        fn pass(&self, home: &Path, on: bool, front: u32, told: &mut Told) {
            tend(&[Pane { address: "t1".into(), root: 10, front }], on, home, &|| self.clock.get(), self, told);
        }
        /// The core's choice if the terminal were lost now: of the processes that run and have
        /// a command, one that no other of them started, and of those the last reported.
        fn back(&self) -> Option<Command> {
            let core = self.core.borrow();
            let has = |pid: u32| self.processes.contains_key(&pid) && core.get(&pid).is_some_and(|(_, c, _)| c.is_some());
            let started = |mut pid: u32| { while let Some(p) = self.processes.get(&pid) { pid = p.parent; if has(pid) { return true; } } false };
            core.iter().filter(|(pid, _)| has(**pid) && !started(**pid)).max_by_key(|(_, (order, ..))| *order).and_then(|(_, (_, c, _))| c.clone())
        }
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

    #[test]
    fn the_frame_matches_the_protocols_published_vectors() {
        let lazygit = (vec!["lazygit".into()], "/home/user/src/project".into());
        for (command, expected) in [
            (Some(&lazygit), "argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1"),
            (None, "clear=1:mac=c30603369f98fef581a4098be889175b0c74f0641e49f8b25f4326cb38f97c93"),
        ] {
            assert_eq!(String::from_utf8(frame(74877, command, TOKEN_VALUE, NOW).unwrap()).unwrap(), format!("\x1b]7577;pid=74877:time={NOW}:{expected}\x1b\\"));
        }
    }

    #[test]
    fn claude_comes_back_with_its_options_and_without_its_first_message() {
        let home = two("claude");
        let system = running(&["claude", "--model", "opus", "--permission-mode", "plan", "--resume", OTHER, "--tools", "", "--add-dir", "/a", "/b", "--verbose", "delete everything"]);
        assert_eq!(system.once(&home), command(&["claude", "--model", "opus", "--permission-mode", "plan", "--tools", "", "--add-dir", "/a", "/b", "--verbose", "--resume", ID]));
    }

    #[test]
    fn a_change_is_told_and_an_unchanged_terminal_once_a_minute() {
        let (home, mut told) = (two("change"), Told::default());
        let dir = home.join(".claude");
        let mut system = running(&["claude"]);
        for (later, writes) in [(0, 1), (3, 1), (AGAIN - 1, 1), (AGAIN, 2), (AGAIN + 3, 2)] {
            system.clock.set(NOW + later);
            system.pass(&home, true, 20, &mut told);
            assert_eq!((system.writes.get(), system.back()), (writes, resume(ID)), "after {later} s");
        }
        for (message, expected) in [(false, command(&["claude"])), (true, resume(OTHER))] {
            write_session(&dir, 20, OTHER, message);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), expected, "a new conversation is empty until its first message");
        }
        std::fs::write(dir.join("sessions/20.json"), json!({"pid": 20, "sessionId": OTHER, "cwd": MOVED}).to_string()).unwrap();
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back().unwrap().1, MOVED);
        system = system.set(|p| p.started += Duration::from_secs(5));
        let writes = system.writes.get();
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.writes.get(), writes + 1, "another process with the same id");
    }

    #[test]
    fn an_empty_conversation_starts_again_as_it_was_started() {
        let home = home("empty");
        write_session(&home.join(".claude"), 20, ID, false);
        assert_eq!(running(&["claude", "--model", "opus", "hello"]).once(&home), command(&["claude", "--model", "opus"]));
    }

    #[test]
    fn a_program_that_reports_for_itself_is_left_alone_and_keeps_its_place() {
        let home = two("itself");
        for argv in [&["copilot", "--yolo"][..], &["node", "/opt/homebrew/bin/copilot"], &["node", "/lib/@github/copilot/npm-loader.js"], &["pi"]] {
            let (system, mut told) = (running(&["claude"]).with(process(30, 10, argv)), Told::default());
            let alone = running(argv);
            alone.pass(&home, true, 20, &mut Told::default());
            assert_eq!(alone.writes.get(), 0, "{argv:?} alone");
            // A Claude put aside for it: it must not come back over it.
            system.pass(&home, true, 20, &mut told);
            system.core.borrow_mut().insert(30, (1000, command(&["its own"]), NOW));
            system.pass(&home, true, 30, &mut told);
            assert_eq!((system.back(), system.core.borrow()[&20].1.is_none()), (command(&["its own"]), true), "{argv:?}");
        }
    }

    #[test]
    fn files_an_earlier_process_left_are_not_this_ones() {
        let home = home("stale");
        write_session(&home.join(".claude"), 20, ID, true);
        assert_eq!(running(&["claude"]).set(|p| p.started = SystemTime::now() + Duration::from_secs(60)).once(&home), None);
        let path = home.join(".claude/sessions/20.json");
        std::fs::File::options().write(true).open(&path).unwrap().set_modified(UNIX_EPOCH + Duration::from_secs(1000)).unwrap();
        let at = |started| { let mut p = process(1, 0, &[]); p.started = UNIX_EPOCH + started; written(&path, &p).unwrap().is_some() };
        assert!(at(Duration::from_secs(1000)));
        assert_eq!(at(Duration::from_millis(1000_500)), cfg!(target_os = "linux"), "only Linux rounds start times");
        assert!(!at(Duration::from_secs(1002)));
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
        let at = |dir: &str| running(&["claude"]).set(|p| { p.env.insert("CLAUDE_CONFIG_DIR".into(), dir.into()); }).once(&home);
        let variable = format!("CLAUDE_CONFIG_DIR={}", dir.display());
        let expected = command(&["env", &variable, "claude", "--resume", ID]);
        assert_eq!(at(dir.to_str().unwrap()), expected.filter(|_| !cfg!(windows)), "Windows has no `env`");
        assert_eq!(at("alternate"), None, "a relative one depends on where it was set");
    }

    #[test]
    fn what_cannot_come_back_as_it_was_does_not_come_back() {
        let home = two("strict");
        let long = "x".repeat(6000);
        let many: Vec<String> = (0..70).map(|n| format!("/{n}")).collect();
        let many: Vec<&str> = ["claude", "--add-dir"].into_iter().chain(many.iter().map(|s| s.as_str())).collect();
        for argv in [&["claude", "--new-option"][..], &["claude", "--new-option=x"], &["claude", "--print"], &["claude", "--model"], &["claude", "--append-system-prompt", "two\nlines"], &["claude", "--append-system-prompt", &long], &many] {
            assert_eq!(running(argv).once(&home), None, "{:?}", &argv[..2]);
        }
        let mut told = Told::default();
        let mut system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), resume(ID));
        system = system.set(|p| p.argv.push("--new-option".into()));
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), None, "and what the core had is taken back");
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
    fn an_agent_without_a_token_or_a_real_session_does_not_come_back() {
        let home = two("silent");
        for (what, change) in [("no token", (|p| p.env.clear()) as fn(&mut Process)), ("a bad token", |p| { p.env.insert(TOKEN.into(), "short".into()); }), ("another terminal", |p| p.device = (16, 9))] {
            let system = running(&["claude"]).set(change);
            assert_eq!((system.once(&home), system.writes.get()), (None, 0), "{what}");
        }
        for session in [json!({"pid": 20, "kind": "print", "sessionId": ID, "cwd": WORK}), json!({"pid": 20, "sessionId": "../../x", "cwd": WORK}), json!({"pid": 7, "sessionId": ID, "cwd": WORK}), json!({"pid": 20, "sessionId": ID, "cwd": "work"})] {
            std::fs::write(home.join(".claude/sessions/20.json"), session.to_string()).unwrap();
            assert_eq!(running(&["claude"]).once(&home), None, "{session}");
        }
    }

    #[test]
    fn only_the_apps_own_local_terminals_with_an_agent_in_front_count() {
        let record = |argv: &[&str]| json!({"address": "t1", "state": "live", "keep": true, "pid": 10, "labels": {"apollo.space": "s"}, "foreground": {"pid": 20, "argv": argv}});
        assert_eq!(pane(&record(&["claude"])), Some(Pane { address: "t1".into(), root: 10, front: 20 }));
        for argv in [&["vim", "claude"][..], &["bash", "claude"], &["node", "server.js", "claude"], &["node", "/bin/copilot-relay"], &["zsh"]] {
            assert_eq!(pane(&record(argv)), None, "{argv:?}");
        }
        assert!(pane(&record(&["node", "/lib/node_modules/@anthropic-ai/claude-code/cli.js"])).is_some());
        for argv in [&[r"C:\Users\me\.local\bin\Claude.EXE"][..], &["node.exe", r"C:\npm\node_modules\@anthropic-ai\claude-code\cli.js"], &[r"C:\core\apollo-core.exe", "__resume", "x.json"], &[r"C:\WINDOWS\system32\cmd.exe", "/c", "claude.cmd"]] {
            assert_eq!(pane(&record(argv)).is_some(), cfg!(windows), "{argv:?}");
        }
        for (path, value) in [("/address", json!("vps/t1")), ("/state", json!("finished")), ("/keep", json!(false)), ("/labels", json!({})), ("/foreground", Value::Null)] {
            let mut other = record(&["claude"]);
            *other.pointer_mut(path).unwrap() = value;
            assert_eq!(pane(&other), None, "{path}");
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
            assert_eq!(system.writes.get(), 4, "one write a change");
        }
    }

    #[test]
    fn one_that_cannot_come_back_leaves_no_other_to_come_instead() {
        let home = two("instead");
        let changes: [(&str, fn(&mut Process)); 5] = [
            ("an unknown option", |p| p.argv.push("--new-option".into())),
            ("a relative folder", |p| { p.env.insert("CLAUDE_CONFIG_DIR".into(), "relative".into()); }),
            ("no session", |p| p.started = SystemTime::now() + Duration::from_secs(60)),
            ("no token", |p| p.env.clear()),
            ("another terminal", |p| p.device = (16, 9)),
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
        // 20 started 30, so the core puts 20 first while it knows of it.
        let faults: [(&str, fn(&mut Fake)); 5] = [
            ("a full terminal", |f| f.full = true),
            ("the old one can't be looked up", |f| f.hidden = vec![20]),
            ("the new one can't be", |f| f.hidden = vec![30]),
            ("the shell can't be", |f| f.hidden = vec![10]),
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
                system = Fake { hidden: vec![], blind: false, full: false, ..system };
                system.pass(&home, true, 30, &mut told);
                assert_eq!(system.back(), resume(OTHER), "{what}, reopened: {reopened}");
            }
        }
    }

    #[test]
    fn what_the_core_missed_or_heard_elsewhere_is_put_right_within_a_minute() {
        let home = two("minute");
        let mut system = running(&["claude"]).with(process(30, 20, &["claude"]));
        let (mut one, mut two) = (Told::default(), Told::default());
        system.pass(&home, true, 20, &mut one);
        // Garbled: a report, then what takes one back.
        system.garbled = true;
        system.pass(&home, true, 30, &mut one);
        system.garbled = false;
        system.pass(&home, true, 30, &mut one);
        assert_eq!(system.back(), resume(ID));
        system.clock.set(NOW + AGAIN);
        system.pass(&home, true, 30, &mut one);
        assert_eq!(system.back(), resume(OTHER));
        system.processes.get_mut(&30).unwrap().argv.push("--new-option".into());
        system.garbled = true;
        system.pass(&home, true, 30, &mut one);
        system.garbled = false;
        system.clock.set(NOW + 2 * AGAIN);
        system.pass(&home, true, 30, &mut one);
        assert_eq!(system.back(), None);
        system.processes.get_mut(&30).unwrap().argv.pop();
        // A second window, with settings of its own, that saw 30 and closed.
        system.pass(&home, true, 20, &mut one);
        system.pass(&home, true, 30, &mut two);
        assert_eq!(system.back(), resume(OTHER));
        system.clock.set(NOW + 3 * AGAIN);
        system.pass(&home, true, 20, &mut one);
        assert_eq!(system.back(), resume(ID));
    }

    #[test]
    fn a_session_that_cannot_be_read_for_a_moment_keeps_its_command() {
        let home = two("moment");
        let (system, mut told) = (running(&["claude"]), Told::default());
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), resume(ID));
        let (dir, away) = (home.join(".claude"), home.join("away"));
        std::fs::rename(&dir, &away).unwrap();
        for later in [1, 2 * AGAIN] {
            system.clock.set(NOW + later);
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
    fn a_later_process_with_the_same_id_has_nothing_of_the_earlier_one() {
        let (home, mut told) = (two("reused"), Told::default());
        let mut system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), resume(ID));
        // Its own session file isn't there yet, only the earlier one's.
        system = system.set(|p| p.started = SystemTime::now() + Duration::from_secs(60));
        system.core.borrow_mut().clear();
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), None);
    }

    #[test]
    fn an_agent_must_still_be_one_to_get_a_new_command() {
        for (what, change) in [("no token", (|p| p.env.clear()) as fn(&mut Process)), ("another terminal", |p| p.device = (16, 9))] {
            let (home, mut told) = (two("still"), Told::default());
            let mut system = running(&["claude"]);
            system.pass(&home, true, 20, &mut told);
            system = system.set(change);
            write_session(&home.join(".claude"), 20, OTHER, true);
            system.pass(&home, true, 20, &mut told);
            assert_eq!(system.back(), None, "{what}");
        }
        // One that became an agent after the terminal was listed waits for the next pass.
        let home = two("became");
        let system = running(&["claude"]);
        struct Late<'a>(&'a Fake);
        impl System for Late<'_> {
            fn process(&self, pid: u32) -> Option<Process> { self.0.process(pid) }
            fn gone(&self, pid: u32, started: SystemTime) -> bool { self.0.gone(pid, started) }
            fn on(&self, device: (u32, u32)) -> Option<Vec<Process>> {
                let mut all = self.0.on(device)?;
                all.iter_mut().for_each(|p| p.argv = vec!["sh".into()]);
                Some(all)
            }
            fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> { self.0.write(pid, started, device, bytes) }
        }
        tend(&[Pane { address: "t1".into(), root: 10, front: 20 }], true, &home, &|| NOW, &Late(&system), &mut Told::default());
        assert_eq!((system.back(), system.writes.get()), (None, 0));
        // Nor to keep the one it had, while its session can't be read.
        for (what, change) in [("no token", (|p| p.env.clear()) as fn(&mut Process)), ("another terminal", |p| p.device = (16, 9))] {
            let (home, mut told) = (two("kept"), Told::default());
            let mut system = running(&["claude"]);
            system.pass(&home, true, 20, &mut told);
            system = system.set(change);
            std::fs::remove_file(home.join(".claude/sessions/20.json")).unwrap();
            for later in [1, AGAIN, 2 * AGAIN] {
                system.clock.set(NOW + later);
                system.pass(&home, true, 20, &mut told);
                assert_eq!(system.back(), None, "{what}, {later} s later");
            }
        }
    }

    #[test]
    fn turned_off_none_comes_back() {
        let home = two("off");
        let mut system = running(&["claude"]).with(process(30, 10, &["claude"]));
        let mut told = Told::default();
        system.pass(&home, false, 20, &mut told);
        assert_eq!(system.writes.get(), 0, "a window started turned off says nothing");
        for front in [20, 30] { system.pass(&home, true, front, &mut told); }
        std::fs::remove_file(home.join(".claude/sessions/30.json")).unwrap();
        system.full = true;
        system.pass(&home, false, 30, &mut told);
        assert_eq!(system.back(), resume(OTHER));
        system.full = false;
        system.garbled = true;
        system.pass(&home, false, 30, &mut told);
        system.garbled = false;
        system.clock.set(NOW + AGAIN);
        system.pass(&home, false, 30, &mut told);
        assert_eq!(system.back(), None, "also without its session, and after what was lost");
        system.pass(&home, true, 20, &mut told);
        assert_eq!(system.back(), resume(ID), "and on again");
    }

    #[test]
    fn a_terminal_is_forgotten_with_its_last_agent() {
        let (home, mut told) = (two("forgotten"), Told::default());
        let mut system = running(&["claude"]);
        system.pass(&home, true, 20, &mut told);
        tend(&[], true, &home, &|| NOW, &system, &mut told);
        assert_eq!(told.0.len(), 1, "an agent put aside can still be taken back");
        system.processes.remove(&20);
        tend(&[], true, &home, &|| NOW, &system, &mut told);
        assert!(told.0.is_empty());
    }

    #[test]
    fn a_slow_pass_still_sends_the_time_it_is() {
        let home = two("clock");
        let system = running(&["claude"]).with(process(30, 10, &["claude"]));
        let slow = || { system.clock.set(system.clock.get() + 45); system.clock.get() };
        tend(&[Pane { address: "t1".into(), root: 10, front: 20 }, Pane { address: "t2".into(), root: 10, front: 30 }], true, &home, &slow, &system, &mut Told::default());
        assert_eq!(system.writes.get(), 2, "the core took both: it checks");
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

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_system_reads_processes_and_writes_only_to_their_terminal() {
        use std::os::fd::FromRawFd;
        use std::os::unix::process::CommandExt;
        let own = std::process::id();
        let me = Here.process(own).unwrap();
        assert_eq!((me.parent, me.env.get("PATH").cloned()), (std::os::unix::process::parent_id(), std::env::var("PATH").ok()));
        assert_eq!(me.argv, std::env::args().collect::<Vec<_>>());
        let age = SystemTime::now().duration_since(me.started).unwrap_or_default();
        assert!(age < Duration::from_secs(3600), "{age:?}");
        assert!(!Here.gone(1, me.started) || Here.process(1).is_some(), "another person's isn't over");
        assert!(Here.process(i32::MAX as u32).is_none() && Here.gone(i32::MAX as u32, me.started));
        assert!(!Here.gone(own, me.started) && Here.gone(own, me.started + Duration::from_secs(9)));

        let (mut main, mut side) = (0, 0);
        assert_eq!(unsafe { libc::openpty(&mut main, &mut side, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) }, 0);
        let mut main = unsafe { std::fs::File::from_raw_fd(main) };
        let mut sleep = std::process::Command::new("sh");
        sleep.args(["-c", "sleep 30; :", "", "x"]);
        unsafe { sleep.pre_exec(move || if libc::setsid() < 0 || libc::ioctl(side, libc::TIOCSCTTY as _, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
        let mut child = sleep.spawn().unwrap();
        let pid = child.id();
        // macOS cuts a terminal off once its first process ends: write while it runs.
        let tried = (|| {
            let on = Here.process(pid)?;
            let wrote = Here.write(pid, on.started, on.device, b"\x1b]7577;x\x1b\\");
            let mut got = [0; 10];
            main.read_exact(&mut got).ok()?;
            let wrong = [Here.write(pid, on.started + Duration::from_secs(9), on.device, b"x"), Here.write(pid, on.started, (on.device.0, on.device.1 + 1), b"x"), Here.write(own, me.started, on.device, b"x")];
            // Not known while one of them is just starting, like the shell's sleep here: the app asks again later.
            let there = (0..200).find_map(|_| Here.on(on.device).or_else(|| { std::thread::sleep(Duration::from_millis(25)); None }))?;
            let listed = there.iter().any(|p| p.pid == pid && p.argv == on.argv && p.parent == own);
            // Far more than a terminal holds, with nobody reading: it is cut, then ended.
            let cut = Here.write(pid, on.started, on.device, &[b'y'; 1 << 20]).is_err();
            let mut last = [0; 4096];
            let ended = std::iter::from_fn(|| main.read(&mut last).ok().filter(|n| *n > 0).map(|n| last[n - 1])).any(|b| b == 0x18);
            Some((listed, on.started, on.argv, wrote.is_ok(), got, wrong.iter().all(|w| w.is_err()), cut && ended))
        })();
        child.kill().unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let uncollected = tried.as_ref().is_some_and(|t| Here.gone(pid, t.1));
        child.wait().unwrap();
        unsafe { libc::close(side) };
        let argv = ["sh", "-c", "sleep 30; :", "", "x"].map(String::from).to_vec();
        assert_eq!(tried.map(|(listed, _, argv, wrote, got, wrong, cut)| (listed, argv, wrote, got, wrong, cut)), Some((true, argv, true, *b"\x1b]7577;x\x1b\\", true, true)));
        assert!(uncollected, "one that ended is over, collected or not");
    }

    #[cfg(windows)]
    #[test]
    fn the_system_reads_processes_and_writes_only_to_their_console() {
        use std::os::windows::process::CommandExt;
        const CREATE_NEW_CONSOLE: u32 = 0x10;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let own = std::process::id();
        let me = Here.process(own).unwrap();
        assert_eq!((me.argv, me.env.get("PATH").cloned()), (std::env::args().collect::<Vec<_>>(), std::env::var("PATH").ok()));
        assert!(!Here.gone(own, me.started) && Here.gone(own, me.started + Duration::from_secs(9)));
        assert!(Here.process(u32::MAX - 3).is_none() && Here.gone(u32::MAX - 3, me.started));

        // Turns on what reports need, as Claude does, and says when. Its `#` hides the words after.
        let ready = crate::test_tmp().join(format!("apollo-console-{own}"));
        std::fs::create_dir_all(crate::test_tmp()).unwrap();
        let script = r#"$k = Add-Type -PassThru -Name K -MemberDefinition '[DllImport("kernel32.dll", CharSet = CharSet.Unicode)] public static extern IntPtr CreateFileW(string n, uint a, uint s, IntPtr p, uint d, uint f, IntPtr t); [DllImport("kernel32.dll")] public static extern bool SetConsoleMode(IntPtr h, uint m);'; if ($k::SetConsoleMode($k::CreateFileW('CONOUT$', 3221225472, 3, 0, 3, 0, 0), 7)) { [IO.File]::WriteAllText($env:READY, "x") }; Start-Sleep 60 #"#;
        for (flags, vt) in [(CREATE_NO_WINDOW, true), (CREATE_NEW_CONSOLE, true), (CREATE_NO_WINDOW, false)] {
            let _ = std::fs::remove_file(&ready);
            let script = if vt { script.to_owned() } else { script.replace(", 7)", ", 3)") };
            let argv = ["powershell.exe", "-NoProfile", "-Command", &script, "", "a \"b\" c"];
            let mut child = std::process::Command::new(argv[0]).args(&argv[1..]).env("READY", &ready).env("OSC7577_token", TOKEN_VALUE).creation_flags(flags).spawn().unwrap();
            let end = std::time::Instant::now() + Duration::from_secs(60);
            while !ready.exists() && std::time::Instant::now() < end { std::thread::sleep(Duration::from_millis(100)); }
            let pid = child.id();
            let tried = (|| {
                let on = Here.process(pid)?;
                let listed = Here.on(on.device)?.iter().any(|p| p.pid == pid && p.argv == on.argv);
                let wrong = [Here.write(pid, on.started + Duration::from_secs(9), on.device, b"x"), Here.write(pid, on.started, (on.device.0 + 4, 0), b"x")];
                Some((on.argv, on.parent, on.env.get(TOKEN).cloned(), listed, wrong.iter().all(|w| w.is_err()), Here.write(pid, on.started, on.device, b"\x1b]7577;x\x1b\\").map_err(|e| e.kind()), on.started))
            })();
            child.kill().unwrap();
            child.wait().unwrap();
            let _ = std::fs::remove_file(&ready);
            let (argv_read, parent, token, listed, wrong, wrote, started) = tried.unwrap();
            assert_eq!((argv_read, parent, token.as_deref(), listed, wrong), (argv.map(String::from).to_vec(), own, Some(TOKEN_VALUE), true, true));
            assert_eq!(wrote, if vt { Ok(()) } else { Err(std::io::ErrorKind::WouldBlock) }, "never shown as text");
            assert!(Here.gone(pid, started));
        }
    }

    /// The whole way round: Claude Code, installed here or stood in for (scripts/test-resume),
    /// with `RESUME_LIVE` the line that starts it, on a core of its own (`APC_SESSION=test-x`)
    /// with apollo-core 0.1.23 or later as `apc` on PATH.
    #[test]
    #[ignore = "starts an agent on an isolated APC_SESSION=test-* core and crashes it"]
    fn claude_returns_to_its_conversation_after_a_crash() {
        assert!(std::env::var("APC_SESSION").unwrap().starts_with("test-"));
        let apc = |args: &[&str]| {
            let out = std::process::Command::new("apc").args(args).arg("--json").stdin(std::process::Stdio::null()).output().unwrap();
            serde_json::from_slice::<Value>(&out.stdout).unwrap_or_else(|e| panic!("apc {args:?}: {e}: {}", String::from_utf8_lossy(&out.stderr)))
        };
        // The machine's own shell, as in a new tab.
        let run = apc(&["run", "--bg", "--keep", "--no-parent", "--label", "apollo.space=s", "--cwd", env!("CARGO_MANIFEST_DIR")]);
        let t = run["address"].as_str().unwrap();
        std::thread::sleep(Duration::from_secs(3));
        apc(&["send", t, &std::env::var("RESUME_LIVE").unwrap()]);
        let until = |what: &str, ready: &mut dyn FnMut(Value) -> bool| {
            let end = std::time::Instant::now() + Duration::from_secs(60);
            while !ready(apc(&["get", t])) {
                assert!(std::time::Instant::now() < end, "never: {what}\n{}\n{}", apc(&["get", t]), apc(&["read", t]));
                std::thread::sleep(Duration::from_millis(300));
            }
        };
        let home = crate::mods::home();
        let mut before: Option<((u32, SystemTime), Command)> = None;
        // Twice: what is brought back must be able to come back too.
        for round in ["reported", "back in the same conversation", "back again"] {
            let mut told = Told::default();
            until(round, &mut |record| {
                let Some(pane) = pane(&record) else { return false };
                tend(&[pane], true, &home, &|| crate::model::now_ms() / 1000, &Here, &mut told);
                let Some(t) = told.0.values().next().filter(|t| t.said.is_some()) else { return false };
                let Some((who, (argv, _))) = &t.front else { return false };
                let same = before.as_ref().is_none_or(|(last, command)| who != last && command.0 == *argv);
                same && argv.iter().any(|a| a == "--resume")
            });
            before = told.0.into_values().next().unwrap().front;
            eprintln!("RESULT {round}: {:?}", before.as_ref().unwrap().1.0);
            // The core gives up on one lost within ten seconds of coming back.
            std::thread::sleep(Duration::from_secs(12));
            for holder in apc(&["server", "status"])["holders"].as_array().unwrap() {
                let pid = holder["pid"].to_string();
                let (kill, args) = if cfg!(windows) { ("taskkill", ["/F", "/PID", &pid]) } else { ("kill", ["-s", "KILL", &pid]) };
                assert!(std::process::Command::new(kill).args(args).status().unwrap().success());
            }
        }
        apc(&["kill", t]);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn process_arguments_keep_empty_ones_and_are_not_its_environment() {
        let mut bytes = 4i32.to_ne_bytes().to_vec();
        bytes.extend(b"/bin/claude\0\0\0\0claude\0--tools\0\0OSC7577_TOKEN=argument\0OSC7577_TOKEN=real\0HOME=/h\0\0junk=1\0");
        let (argv, env) = unix::procargs(&bytes).unwrap();
        assert_eq!(argv, ["claude", "--tools", "", "OSC7577_TOKEN=argument"]);
        assert_eq!((env[TOKEN].as_str(), env["HOME"].as_str(), env.len()), ("real", "/h", 2));
        assert!(unix::procargs(&bytes[..3]).is_none());
    }
}
