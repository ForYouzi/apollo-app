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
use std::collections::HashMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

const TOKEN: &str = "OSC7577_TOKEN";
/// What the core reads at most, prefix and terminator included.
const LONGEST: usize = 8192;
const MOST_ARGS: usize = 64;
/// A report is sent again after this long: the agent's own output can garble one.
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
    /// Writes to the terminal `pid` is on, if it is still the process that started then.
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()>;
}

/// What the core was told to start again for a terminal. None: nothing any more.
pub struct Told {
    pid: u32,
    started: SystemTime,
    device: (u32, u32),
    token: String,
    command: Option<(Vec<String>, String)>,
    at: u64,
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

/// A file the running process wrote, not one an earlier process with its id left behind.
/// A second's slack: Linux tells start times to the second.
fn is_from(path: &Path, process: &Process) -> bool {
    std::fs::metadata(path).and_then(|m| m.modified()).is_ok_and(|at| at + Duration::from_secs(1) >= process.started)
}

/// Whether a conversation's file has a message. None: it can't be read.
fn has_message(path: &Path, mark: &str) -> Option<bool> {
    let mut file = match open(path) {
        Ok(file) => file,
        // A file beside the folders it is looked for in (.DS_Store) has none either.
        Err(e) => return matches!(e.kind(), std::io::ErrorKind::NotFound | std::io::ErrorKind::NotADirectory).then_some(false),
    };
    // Long ones are read only up to their first message.
    let (mut text, mut chunk) = (Vec::new(), [0; 64 << 10]);
    loop {
        match file.read(&mut chunk).ok()? {
            0 => return Some(false),
            n => text.extend_from_slice(&chunk[..n]),
        }
        if text.windows(mark.len()).any(|w| w == mark.as_bytes()) {
            return Some(true);
        }
        text.drain(..text.len().saturating_sub(mark.len()));
    }
}

struct Session {
    /// The process that holds it: the one in front, or the program an npm wrapper started.
    pid: u32,
    process: Process,
    id: String,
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
    if !is_from(&path, &process) || file["pid"].as_u64() != Some(pid.into()) || file["kind"].as_str().is_some_and(|k| k != "interactive") || file["spare"] == true {
        return None;
    }
    let id = file["sessionId"].as_str().filter(|id| is_id(id))?.to_owned();
    let mut started = false;
    for project in std::fs::read_dir(dir.join("projects")).ok()? {
        // One that can't be read isn't an empty conversation: say nothing rather than start anew.
        started |= has_message(&project.ok()?.path().join(format!("{id}.jsonl")), r#""type":"user""#)?;
    }
    Some(Session { pid, process, id, cwd: file["cwd"].as_str().map(str::to_owned), started })
}

fn copilot_session(dir: &Path, holders: &[(u32, Process)]) -> Option<Session> {
    let mut found: Option<(SystemTime, usize, PathBuf)> = None;
    for session in std::fs::read_dir(dir.join("session-state")).ok()?.flatten() {
        for (n, (pid, process)) in holders.iter().enumerate() {
            let lock = session.path().join(format!("inuse.{pid}.lock"));
            // Switching conversations can leave the old lock: the newest is the one shown.
            let Ok(at) = std::fs::metadata(&lock).and_then(|m| m.modified()) else { continue };
            if is_from(&lock, process) && found.as_ref().is_none_or(|(newest, ..)| at > *newest) {
                found = Some((at, n, session.path()));
            }
        }
    }
    let (_, n, path) = found?;
    let id = path.file_name()?.to_str().filter(|id| is_id(id))?.to_owned();
    let started = has_message(&path.join("events.jsonl"), r#""type":"user.message""#)?;
    let (pid, process) = holders[n].clone();
    Some(Session { pid, process, id, cwd: None, started })
}

/// The conversation in front, and how to start it again (None: it can't come back as it is).
fn conversation(pane: &Pane, children: &dyn Fn(u32) -> Vec<u32>, home: &Path, system: &dyn System) -> Option<(Session, Option<(Vec<String>, String)>)> {
    let front = system.process(pane.front)?;
    let (agent, at) = program(&front.argv)?;
    let (name, usual, variable) = match agent {
        Agent::Claude => ("claude", ".claude", "CLAUDE_CONFIG_DIR"),
        Agent::Copilot => ("copilot", ".copilot", "COPILOT_HOME"),
    };
    let (dir, moved) = folder(&front, variable, usual, home)?;
    let session = match agent {
        Agent::Claude => claude_session(&dir, pane.front, front)?,
        Agent::Copilot => {
            // Only an npm wrapper's own program: a native Copilot's children are its helpers.
            let mut holders = vec![(pane.front, front)];
            if at > 0 {
                holders.extend(children(pane.front).into_iter().filter_map(|pid| Some((pid, system.process(pid)?))).filter(|(_, p)| p.parent == pane.front && matches!(program(&p.argv), Some((Agent::Copilot, 0)))));
            }
            copilot_session(&dir, &holders)?
        }
    };
    let command = || {
        let (_, at) = program(&session.process.argv)?;
        // `env` starts it with the folder a one-time variable gave it.
        let mut argv: Vec<String> = moved.into_iter().flat_map(|v| ["env".to_owned(), v]).collect();
        argv.push(name.into());
        argv.extend(kept(agent, &session.process.argv[at + 1..])?);
        match agent {
            _ if !session.started => {}
            Agent::Claude => argv.extend(["--resume".into(), session.id.clone()]),
            Agent::Copilot => argv.push(format!("--resume={}", session.id)),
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

/// Tells the core about every pane whose conversation, options or folder changed since
/// `told`; with `on` false (`restore_agents`), takes back what it was told. Off the UI thread.
pub fn tend(panes: &[Pane], on: bool, home: &Path, now: u64, children: &dyn Fn(u32) -> Vec<u32>, system: &dyn System, told: &mut HashMap<String, Told>) {
    // An agent put in the background still has its command; one that is gone has none.
    told.retain(|_, t| system.process(t.pid).is_some_and(|p| p.started == t.started));
    let send = |address: &str, t: &Told| {
        let Some(frame) = frame(t.pid, t.command.as_ref(), &t.token, now) else { return false };
        system.write(t.pid, t.started, t.device, &frame).inspect_err(|e| tracing::warn!("{address}: cannot report how to resume its agent: {e}")).is_ok()
    };
    if !on {
        told.retain(|address, t| {
            t.command = None;
            !send(address, t)
        });
        return;
    }
    for pane in panes {
        let Some((session, mut command)) = conversation(pane, children, home, system) else { continue };
        let Some(token) = session.process.env.get(TOKEN).filter(|t| is_token(t)) else { continue };
        // The agent must be on this pane's own terminal: a tmux or ssh inside has another.
        if system.process(pane.root).is_none_or(|root| root.device != session.process.device) { continue }
        if command.is_some() && frame(session.pid, command.as_ref(), token, now).is_none() {
            command = None;
        }
        let before = told.get(&pane.address).filter(|t| t.pid == session.pid && t.started == session.process.started);
        // Nothing to say: it can't come back as it is, and the core doesn't think so.
        if before.map_or(command.is_none(), |t| t.command == command && (command.is_none() || now < t.at + AGAIN)) { continue }
        let next = Told { pid: session.pid, started: session.process.started, device: session.process.device, token: token.clone(), command, at: now };
        if send(&pane.address, &next) {
            told.insert(pane.address.clone(), next);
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
    fn write(&self, pid: u32, started: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        unix::write(pid, started, device, bytes)
    }
}

/// Windows has no terminal device to open: a report needs another way into the pane's console.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl System for Here {
    fn process(&self, _: u32) -> Option<Process> { None }
    fn cwd(&self, _: u32) -> Option<String> { None }
    fn write(&self, _: u32, _: SystemTime, _: (u32, u32), _: &[u8]) -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
}

/// The processes `pid` started.
#[cfg(target_os = "linux")]
pub fn children(pid: u32) -> Vec<u32> {
    std::fs::read_dir("/proc").into_iter().flatten().flatten().filter_map(|e| e.file_name().to_str()?.parse().ok()).filter(|p| unix::stat(*p).is_some_and(|s| s.0 == pid)).collect()
}

#[cfg(target_os = "macos")]
pub fn children(pid: u32) -> Vec<u32> {
    let Ok(pid) = i32::try_from(pid) else { return vec![] };
    let mut pids = [0i32; 256];
    let size = std::mem::size_of_val(&pids) as i32;
    let count = unsafe { libc::proc_listchildpids(pid, pids.as_mut_ptr().cast(), size) };
    pids[..usize::try_from(count).unwrap_or(0).min(pids.len())].iter().filter_map(|p| u32::try_from(*p).ok()).filter(|p| *p > 0).collect()
}

#[cfg(not(any(target_os = "macos", target_os = "linux")))]
pub fn children(_: u32) -> Vec<u32> {
    vec![]
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use super::Process;
    use std::collections::HashMap;
    use std::io::{Error, ErrorKind, Write};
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

    /// A full terminal gets a second to drain. A report cut short is ended with CAN, so it
    /// can't swallow the agent's own output.
    pub fn write(pid: u32, started: SystemTime, wanted: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
        let path = path(wanted).ok_or(ErrorKind::NotFound)?;
        let mut file = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(path)?;
        let meta = file.metadata()?;
        // Asked after opening: while the agent is on this device, no other terminal can get it.
        let still = stat(pid).is_some_and(|(_, device, at)| device == wanted && at == started);
        if !still || device(&meta) != Some(wanted) || meta.uid() != unsafe { libc::geteuid() } {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let mut put = |bytes: &[u8]| {
            let (mut rest, end) = (bytes, Instant::now() + Duration::from_secs(1));
            while !rest.is_empty() {
                match file.write(rest) {
                    Ok(0) => return Err((rest.len(), Error::from(ErrorKind::WriteZero))),
                    Ok(n) => rest = &rest[n..],
                    Err(e) if e.kind() == ErrorKind::Interrupted => {}
                    Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                    Err(e) => return Err((rest.len(), e)),
                }
            }
            Ok(())
        };
        put(bytes).map_err(|(left, e)| {
            if left < bytes.len() {
                let _ = put(b"\x18");
            }
            e
        })
    }
}

#[cfg(test)]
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
        fails: bool,
    }

    impl System for Fake {
        fn process(&self, pid: u32) -> Option<Process> { self.processes.get(&pid).cloned() }
        fn cwd(&self, _: u32) -> Option<String> { Some("/work".into()) }
        fn write(&self, pid: u32, _: SystemTime, device: (u32, u32), bytes: &[u8]) -> std::io::Result<()> {
            if self.fails { return Err(std::io::ErrorKind::WouldBlock.into()); }
            self.written.borrow_mut().push((pid, device, String::from_utf8(bytes.into()).unwrap()));
            Ok(())
        }
    }

    fn process(parent: u32, argv: &[&str]) -> Process {
        Process { parent, device: TTY, started: UNIX_EPOCH + Duration::from_secs(1000), argv: argv.iter().map(|a| a.to_string()).collect(), env: HashMap::from([(TOKEN.into(), TOKEN_VALUE.into())]) }
    }

    fn running(argv: &[&str]) -> Fake {
        Fake { processes: HashMap::from([(10, process(1, &["-zsh"])), (20, process(10, argv))]), written: RefCell::default(), fails: false }
    }

    impl Fake {
        fn with(mut self, pid: u32, process: Process) -> Self { self.processes.insert(pid, process); self }
        fn set(mut self, change: impl FnOnce(&mut Process)) -> Self { change(self.processes.get_mut(&20).unwrap()); self }
        fn tend(&self, home: &Path, on: bool, now: u64, told: &mut HashMap<String, Told>) {
            let children = |pid| self.processes.iter().filter(|(_, p)| p.parent == pid).map(|(pid, _)| *pid).collect();
            tend(&[Pane { address: "t1".into(), root: 10, front: 20 }], on, home, now, &children, self, told);
        }
        fn once(&self, home: &Path) -> Vec<(Vec<String>, String)> {
            self.tend(home, true, NOW, &mut HashMap::new());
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
        let (home, mut told) = (home("change"), HashMap::new());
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
        system.tend(&home, true, NOW, &mut HashMap::new());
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
        let mut told = HashMap::new();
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
        let (home, mut told) = (home("off"), HashMap::new());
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
        let (home, mut told) = (home("retry"), HashMap::new());
        claude(&home.join(".claude"), 20, ID, true);
        Fake { fails: true, ..running(&["claude"]) }.tend(&home, true, NOW, &mut told);
        assert!(told.is_empty());
        let mut system = running(&["claude"]);
        system.tend(&home, true, NOW, &mut told);
        tend(&[], true, &home, NOW, &|_| vec![], &system, &mut told);
        assert_eq!(told.len(), 1, "an agent in the background can still be taken back");
        system.processes.remove(&20);
        tend(&[], true, &home, NOW, &|_| vec![], &system, &mut told);
        assert!(told.is_empty());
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
    fn a_first_message_is_found_wherever_it_starts() {
        let home = home("mark");
        let path = home.join("log");
        for before in [0, (64 << 10) - 3, 200_000] {
            std::fs::write(&path, format!("{}MARK", ".".repeat(before))).unwrap();
            assert_eq!((has_message(&path, "MARK"), has_message(&path, "MARKS")), (Some(true), Some(false)), "{before}");
        }
        assert_eq!(has_message(&home.join("missing"), "MARK"), Some(false));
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
        let mut sleep = std::process::Command::new("sleep");
        sleep.arg("30");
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
            Some((children(own).contains(&pid), wrote.is_ok(), got, wrong.iter().all(|w| w.is_err())))
        })();
        child.kill().unwrap();
        child.wait().unwrap();
        unsafe { libc::close(side) };
        assert_eq!(tried, Some((true, true, *b"\x1b]7577;x\x1b\\", true)));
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
        let (mut told, home) = (HashMap::new(), crate::mods::home());
        let mut before = 0;
        until(&core, "reported", &mut |record| {
            let Some(pane) = pane(&record) else { return false };
            before = pane.front;
            tend(&[pane], true, &home, crate::model::now_ms() / 1000, &children, &Here, &mut told);
            !told.is_empty()
        });
        let (argv, _) = told[&t].command.clone().unwrap();
        eprintln!("RESULT reported {argv:?}");
        assert!(argv.len() > 1 && argv.last().unwrap().contains('-'), "a conversation to come back to");
        std::thread::sleep(std::time::Duration::from_secs(1));
        for holder in core.call("server.status", json!({})).unwrap()["holders"].as_array().unwrap() {
            unsafe { libc::kill(holder["pid"].as_i64().unwrap() as i32, libc::SIGKILL) };
        }
        until(&core, "back", &mut |record| pane(&record).is_some_and(|p| p.front != before));
        let mut again = HashMap::new();
        // Copilot can start itself again with --yolo written out: the conversation is what counts.
        until(&core, "in the same conversation", &mut |record| {
            let Some(pane) = pane(&record) else { return false };
            tend(&[pane], true, &home, crate::model::now_ms() / 1000, &children, &Here, &mut again);
            again.get(&t).and_then(|r| r.command.clone()).is_some_and(|(now, _)| now.last() == argv.last())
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
