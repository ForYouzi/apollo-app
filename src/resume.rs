//! Claude Code and Copilot back in their own conversations after a restart (#38).
//!
//! herdr-core (0.1.23 and later) starts a lost kept terminal's program again from the
//! command that program reported with OSC 7577. Neither agent reports one yet, so the app
//! does it for them, as the protocol allows a helper to: it finds the conversation from
//! the agent's own files, by process id, and writes the report to the pane's terminal.
//! The core checks the token and that the process belongs to that terminal, and forgets
//! the command once the agent exits on its own. The app never types, kills or starts
//! anything here. An older core gives no token, and then nothing is written.
//!
//! An agent comes back exactly as it was started or not at all: with an option this file
//! doesn't know, or one a report can't carry, the pane gets a shell, as without this.
//!
//! macOS and Linux, terminals on this computer only.

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use std::io::{BufRead, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const TOKEN: &str = "OSC7577_TOKEN";
/// What the core reads at most, prefix and terminator included.
const LONGEST: usize = 8192;
const MOST_ARGS: usize = 64;
/// A report, or its withdrawal, is sent again after this long: the agent's own output can
/// garble one.
const AGAIN: u64 = 600;

#[derive(Debug, Clone, Copy, PartialEq)]
enum Agent {
    Claude,
    Copilot,
}

/// A terminal of the app's with an agent in front.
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
    parent: u32,
    /// The terminal device it is attached to.
    device: (u32, u32),
    started: SystemTime,
    argv: Vec<String>,
    env: HashMap<String, String>,
}

/// What the app asks the system for. None: it can't tell.
pub trait System {
    fn process(&self, pid: u32) -> Option<Process>;
    fn cwd(&self, pid: u32) -> Option<String>;
    /// The processes on a terminal device.
    fn on(&self, device: (u32, u32)) -> Vec<u32>;
    /// Writes to the terminal `pid` is on, if it is still the process that started then.
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()>;
}

/// What the core was told to start again for a process. `command` None: nothing any more.
struct Report {
    address: String,
    started: SystemTime,
    device: (u32, u32),
    token: String,
    command: Option<(Vec<String>, String)>,
    at: u64,
}

/// What this window knows the core was told, by process. Of a terminal's agents only the one
/// in front may have a command: the core would choose among several by its own rules (one
/// that started another goes first).
#[derive(Default)]
pub struct Told {
    reports: HashMap<u32, Report>,
    /// Terminals whose other agents were looked for: an earlier window can have told of them.
    seen: HashSet<String>,
}

/// The listed terminal, if it is one the app may report for.
pub fn pane(record: &Value) -> Option<Pane> {
    let address = record["address"].as_str().filter(|a| !a.contains('/'))?;
    let ours = record.pointer("/labels/herdr.space").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if !ours || record["state"] != "live" || record["keep"] != true {
        return None;
    }
    // Only which program it is: the core's Linux list leaves empty arguments out.
    let argv: Vec<String> = record.pointer("/foreground/argv")?.as_array()?.iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<_>>()?;
    program(&argv)?;
    let number = |v: Option<&Value>| v.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    Some(Pane { address: address.to_owned(), root: number(record.get("pid"))?, front: number(record.pointer("/foreground/pid"))? })
}

/// Which agent `argv` is, and where its program stands: npm installs run as `node <script>`.
fn program(argv: &[String]) -> Option<(Agent, usize)> {
    let base = |a: &str| a.rsplit('/').next().unwrap_or(a).to_owned();
    let named = |a: &str| match base(a).as_str() {
        "claude" => Some(Agent::Claude),
        "copilot" => Some(Agent::Copilot),
        "cli.js" if a.contains("/@anthropic-ai/claude-code/") => Some(Agent::Claude),
        "index.js" | "npm-loader.js" if a.contains("/@github/copilot/") => Some(Agent::Copilot),
        _ => None,
    };
    let first = argv.first()?;
    if matches!(base(first).as_str(), "node" | "bun") {
        let at = argv.iter().skip(1).position(|a| !a.starts_with('-'))? + 1;
        return named(&argv[at]).map(|agent| (agent, at));
    }
    named(first).map(|agent| (agent, 0))
}

/// The options an agent can come back with, by how they take values, and those that only
/// picked a conversation or started it (`gone`), which must not be used twice.
struct Options {
    alone: &'static [&'static str],
    one: &'static [&'static str],
    /// One value, then any that don't look like options.
    many: &'static [&'static str],
    maybe: &'static [&'static str],
    maybe_many: &'static [&'static str],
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
    maybe_many: &[],
    gone_alone: &["--continue", "-c", "--fork-session"],
    // The conversation keeps the name it has now.
    gone_one: &["--name", "-n", "--session-id"],
    gone_maybe: &["--resume", "-r", "--from-pr", "--worktree", "-w"],
};

const COPILOT: Options = Options {
    alone: &[
        "--allow-all", "--allow-all-mcp-server-instructions", "--allow-all-paths", "--allow-all-tools", "--allow-all-urls",
        "--assisted-approval", "--autopilot", "--banner", "--disable-builtin-mcps", "--disable-client-telemetry", "--disallow-temp-dir",
        "--enable-all-github-mcp-tools", "--enable-memory", "--experimental", "--no-ask-user", "--no-auto-update", "--no-bash-env",
        "--no-color", "--no-custom-instructions", "--no-eager-powershell-resolution", "--no-experimental", "--no-mouse", "--plan",
        "--sandbox", "--screen-reader", "--trust-folder", "--yolo",
    ],
    one: &[
        "--add-dir", "--add-github-mcp-tool", "--add-github-mcp-toolset", "--additional-mcp-config", "--agent", "--auto-tier", "--context",
        "--disable-mcp-server", "--dynamic-retrieval", "--effort", "--enable-mcp-server", "--log-dir", "--log-level", "--max-ai-credits",
        "--max-autopilot-continues", "--mcp-github-auth", "--mode", "--model", "--plugin-dir", "--reasoning-effort", "--service-tier",
        "--service-tier-fallback", "--service-tier-timeout", "--stream",
    ],
    many: &[],
    maybe: &["--mouse", "--bash-env"],
    maybe_many: &["--allow-tool", "--allow-url", "--available-tools", "--deny-tool", "--deny-url", "--excluded-tools", "--secret-env-vars"],
    gone_alone: &["--continue"],
    gone_one: &["--interactive", "-i", "--name", "-n", "--session-id"],
    gone_maybe: &["--resume", "-r"],
};

/// The options to start the agent with again, without a first message. None: one isn't
/// known here, so what it allows or takes away can't be promised.
fn kept(agent: Agent, args: &[String]) -> Option<Vec<String>> {
    let o = match agent {
        Agent::Claude => &CLAUDE,
        Agent::Copilot => &COPILOT,
    };
    let (mut out, mut args) = (Vec::new(), args.iter().peekable());
    while let Some(arg) = args.next() {
        if arg == "--" {
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            continue;
        }
        if let Some((name, _)) = arg.split_once('=') {
            if [o.one, o.many, o.maybe, o.maybe_many].iter().any(|l| l.contains(&name)) {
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
        if has(o.many) || has(o.maybe_many) {
            while let Some(value) = args.next_if(|a| !a.starts_with('-')) {
                taken.push(value.clone());
            }
        }
        if [o.alone, o.one, o.many, o.maybe, o.maybe_many].iter().any(|l| has(l)) {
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

/// When a file was written, if the running process wrote it: one an earlier process with
/// its id left behind is older than it.
fn written(path: &Path, process: &Process) -> Option<SystemTime> {
    let meta = std::fs::metadata(path).ok().filter(|m| m.is_file())?;
    meta.modified().ok().filter(|at| *at + SLACK >= process.started)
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
        Err(e) => return matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory).then_some(false),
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
    /// The process that holds it: the one in front, or the program an npm wrapper started.
    pid: u32,
    process: Process,
    /// None: its files name two, and nothing tells which is shown.
    id: Option<String>,
    cwd: Option<String>,
    /// It has a message. One without can't be resumed: the agent just starts again.
    started: bool,
}

/// The agent's own folder, and the variable that moved it, which must come back too.
fn folder(process: &Process, name: &str, usual: &str, home: &Path) -> Option<(PathBuf, Option<String>)> {
    match process.env.get(name).filter(|d| !d.is_empty()) {
        None => Some((home.join(usual), None)),
        Some(dir) if Path::new(dir).is_absolute() => Some((dir.into(), Some(format!("{name}={dir}")))),
        Some(_) => None,
    }
}

fn claude_session(dir: &Path, pid: u32, process: Process) -> Option<Session> {
    let path = dir.join("sessions").join(format!("{pid}.json"));
    let file: Value = serde_json::from_reader(open(&path).ok()?.take(1 << 20)).ok()?;
    if written(&path, &process).is_none() || file["pid"].as_u64() != Some(pid.into()) || file["kind"].as_str().is_some_and(|k| k != "interactive") || file["spare"] == true {
        return None;
    }
    let id = file["sessionId"].as_str().filter(|id| is_id(id))?.to_owned();
    let mut started = false;
    for project in std::fs::read_dir(dir.join("projects")).ok()? {
        // One that can't be read isn't an empty conversation: say nothing rather than start anew.
        started |= has_message(&project.ok()?.path().join(format!("{id}.jsonl")), "user")?;
    }
    Some(Session { pid, process, id: Some(id), cwd: file["cwd"].as_str().map(str::to_owned), started })
}

fn copilot_session(holders: Vec<(u32, Process)>, home: &Path) -> Option<(Session, Option<String>)> {
    let mut locks = Vec::new();
    for (pid, process) in holders {
        let (dir, moved) = folder(&process, "COPILOT_HOME", ".copilot", home)?;
        for session in std::fs::read_dir(dir.join("session-state")).into_iter().flatten().flatten() {
            let path = session.path();
            if let Some(at) = written(&path.join(format!("inuse.{pid}.lock")), &process) {
                locks.push((at, path, pid, process.clone(), moved.clone()));
            }
        }
    }
    // Switching conversations can leave the old lock: the newest is the one shown.
    locks.sort_by_key(|(at, ..)| *at);
    let (at, path, pid, process, moved) = locks.pop()?;
    if locks.last().is_some_and(|(other, ..)| *other == at) {
        return Some((Session { pid, process, id: None, cwd: None, started: false }, moved));
    }
    let id = path.file_name()?.to_str().filter(|id| is_id(id))?.to_owned();
    let started = has_message(&path.join("events.jsonl"), "user.message")?;
    Some((Session { pid, process, id: Some(id), cwd: None, started }, moved))
}

/// The conversation in front, and how to start it again (None: it can't come back as it is).
fn conversation(pane: &Pane, home: &Path, system: &dyn System) -> Option<(Session, Option<(Vec<String>, String)>)> {
    let front = system.process(pane.front)?;
    let (agent, at) = program(&front.argv)?;
    let (name, session, moved) = match agent {
        Agent::Claude => {
            let (dir, moved) = folder(&front, "CLAUDE_CONFIG_DIR", ".claude", home)?;
            ("claude", claude_session(&dir, pane.front, front)?, moved)
        }
        Agent::Copilot => {
            // Only an npm wrapper's own program: a native Copilot's children are its helpers.
            let device = front.device;
            let mut holders = vec![(pane.front, front)];
            if at > 0 {
                holders.extend(system.on(device).into_iter().filter_map(|pid| Some((pid, system.process(pid)?))).filter(|(_, p)| p.parent == pane.front && matches!(program(&p.argv), Some((Agent::Copilot, 0)))));
            }
            let (session, moved) = copilot_session(holders, home)?;
            ("copilot", session, moved)
        }
    };
    let command = || {
        let id = session.id.as_ref()?;
        let (_, at) = program(&session.process.argv)?;
        // `env` starts it with the folder a one-time variable gave it.
        let mut argv: Vec<String> = moved.into_iter().flat_map(|v| ["env".to_owned(), v]).collect();
        argv.push(name.into());
        argv.extend(kept(agent, &session.process.argv[at + 1..])?);
        match agent {
            _ if !session.started => {}
            Agent::Claude => argv.extend(["--resume".into(), id.clone()]),
            Agent::Copilot => argv.push(format!("--resume={id}")),
        }
        let cwd = session.cwd.clone().or_else(|| system.cwd(session.pid)).filter(|d| Path::new(d).is_absolute())?;
        (argv.len() <= MOST_ARGS && argv.iter().chain([&cwd]).all(|a| !a.chars().any(char::is_control))).then_some((argv, cwd))
    };
    let command = command();
    Some((session, command))
}

fn is_token(token: &str) -> bool {
    (22..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn frame(pid: u32, command: Option<&(Vec<String>, String)>, token: &str, now: u64) -> Option<Vec<u8>> {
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

/// A command an earlier window may have reported: it matches none.
fn unknown() -> Option<(Vec<String>, String)> {
    Some((vec![], String::new()))
}

/// Tells the core about every pane whose conversation, options or folder changed since
/// `told`; with `on` false (`restore_agents`), takes back what it was told. Off the UI thread.
/// `now`, in seconds, is asked for each report: the core takes none older than a minute.
pub fn tend(panes: &[Pane], on: bool, home: &Path, now: &dyn Fn() -> u64, system: &dyn System, told: &mut Told) {
    let Told { reports, seen } = told;
    // An agent put in the background still has its command; one that is gone has none.
    reports.retain(|pid, r| system.process(*pid).is_some_and(|p| p.started == r.started));
    let send = |pid: u32, r: &mut Report| {
        r.at = now();
        let Some(frame) = frame(pid, r.command.as_ref(), &r.token, r.at) else { return false };
        system.write(pid, r.started, r.device, &frame).inspect_err(|e| tracing::warn!("cannot report how to resume agent {pid}: {e}")).is_ok()
    };
    // Takes commands back. False: one can't be written now, so the core still has it.
    let withdraw = |reports: &mut HashMap<u32, Report>, which: &dyn Fn(u32, &Report) -> bool| {
        let mut all = true;
        for (pid, r) in reports.iter_mut().filter(|(pid, r)| which(**pid, r)) {
            if let Some(command) = r.command.take()
                && !send(*pid, r)
            {
                r.command = Some(command);
                all = false;
            } else if r.command.is_none() && now() >= r.at + AGAIN {
                send(*pid, r);
            }
        }
        all
    };
    if !on {
        withdraw(reports, &|_, _| true);
        return;
    }
    for pane in panes {
        let Some((root, front)) = system.process(pane.root).zip(system.process(pane.front)) else { continue };
        if seen.insert(pane.address.clone()) {
            for pid in system.on(root.device) {
                let Some(p) = system.process(pid).filter(|p| program(&p.argv).is_some()) else { continue };
                let Some(token) = p.env.get(TOKEN).filter(|t| is_token(t)).cloned() else { continue };
                reports.entry(pid).or_insert_with(|| Report { address: pane.address.clone(), started: p.started, device: p.device, token, command: unknown(), at: 0 });
            }
        }
        // Before anything can fail: whatever is in front now, no other agent may come instead.
        // The program behind an npm wrapper is the one in front.
        let wraps = matches!(program(&front.argv), Some((Agent::Copilot, at)) if at > 0);
        let shown = |pid: u32| pid == pane.front || (wraps && system.process(pid).is_some_and(|p| p.parent == pane.front));
        if !withdraw(reports, &|pid, r| r.address == pane.address && !shown(pid)) { continue }
        let Some((session, mut command)) = conversation(pane, home, system) else { continue };
        if !withdraw(reports, &|pid, r| r.address == pane.address && pid != session.pid) { continue }
        let Some(token) = session.process.env.get(TOKEN).filter(|t| is_token(t)) else { continue };
        // The agent must be on this pane's own terminal: a tmux or ssh inside has another.
        if root.device != session.process.device { continue }
        if command.is_some() && frame(session.pid, command.as_ref(), token, now()).is_none() {
            command = None;
        }
        // Nothing to say: the core has it, or never had it and it can't come back as it is.
        if reports.get(&session.pid).map_or(command.is_none(), |r| r.command == command && (command.is_none() || now() < r.at + AGAIN)) { continue }
        let mut next = Report { address: pane.address.clone(), started: session.process.started, device: session.process.device, token: token.clone(), command, at: 0 };
        if send(session.pid, &mut next) {
            reports.insert(session.pid, next);
        }
    }
}

pub struct Here;

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl System for Here {
    fn process(&self, pid: u32) -> Option<Process> {
        unix::process(pid)
    }
    fn cwd(&self, pid: u32) -> Option<String> {
        crate::process_cwd::read(pid.into())?.into_os_string().into_string().ok()
    }
    fn on(&self, device: (u32, u32)) -> Vec<u32> {
        unix::on(device)
    }
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        unix::write(pid, started, device, bytes)
    }
}

/// Windows has no terminal device to open: a report needs another way into the pane's console.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl System for Here {
    fn process(&self, _: u32) -> Option<Process> { None }
    fn cwd(&self, _: u32) -> Option<String> { None }
    fn on(&self, _: (u32, u32)) -> Vec<u32> { vec![] }
    fn write(&self, _: u32, _: SystemTime, _: (u32, u32), _: &[u8]) -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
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

    type Stat = (u32, (u32, u32), SystemTime);

    fn pairs<'a>(strings: impl Iterator<Item = &'a [u8]>) -> HashMap<String, String> {
        strings.filter_map(|s| std::str::from_utf8(s).ok()?.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    pub fn process(pid: u32) -> Option<Process> {
        let (parent, device, started) = stat(pid)?;
        // A program the system hides these of (a shell, on macOS) still has a terminal.
        let (argv, env) = words(pid).unwrap_or_default();
        // The id can go to another process between the reads.
        (stat(pid)?.2 == started).then_some(Process { parent, device, started, argv, env })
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
    pub fn stat(pid: u32) -> Option<Stat> {
        static BOOT: std::sync::LazyLock<Option<u64>> = std::sync::LazyLock::new(|| {
            std::fs::read_to_string("/proc/stat").ok()?.lines().find_map(|l| l.strip_prefix("btime "))?.trim().parse().ok()
        });
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name, in parentheses, can hold anything. After it: state, parent, group,
        // session, tty, and fifteen fields on, the start in ticks since boot.
        let fields: Vec<&str> = stat[stat.rfind(')')? + 1..].split_ascii_whitespace().collect();
        let tty = fields.get(4)?.parse::<i32>().ok()? as u32;
        let ticks: u64 = fields.get(19)?.parse().ok()?;
        let hertz = u64::try_from(unsafe { libc::sysconf(libc::_SC_CLK_TCK) }).ok().filter(|h| *h > 0)?;
        let started = UNIX_EPOCH + Duration::from_secs((*BOOT)?) + Duration::from_millis(ticks * 1000 / hertz);
        Some((fields.get(1)?.parse().ok()?, ((tty >> 8) & 0xfff, (tty & 0xff) | ((tty >> 12) & 0xfff00)), started))
    }

    #[cfg(target_os = "macos")]
    pub fn stat(pid: u32) -> Option<Stat> {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // The kernel writes a fixed-size record; reject failed or partial reads.
        if unsafe { libc::proc_pidinfo(i32::try_from(pid).ok()?, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) } != size {
            return None;
        }
        let info = unsafe { info.assume_init() };
        let started = UNIX_EPOCH + Duration::from_secs(info.pbi_start_tvsec) + Duration::from_micros(info.pbi_start_tvusec);
        Some((info.pbi_ppid, split(info.e_tdev as i32), started))
    }

    #[cfg(target_os = "macos")]
    fn split(device: i32) -> (u32, u32) {
        (((device >> 24) & 0xff) as u32, (device & 0xff_ffff) as u32)
    }

    #[cfg(target_os = "linux")]
    pub fn on(device: (u32, u32)) -> Vec<u32> {
        std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|pid| stat(*pid).is_some_and(|s| s.1 == device)).collect()
    }

    #[cfg(target_os = "macos")]
    pub fn on((major, minor): (u32, u32)) -> Vec<u32> {
        const PROC_TTY_ONLY: u32 = 3;
        let mut pids = vec![0i32; 4096];
        let size = std::mem::size_of_val(pids.as_slice());
        let read = unsafe { libc::proc_listpids(PROC_TTY_ONLY, (major << 24) | minor, pids.as_mut_ptr().cast(), size as i32) };
        pids.truncate(usize::try_from(read).unwrap_or(0) / size_of::<i32>());
        pids.into_iter().filter_map(|pid| u32::try_from(pid).ok()).filter(|pid| *pid > 0).collect()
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
        let path = path(wanted).ok_or(ErrorKind::NotFound)?;
        let mut file = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(path)?;
        let meta = file.metadata()?;
        // Asked after opening: while the agent is on this device, no other terminal can get it.
        let still = stat(pid).is_some_and(|(_, device, at)| device == wanted && at == started);
        if !still || device(&meta) != Some(wanted) || meta.uid() != unsafe { libc::geteuid() } {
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

/// Not on Windows, where nothing is reported: its paths look different.
#[cfg(all(test, unix))]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;
    use std::time::UNIX_EPOCH;

    const ID: &str = "98eb3f24-ff28-46d9-b8ef-923a94959ad1";
    const OTHER: &str = "0baf6529-a466-4813-ad07-5edfed0205d8";
    const TOKEN_VALUE: &str = "dummy-token-replace-me";
    const TTY: (u32, u32) = (16, 5);
    const NOW: u64 = 1_795_543_200;

    /// The shell is 10, the program in front 20, and what that started 21.
    struct Fake {
        processes: HashMap<u32, Process>,
        written: RefCell<Vec<(u32, (u32, u32), String)>>,
        /// Processes whose terminal is full.
        full: Vec<u32>,
    }

    impl System for Fake {
        fn process(&self, pid: u32) -> Option<Process> { self.processes.get(&pid).cloned() }
        fn cwd(&self, _: u32) -> Option<String> { Some("/work".into()) }
        fn on(&self, device: (u32, u32)) -> Vec<u32> {
            let mut pids: Vec<u32> = self.processes.iter().filter(|(_, p)| p.device == device).map(|(pid, _)| *pid).collect();
            pids.sort();
            pids
        }
        fn write(&self, pid: u32, _: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
            if self.full.contains(&pid) { return Err(std::io::ErrorKind::WouldBlock.into()); }
            self.written.borrow_mut().push((pid, device, String::from_utf8(bytes.into()).unwrap()));
            Ok(())
        }
    }

    fn process(parent: u32, argv: &[&str]) -> Process {
        Process { parent, device: TTY, started: UNIX_EPOCH + Duration::from_secs(1000), argv: argv.iter().map(|a| a.to_string()).collect(), env: HashMap::from([(TOKEN.into(), TOKEN_VALUE.into())]) }
    }

    fn running(argv: &[&str]) -> Fake {
        Fake { processes: HashMap::from([(10, process(1, &["-zsh"])), (20, process(10, argv))]), written: RefCell::default(), full: vec![] }
    }

    impl Fake {
        fn with(mut self, pid: u32, process: Process) -> Self { self.processes.insert(pid, process); self }
        fn set(mut self, change: impl FnOnce(&mut Process)) -> Self { change(self.processes.get_mut(&20).unwrap()); self }
        fn tend(&self, home: &Path, on: bool, now: u64, told: &mut Told) {
            tend(&[Pane { address: "t1".into(), root: 10, front: 20 }], on, home, &|| now, self, told);
        }
        fn once(&self, home: &Path) -> Vec<(Vec<String>, String)> {
            self.tend(home, true, NOW, &mut open_window());
            self.sent()
        }
        /// What the core would start: each report's command and folder. Empty: a clear.
        fn sent(&self) -> Vec<(Vec<String>, String)> {
            self.written.borrow_mut().drain(..).map(|(_, device, frame)| {
                assert_eq!(device, TTY);
                assert!(frame.len() <= LONGEST);
                let body = frame.strip_prefix("\x1b]7577;").unwrap().strip_suffix("\x1b\\").unwrap();
                let (body, mac) = body.rsplit_once(":mac=").unwrap();
                assert_eq!(mac, format!("{:x}", Sha256::digest(format!("{body}:{TOKEN_VALUE}"))));
                if body.ends_with(":clear=1") { return (vec![], String::new()); }
                let field = |key: &str| body.split(':').find_map(|p| p.strip_prefix(key)).unwrap().to_owned();
                let decode = |s: &str| String::from_utf8(base64::engine::general_purpose::STANDARD.decode(s).unwrap()).unwrap();
                (field("argv=").split(',').map(decode).collect(), decode(&field("cwd=")))
            }).collect()
        }
    }

    /// A window that has looked at its terminals already: it knows what the core was told.
    fn open_window() -> Told {
        Told { seen: ["t1", "t2", "t20", "t30"].map(String::from).into(), ..Told::default() }
    }

    fn command(argv: &[&str]) -> (Vec<String>, String) {
        (argv.iter().map(|a| a.to_string()).collect(), "/work".into())
    }

    struct Home(PathBuf);
    impl std::ops::Deref for Home { type Target = Path; fn deref(&self) -> &Path { &self.0 } }
    impl Drop for Home { fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); } }

    fn home(name: &str) -> Home {
        let dir = crate::test_tmp().join(format!("apollo-resume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for folder in [".claude/sessions", ".claude/projects/-work", ".claude/projects/-other", ".copilot/session-state"] { std::fs::create_dir_all(dir.join(folder)).unwrap(); }
        for file in [".claude/projects/.DS_Store", ".copilot/session-state/.DS_Store"] { std::fs::write(dir.join(file), "").unwrap(); }
        Home(dir)
    }

    const META: &str = "{\"type\":\"mode\"}\n";

    fn claude(dir: &Path, pid: u32, id: &str, message: bool) {
        std::fs::write(dir.join(format!("sessions/{pid}.json")), json!({"pid": pid, "kind": "interactive", "sessionId": id, "cwd": "/work"}).to_string()).unwrap();
        std::fs::write(dir.join(format!("projects/-work/{id}.jsonl")), if message { format!("{META}{{\"type\":\"user\"}}\n") } else { META.into() }).unwrap();
    }

    fn copilot(home: &Path, pid: u32, id: &str, at: u64, message: bool) {
        let dir = home.join(".copilot/session-state").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        let lock = std::fs::File::create(dir.join(format!("inuse.{pid}.lock"))).unwrap();
        lock.set_modified(UNIX_EPOCH + Duration::from_secs(at)).unwrap();
        std::fs::write(dir.join("events.jsonl"), if message { "{\"type\":\"session.start\"}\n{\"type\":\"user.message\"}\n" } else { "{\"type\":\"session.start\"}\n" }).unwrap();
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
        let home = home("claude");
        claude(&home.join(".claude"), 20, ID, true);
        let system = running(&["claude", "--model", "opus", "--permission-mode", "plan", "--resume", OTHER, "--tools", "", "--add-dir", "/a", "/b", "--verbose", "delete everything"]);
        assert_eq!(system.once(&home), [command(&["claude", "--model", "opus", "--permission-mode", "plan", "--tools", "", "--add-dir", "/a", "/b", "--verbose", "--resume", ID])]);
    }

    #[test]
    fn a_change_is_reported_and_an_unchanged_pane_only_now_and_then() {
        let (home, mut told) = (home("change"), open_window());
        let dir = home.join(".claude");
        claude(&dir, 20, ID, true);
        let system = running(&["claude"]);
        for now in [NOW, NOW + 3, NOW + AGAIN - 1] { system.tend(&home, true, now, &mut told); }
        assert_eq!(system.sent(), [command(&["claude", "--resume", ID])]);
        system.tend(&home, true, NOW + AGAIN, &mut told);
        assert_eq!(system.sent().len(), 1, "one the agent's output garbled heals");
        claude(&dir, 20, OTHER, false);
        system.tend(&home, true, NOW, &mut told);
        claude(&dir, 20, OTHER, true);
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent(), [command(&["claude"]), command(&["claude", "--resume", OTHER])], "a new conversation is empty until its first message");
        std::fs::write(dir.join("sessions/20.json"), json!({"pid": 20, "sessionId": OTHER, "cwd": "/moved"}).to_string()).unwrap();
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent()[0].1, "/moved");
        let system = system.set(|p| p.started += Duration::from_secs(5));
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent().len(), 1, "another process with the same id");
    }

    #[test]
    fn an_empty_conversation_starts_again_as_it_was_started() {
        let home = home("empty");
        claude(&home.join(".claude"), 20, ID, false);
        assert_eq!(running(&["claude", "--model", "opus", "hello"]).once(&home), [command(&["claude", "--model", "opus"])]);
        copilot(&home, 20, ID, 2000, false);
        assert_eq!(running(&["copilot", "--yolo"]).once(&home), [command(&["copilot", "--yolo"])]);
    }

    #[test]
    fn copilot_is_found_by_its_newest_lock_behind_the_npm_wrapper_only() {
        let home = home("copilot");
        copilot(&home, 21, OTHER, 2000, true);
        copilot(&home, 21, ID, 3000, true);
        let resume = format!("--resume={ID}");
        let child = || process(20, &["/lib/copilot", "--yolo", "--allow-tool", "write", "shell(git:*)", "-i", "do it"]);
        let system = running(&["node", "/opt/homebrew/bin/copilot", "--yolo"]).with(21, child());
        system.tend(&home, true, NOW, &mut open_window());
        assert_eq!(system.written.borrow()[0].0, 21, "the process that holds the conversation owns the report");
        assert_eq!(system.sent(), [command(&["copilot", "--yolo", "--allow-tool", "write", "shell(git:*)", &resume])]);
        let mut tokenless = child();
        tokenless.env.clear();
        assert!(running(&["node", "/opt/homebrew/bin/copilot"]).with(21, tokenless).once(&home).is_empty(), "its own token counts");
        assert!(running(&["copilot"]).with(21, child()).once(&home).is_empty(), "a native Copilot's child is a helper");
        copilot(&home, 20, OTHER, 1500, true);
        assert_eq!(running(&["copilot"]).with(21, child()).once(&home), [command(&["copilot", &format!("--resume={OTHER}")])]);
    }

    #[test]
    fn files_an_earlier_process_left_are_not_this_ones() {
        let home = home("stale");
        claude(&home.join(".claude"), 20, ID, true);
        copilot(&home, 20, ID, 900, true);
        let late = |argv: &[&str]| running(argv).set(|p| p.started = SystemTime::now() + Duration::from_secs(60)).once(&home);
        assert!(late(&["claude"]).is_empty() && late(&["copilot"]).is_empty());
        assert!(running(&["copilot"]).once(&home).is_empty());
        copilot(&home, 20, ID, 1000, true);
        let lock = home.join(format!(".copilot/session-state/{ID}/inuse.20.lock"));
        let at = |started| { let mut p = process(1, &[]); p.started = UNIX_EPOCH + started; written(&lock, &p).is_some() };
        assert!(at(Duration::from_secs(1000)));
        assert_eq!(at(Duration::from_millis(1000_500)), cfg!(target_os = "linux"), "only Linux rounds start times");
        assert!(!at(Duration::from_secs(1002)));
        std::fs::remove_file(&lock).unwrap();
        std::fs::create_dir(&lock).unwrap();
        assert!(running(&["copilot"]).once(&home).is_empty(), "a lock is a file");
    }

    #[test]
    fn a_moved_folder_comes_back_with_the_agent() {
        let home = home("moved");
        let dir = home.join("alternate");
        for folder in ["sessions", "projects/-work"] { std::fs::create_dir_all(dir.join(folder)).unwrap(); }
        claude(&dir, 20, ID, true);
        let at = |dir: &str| running(&["claude"]).set(|p| { p.env.insert("CLAUDE_CONFIG_DIR".into(), dir.into()); }).once(&home);
        let variable = format!("CLAUDE_CONFIG_DIR={}", dir.display());
        assert_eq!(at(dir.to_str().unwrap()), [command(&["env", &variable, "claude", "--resume", ID])]);
        assert!(at("alternate").is_empty(), "a relative one depends on where it was set");

        // The program that holds the conversation has its own, not its npm wrapper's.
        let other = home.join("other");
        std::fs::create_dir_all(&other).unwrap();
        copilot(&home, 21, OTHER, 5000, true);
        std::fs::rename(home.join(".copilot"), other.join(".copilot")).unwrap();
        let mut child = process(20, &["copilot"]);
        child.env.insert("COPILOT_HOME".into(), other.join(".copilot").to_str().unwrap().into());
        let system = running(&["node", "/bin/copilot"]).set(|p| { p.env.insert("COPILOT_HOME".into(), "/wrong".into()); }).with(21, child);
        assert_eq!(system.once(&home), [command(&["env", &format!("COPILOT_HOME={}", other.join(".copilot").display()), "copilot", &format!("--resume={OTHER}")])]);
    }

    #[test]
    fn what_cannot_come_back_as_it_was_does_not_come_back() {
        let home = home("strict");
        claude(&home.join(".claude"), 20, ID, true);
        let long = "x".repeat(6000);
        let many: Vec<String> = (0..70).map(|n| format!("/{n}")).collect();
        let many: Vec<&str> = ["claude", "--add-dir"].into_iter().chain(many.iter().map(|s| s.as_str())).collect();
        for argv in [&["claude", "--new-option"][..], &["claude", "--new-option=x"], &["claude", "--print"], &["claude", "--model"], &["claude", "--append-system-prompt", "two\nlines"], &["claude", "--append-system-prompt", &long], &many] {
            assert!(running(argv).once(&home).is_empty(), "{:?}", &argv[..2]);
        }
        let mut told = open_window();
        let system = running(&["claude"]);
        system.tend(&home, true, NOW, &mut told);
        let system = Fake { written: RefCell::default(), ..system.set(|p| p.argv.push("--new-option".into())) };
        for _ in 0..2 { system.tend(&home, true, NOW, &mut told); }
        assert_eq!(system.sent(), [(vec![], String::new())], "what the core still has is taken back, once");
    }

    #[test]
    fn a_value_is_never_read_as_an_option() {
        let keep = |agent, args: &[&str]| kept(agent, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        let some = |args: &[&str]| Some(args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(keep(Agent::Claude, &["--name", "--dangerously-skip-permissions"]), some(&[]));
        assert_eq!(keep(Agent::Claude, &["--append-system-prompt", "--dangerously-skip-permissions", "hi"]), some(&["--append-system-prompt", "--dangerously-skip-permissions"]));
        assert_eq!(keep(Agent::Claude, &["--append-system-prompt", "", "first message"]), some(&["--append-system-prompt", ""]));
        assert_eq!(keep(Agent::Claude, &["--effort=high", "-c", "--fork-session", "-n", "old name", "--debug", "--", "--verbose"]), some(&["--effort=high", "--debug"]));
        assert_eq!(keep(Agent::Copilot, &["--continue", "-i", "first message", "--allow-tool", "--model", "x", "--resume=old", "--session-id", ID]), some(&["--allow-tool", "--model", "x"]));
    }

    #[test]
    fn nothing_is_written_without_a_token_a_session_or_the_panes_own_terminal() {
        let home = home("silent");
        let dir = home.join(".claude");
        claude(&dir, 20, ID, true);
        assert!(running(&["claude"]).set(|p| p.env.clear()).once(&home).is_empty());
        assert!(running(&["claude"]).set(|p| { p.env.insert(TOKEN.into(), "short".into()); }).once(&home).is_empty());
        assert!(running(&["claude"]).set(|p| p.device = (16, 9)).once(&home).is_empty());
        assert!(running(&["copilot"]).once(&home).is_empty());
        for session in [json!({"pid": 20, "kind": "print", "sessionId": ID, "cwd": "/work"}), json!({"pid": 20, "sessionId": "../../x", "cwd": "/work"}), json!({"pid": 7, "sessionId": ID, "cwd": "/work"}), json!({"pid": 20, "sessionId": ID, "cwd": "work"})] {
            std::fs::write(dir.join("sessions/20.json"), session.to_string()).unwrap();
            assert!(running(&["claude"]).once(&home).is_empty(), "{session}");
        }
    }

    #[test]
    fn only_the_apps_own_local_terminals_with_an_agent_in_front_count() {
        let record = |argv: &[&str]| json!({"address": "t1", "state": "live", "keep": true, "pid": 10, "labels": {"herdr.space": "s"}, "foreground": {"pid": 20, "argv": argv}});
        assert_eq!(pane(&record(&["claude"])), Some(Pane { address: "t1".into(), root: 10, front: 20 }));
        for argv in [&["vim", "claude"][..], &["bash", "claude"], &["node", "server.js", "claude"], &["node", "/bin/copilot-relay"], &["zsh"]] {
            assert_eq!(pane(&record(argv)), None, "{argv:?}");
        }
        for (path, value) in [("/address", json!("vps/t1")), ("/state", json!("finished")), ("/keep", json!(false)), ("/labels", json!({})), ("/foreground", Value::Null)] {
            let mut other = record(&["claude"]);
            *other.pointer_mut(path).unwrap() = value;
            assert_eq!(pane(&other), None, "{path}");
        }
    }

    #[test]
    fn turning_it_off_takes_back_what_was_told_even_when_the_session_is_gone() {
        let (home, mut told) = (home("off"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        let system = running(&["claude"]);
        system.tend(&home, false, NOW, &mut told);
        assert!(system.sent().is_empty(), "nothing was told");
        system.tend(&home, true, NOW, &mut told);
        std::fs::remove_file(home.join(".claude/sessions/20.json")).unwrap();
        for _ in 0..2 { system.tend(&home, false, NOW, &mut told); }
        assert_eq!(system.sent(), [command(&["claude", "--resume", ID]), (vec![], String::new())]);
        claude(&home.join(".claude"), 20, ID, true);
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent().len(), 1, "and on again");
    }

    #[test]
    fn a_failed_write_is_tried_again_and_only_a_gone_agent_is_forgotten() {
        let (home, mut told) = (home("retry"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        Fake { full: vec![20], ..running(&["claude"]) }.tend(&home, true, NOW, &mut told);
        assert!(told.reports.is_empty());
        let mut system = running(&["claude"]);
        system.tend(&home, true, NOW, &mut told);
        tend(&[], true, &home, &|| NOW, &system, &mut told);
        assert_eq!(told.reports.len(), 1, "an agent in the background can still be taken back");
        system.processes.remove(&20);
        tend(&[], true, &home, &|| NOW, &system, &mut told);
        assert!(told.reports.is_empty());
    }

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

    /// Which reports went out, by process: true for a command, false for one taken back.
    fn log(system: &Fake) -> Vec<(u32, bool)> {
        system.written.borrow_mut().drain(..).map(|(pid, _, frame)| (pid, !frame.contains(":clear=1:"))).collect()
    }

    fn show(system: &Fake, home: &Path, address: &str, front: u32, told: &mut Told) {
        tend(&[Pane { address: address.into(), root: 10, front }], true, home, &|| NOW, system, told);
        let live: Vec<_> = told.reports.values().filter(|r| r.address == address).filter_map(|r| r.command.as_ref()).collect();
        assert!(live.len() <= 1 || live.iter().all(|c| **c == unknown().unwrap()), "the core never has to choose");
    }

    #[test]
    fn only_the_agent_in_front_can_come_back() {
        let home = home("front");
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        // 30 beside 20, then started by it: the core would put 20 first.
        for parent in [10, 20] {
            let mut told = open_window();
            let system = running(&["claude"]).with(30, process(parent, &["claude"]));
            for front in [20, 30, 30, 20, 20] { show(&system, &home, "t1", front, &mut told); }
            assert_eq!(log(&system), [(20, true), (20, false), (30, true), (30, false), (20, true)], "parent {parent}");
            show(&system, &home, "t2", 30, &mut told);
            show(&system, &home, "t1", 20, &mut told);
            assert_eq!(log(&system), [(30, true)], "another terminal's agent changes nothing here");
        }
    }

    #[test]
    fn an_agent_that_cannot_be_told_about_leaves_no_other_to_come_instead() {
        let home = home("instead");
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        let changes: [(&str, fn(&mut Process)); 5] = [
            ("an unknown option", |p| p.argv.push("--new-option".into())),
            ("a relative folder", |p| { p.env.insert("CLAUDE_CONFIG_DIR".into(), "relative".into()); }),
            ("no session", |p| p.started = SystemTime::now() + Duration::from_secs(60)),
            ("no token", |p| p.env.clear()),
            ("another terminal", |p| p.device = (16, 9)),
        ];
        for (what, change) in changes {
            let mut told = open_window();
            let mut other = process(10, &["claude"]);
            change(&mut other);
            let system = running(&["claude"]).with(30, other);
            for front in [20, 30, 30] { show(&system, &home, "t1", front, &mut told); }
            assert_eq!(log(&system), [(20, true), (20, false)], "{what}");
            show(&system, &home, "t1", 20, &mut told);
            assert_eq!(log(&system), [(20, true)], "{what}, and back");
        }
    }

    #[test]
    fn a_session_that_cannot_be_read_for_a_moment_keeps_its_report() {
        let home = home("moment");
        claude(&home.join(".claude"), 20, ID, true);
        copilot(&home, 21, ID, 2000, true);
        for system in [running(&["claude"]), running(&["node", "/bin/copilot"]).with(21, process(20, &["copilot"]))] {
            let mut told = open_window();
            show(&system, &home, "t1", 20, &mut told);
            let away = home.join("away");
            for name in [".claude", ".copilot"] { std::fs::rename(home.join(name), away.with_extension(&name[1..])).unwrap(); }
            show(&system, &home, "t1", 20, &mut told);
            for name in [".claude", ".copilot"] { std::fs::rename(away.with_extension(&name[1..]), home.join(name)).unwrap(); }
            show(&system, &home, "t1", 20, &mut told);
            assert_eq!(log(&system).len(), 1);
        }
    }

    #[test]
    fn a_withdrawal_that_fails_is_tried_again() {
        let (home, mut told) = (home("withdraw"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        let mut system = running(&["claude"]).with(30, process(10, &["claude", "--new-option"]));
        show(&system, &home, "t1", 20, &mut told);
        system.full = vec![20];
        show(&system, &home, "t1", 30, &mut told);
        system.full.clear();
        show(&system, &home, "t1", 30, &mut told);
        assert_eq!(log(&system), [(20, true), (20, false)]);
    }

    #[test]
    fn a_withdrawal_is_said_again_now_and_then() {
        let (home, mut told) = (home("heal"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        let system = running(&["claude"]);
        system.tend(&home, true, NOW, &mut told);
        for now in [NOW + 1, NOW + 2, NOW + AGAIN, NOW + AGAIN + 1, NOW + AGAIN + 2] { system.tend(&home, false, now, &mut told); }
        assert_eq!(log(&system), [(20, true), (20, false), (20, false)]);
    }

    #[test]
    fn a_new_command_waits_until_the_old_one_is_gone() {
        let (home, mut told) = (home("waits"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        let mut system = running(&["claude"]).with(30, process(20, &["claude"]));
        show(&system, &home, "t1", 20, &mut told);
        log(&system);
        system.full = vec![20];
        show(&system, &home, "t1", 30, &mut told);
        assert_eq!(log(&system), [], "30 can be written, but 20 still has the core's word");
        system.full.clear();
        show(&system, &home, "t1", 30, &mut told);
        assert_eq!(log(&system), [(20, false), (30, true)]);
    }

    #[test]
    fn turning_it_off_and_on_with_a_full_terminal_forgets_nothing() {
        let (home, mut told) = (home("again"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        let mut system = running(&["claude"]).with(30, process(10, &["claude"]));
        show(&system, &home, "t1", 20, &mut told);
        system.full = vec![20];
        system.tend(&home, false, NOW, &mut told);
        show(&system, &home, "t1", 30, &mut told);
        system.full.clear();
        show(&system, &home, "t1", 30, &mut told);
        assert_eq!(log(&system), [(20, true), (20, false), (30, true)]);
    }

    #[test]
    fn an_agent_it_started_does_not_stand_in_for_one_that_cannot_be_told_about() {
        let (home, mut told) = (home("child"), open_window());
        claude(&home.join(".claude"), 30, OTHER, true);
        let system = running(&["claude"]).with(30, process(20, &["claude"]));
        show(&system, &home, "t1", 30, &mut told);
        show(&system, &home, "t1", 20, &mut told);
        assert_eq!(log(&system), [(30, true), (30, false)], "20 has no session; only an npm wrapper is its child");
    }

    #[test]
    fn a_new_window_takes_back_what_an_earlier_one_told() {
        let home = home("reopened");
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        let mut elsewhere = process(1, &["claude"]);
        elsewhere.device = (16, 9);
        let mut system = running(&["claude"]).with(30, process(20, &["claude"])).with(40, elsewhere).with(50, process(10, &["vim"]));
        show(&system, &home, "t1", 20, &mut Told::default());
        assert_eq!(log(&system), [(30, false), (20, true)]);
        // 30 is in front when the next window opens.
        let mut told = Told::default();
        system.full = vec![20];
        show(&system, &home, "t1", 30, &mut told);
        assert_eq!(log(&system), [], "not before 20's is gone");
        system.full.clear();
        for _ in 0..2 { show(&system, &home, "t1", 30, &mut told); }
        assert_eq!(log(&system), [(20, false), (30, true)]);
        system.tend(&home, false, NOW, &mut Told::default());
        assert_eq!(log(&system), [], "one started turned off says nothing");
    }

    #[test]
    fn two_locks_as_new_as_each_other_are_not_a_guess() {
        let (home, mut told) = (home("tie"), open_window());
        copilot(&home, 20, OTHER, 2000, true);
        let system = running(&["copilot"]);
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent(), [command(&["copilot", &format!("--resume={OTHER}")])]);
        copilot(&home, 20, ID, 2000, true);
        for _ in 0..2 { system.tend(&home, true, NOW, &mut told); }
        assert_eq!(system.sent(), [(vec![], String::new())], "what was told may be the old one");
        copilot(&home, 20, OTHER, 2001, true);
        system.tend(&home, true, NOW, &mut told);
        assert_eq!(system.sent(), [command(&["copilot", &format!("--resume={OTHER}")])]);

        // Between an npm wrapper and its program, even when the one found has no token.
        let mut wrapper = process(10, &["node", "/bin/copilot"]);
        wrapper.env.clear();
        let system = running(&["copilot"]).with(20, wrapper).with(21, process(20, &["copilot"]));
        let mut told = open_window();
        copilot(&home, 21, ID, 3000, true);
        show(&system, &home, "t1", 20, &mut told);
        copilot(&home, 20, OTHER, 3000, true);
        for _ in 0..2 { show(&system, &home, "t1", 20, &mut told); }
        assert_eq!(log(&system), [(21, true), (21, false)]);
    }

    #[test]
    fn each_report_carries_the_time_it_is_sent() {
        let (home, mut told) = (home("clock"), open_window());
        claude(&home.join(".claude"), 20, ID, true);
        claude(&home.join(".claude"), 30, OTHER, true);
        let system = running(&["claude"]).with(30, process(10, &["claude"]));
        // A pass that takes 40 s a step.
        let clock = std::cell::Cell::new(NOW);
        let now = || { clock.set(clock.get() + 40); clock.get() };
        tend(&[20, 30].map(|front| Pane { address: format!("t{front}"), root: 10, front }), true, &home, &now, &system, &mut told);
        let times: Vec<u64> = system.written.borrow().iter().map(|(_, _, f)| f.split(':').find_map(|p| p.strip_prefix("time=")).unwrap().parse().unwrap()).collect();
        assert_eq!(times, [told.reports[&20].at, told.reports[&30].at]);
        assert!(times[1] >= times[0] + 80);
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
        assert!(Here.process(u32::MAX).is_none());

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
            // Far more than a terminal holds, with nobody reading: it is cut, then ended.
            let cut = Here.write(pid, on.started, on.device, &[b'y'; 1 << 20]).is_err();
            let mut last = [0; 4096];
            let ended = std::iter::from_fn(|| main.read(&mut last).ok().filter(|n| *n > 0).map(|n| last[n - 1])).any(|b| b == 0x18);
            Some((Here.on(on.device).contains(&pid) && !Here.on((on.device.0, on.device.1 + 1)).contains(&pid), on.argv, wrote.is_ok(), got, wrong.iter().all(|w| w.is_err()), cut && ended))
        })();
        child.kill().unwrap();
        child.wait().unwrap();
        unsafe { libc::close(side) };
        let argv = ["sh", "-c", "sleep 30; :", "", "x"].map(String::from).to_vec();
        assert_eq!(tried, Some((true, argv, true, *b"\x1b]7577;x\x1b\\", true, true)));
    }

    /// The whole way round, with an agent installed here and a conversation it can resume:
    /// `HC_SESSION=test-x XDG_STATE_HOME=<scratch> RESUME_LIVE="claude --resume <id>"`, with
    /// herdr-core 0.1.23 or later as `hc` on PATH.
    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    #[ignore = "starts a real agent on an isolated HC_SESSION=test-* core and crashes it"]
    fn a_real_agent_returns_to_its_conversation_after_a_crash() {
        assert!(std::env::var("HC_SESSION").unwrap().starts_with("test-"));
        let line = std::env::var("RESUME_LIVE").unwrap();
        let core = crate::hc::Core::connect().unwrap();
        let shell = std::env::var("SHELL").unwrap();
        let t = core.run(vec![shell, "-l".into()], Some(env!("CARGO_MANIFEST_DIR").into()), json!({}), json!({"herdr.space": "s"}), None, Some((120, 40)), json!({})).unwrap();
        std::thread::sleep(std::time::Duration::from_secs(2));
        core.call("terminal.send", json!({"terminal": t, "text": line})).unwrap();
        let until = |core: &crate::hc::Core, what: &str, ready: &mut dyn FnMut(Value) -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(40);
            while !core.call("terminal.get", json!({"terminal": t})).is_ok_and(&mut *ready) {
                assert!(std::time::Instant::now() < end, "never: {what}");
                std::thread::sleep(std::time::Duration::from_millis(300));
            }
        };
        let (mut told, home) = (Told::default(), crate::mods::home());
        // Beside it can be an npm wrapper that was told nothing.
        let live = |told: &Told| told.reports.values().filter_map(|r| r.command.clone()).map(|(argv, _)| argv).find(|argv| !argv.is_empty());
        let mut before = 0;
        until(&core, "reported", &mut |record| {
            let Some(pane) = pane(&record) else { return false };
            before = pane.front;
            tend(&[pane], true, &home, &|| crate::model::now_ms() / 1000, &Here, &mut told);
            live(&told).is_some_and(|argv| argv.len() > 1)
        });
        let argv = live(&told).unwrap();
        eprintln!("RESULT reported {argv:?}");
        assert!(argv.len() > 1 && argv.last().unwrap().contains('-'), "a conversation to come back to");
        std::thread::sleep(std::time::Duration::from_secs(1));
        for holder in core.call("server.status", json!({})).unwrap()["holders"].as_array().unwrap() {
            unsafe { libc::kill(holder["pid"].as_i64().unwrap() as i32, libc::SIGKILL) };
        }
        until(&core, "back", &mut |record| pane(&record).is_some_and(|p| p.front != before));
        let mut again = Told::default();
        // Copilot can start itself again with --yolo written out: the conversation is what counts.
        until(&core, "in the same conversation", &mut |record| {
            let Some(pane) = pane(&record) else { return false };
            tend(&[pane], true, &home, &|| crate::model::now_ms() / 1000, &Here, &mut again);
            live(&again).is_some_and(|now| now.last() == argv.last())
        });
        eprintln!("RESULT back in the same conversation, reported again");
        std::thread::sleep(std::time::Duration::from_secs(3));
        eprintln!("RESULT screen {}", core.call("terminal.read", json!({"terminal": t})).unwrap()["text"].as_str().unwrap().split_whitespace().take(60).collect::<Vec<_>>().join(" "));
        core.call("terminal.kill", json!({"terminal": t})).unwrap();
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
