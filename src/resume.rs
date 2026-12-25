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
//! macOS and Linux, terminals on this computer only.

use base64::Engine as _;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

const TOKEN: &str = "OSC7577_TOKEN";
/// What the core reads at most, prefix and terminator included.
const LONGEST: usize = 8192;
const MOST_ARGS: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Agent {
    Claude,
    Copilot,
}

impl Agent {
    fn command(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Copilot => "copilot",
        }
    }
}

/// An agent in front in one of the app's own terminals.
#[derive(Debug, Clone, PartialEq)]
pub struct Pane {
    pub address: String,
    pub agent: Agent,
    /// The terminal's first process.
    root: u32,
    /// The process in front, and its arguments after the program.
    pid: u32,
    args: Vec<String>,
}

/// What the core should start again for a process, and where. None: nothing.
#[derive(Debug, Clone, PartialEq)]
pub struct Report {
    pid: u32,
    command: Option<(Vec<String>, String)>,
}

/// What the app asks the system about processes. None: it can't tell.
pub trait System {
    fn env(&self, pid: u32) -> Option<HashMap<String, String>>;
    fn parent(&self, pid: u32) -> Option<u32>;
    /// The terminal device a process is attached to.
    fn tty(&self, pid: u32) -> Option<PathBuf>;
    fn cwd(&self, pid: u32) -> Option<String>;
    fn write(&self, tty: &Path, bytes: &[u8]) -> std::io::Result<()>;
}

/// The agent a listed terminal runs, if the app may report for it.
pub fn pane(record: &Value) -> Option<Pane> {
    let address = record["address"].as_str().filter(|a| !a.contains('/'))?;
    let ours = record.pointer("/labels/herdr.space").and_then(Value::as_str).is_some_and(|s| !s.is_empty());
    if !ours || record["state"] != "live" || record["keep"] != true {
        return None;
    }
    let argv: Vec<String> = record.pointer("/foreground/argv")?.as_array()?.iter().map(|a| a.as_str().map(str::to_owned)).collect::<Option<_>>()?;
    let (agent, at) = program(&argv)?;
    let number = |v: Option<&Value>| v.and_then(Value::as_u64).and_then(|n| u32::try_from(n).ok()).filter(|n| *n > 0);
    Some(Pane {
        address: address.to_owned(),
        agent,
        root: number(record.get("pid"))?,
        pid: number(record.pointer("/foreground/pid"))?,
        args: argv[at + 1..].to_vec(),
    })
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

/// Options that go with a conversation when it comes back. Any other option is left out,
/// with its value; so is a first message, which must never be sent twice.
struct Options {
    alone: &'static [&'static str],
    one: &'static [&'static str],
    many: &'static [&'static str],
    maybe: &'static [&'static str],
}

const CLAUDE: Options = Options {
    alone: &[
        "--allow-dangerously-skip-permissions", "--dangerously-skip-permissions", "--ax-screen-reader", "--bare", "--brief",
        "--chrome", "--no-chrome", "--disable-slash-commands", "--exclude-dynamic-system-prompt-sections", "--ide",
        "--restricted", "--safe-mode", "--strict-mcp-config", "--verbose",
    ],
    one: &[
        "--model", "--permission-mode", "--effort", "--agent", "--agents", "--append-system-prompt", "--append-system-prompt-file",
        "--system-prompt", "--system-prompt-file", "--system-prompt-snapshot", "--settings", "--setting-sources", "--fallback-model",
        "--plugin-dir", "--plugin-url", "--autocompact", "--debug-file",
    ],
    many: &["--add-dir", "--allowedTools", "--allowed-tools", "--disallowedTools", "--disallowed-tools", "--tools", "--mcp-config", "--betas"],
    maybe: &["--debug", "-d", "--prompt-suggestions"],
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
    many: &["--allow-tool", "--allow-url", "--available-tools", "--deny-tool", "--deny-url", "--excluded-tools", "--secret-env-vars"],
    maybe: &["--mouse", "--bash-env"],
};

fn kept(agent: Agent, args: &[String]) -> Vec<String> {
    let options = match agent {
        Agent::Claude => &CLAUDE,
        Agent::Copilot => &COPILOT,
    };
    let value = |i: usize| args.get(i).filter(|a| !a.starts_with('-'));
    let (mut out, mut i) = (Vec::new(), 0);
    while i < args.len() && args[i] != "--" {
        let arg = &args[i];
        i += 1;
        if !arg.starts_with('-') || arg == "-" {
            continue;
        }
        let (name, inline) = arg.split_once('=').map_or((arg.as_str(), false), |(name, _)| (name, true));
        let has = |list: &[&str]| list.contains(&name);
        if inline {
            if has(options.one) || has(options.many) || has(options.maybe) {
                out.push(arg.clone());
            }
        } else if has(options.alone) {
            out.push(arg.clone());
        } else if has(options.many) {
            let values: Vec<String> = std::iter::from_fn(|| value(i).cloned().inspect(|_| i += 1)).collect();
            if !values.is_empty() {
                out.push(arg.clone());
                out.extend(values);
            }
        } else {
            // An unknown option goes with what may be its value.
            let next = value(i).cloned();
            i += usize::from(next.is_some());
            if has(options.maybe) || (has(options.one) && next.is_some()) {
                out.push(arg.clone());
                out.extend(next);
            }
        }
    }
    out
}

/// Conversation ids name files and go on a command line: only real ones count.
fn is_id(id: &str) -> bool {
    let groups: Vec<&str> = id.split('-').collect();
    groups.iter().map(|g| g.len()).eq([8, 4, 4, 4, 12]) && groups.iter().all(|g| g.bytes().all(|b| b.is_ascii_hexdigit()))
}

struct Session {
    /// The process that holds it: the one in front, or a child an npm wrapper started.
    pid: u32,
    id: String,
    cwd: Option<String>,
    /// It has a message. One without can't be resumed: the agent just starts again.
    started: bool,
}

fn claude_session(dir: &Path, pid: u32) -> Option<Session> {
    let file: Value = serde_json::from_slice(&std::fs::read(dir.join("sessions").join(format!("{pid}.json"))).ok()?).ok()?;
    if file["pid"].as_u64().is_some_and(|p| p != u64::from(pid)) || file["kind"].as_str().is_some_and(|k| k != "interactive") || file["spare"] == true {
        return None;
    }
    let id = file["sessionId"].as_str().filter(|id| is_id(id))?.to_owned();
    let name = format!("{id}.jsonl");
    // An unreadable folder isn't an empty conversation: say nothing rather than start a new one.
    let mut started = false;
    for project in std::fs::read_dir(dir.join("projects")).ok()? {
        started |= project.ok()?.path().join(&name).is_file();
    }
    Some(Session { pid, id, cwd: file["cwd"].as_str().map(str::to_owned), started })
}

fn copilot_session(dir: &Path, front: u32, system: &dyn System) -> Option<Session> {
    let mut found: Option<(std::time::SystemTime, u32, PathBuf)> = None;
    for session in std::fs::read_dir(dir.join("session-state")).ok()?.flatten() {
        for lock in std::fs::read_dir(session.path()).into_iter().flatten().flatten() {
            let name = lock.file_name();
            let Some(pid) = name.to_str().and_then(|n| n.strip_prefix("inuse.")?.strip_suffix(".lock")?.parse::<u32>().ok()) else { continue };
            if pid != front && system.parent(pid) != Some(front) {
                continue;
            }
            // Switching conversations can leave the old lock: the newest is the one shown.
            let Ok(at) = lock.metadata().and_then(|m| m.modified()) else { continue };
            if found.as_ref().is_none_or(|(newest, ..)| at > *newest) {
                found = Some((at, pid, session.path()));
            }
        }
    }
    let (_, pid, path) = found?;
    let id = path.file_name()?.to_str().filter(|id| is_id(id))?.to_owned();
    let started = std::fs::metadata(path.join("events.jsonl")).is_ok_and(|m| m.len() > 0);
    Some(Session { pid, id, cwd: None, started })
}

fn report(pane: &Pane, on: bool, env: &HashMap<String, String>, home: &Path, system: &dyn System) -> Option<Report> {
    let dir = |name: &str, usual: &str| env.get(name).filter(|d| Path::new(d).is_absolute()).map_or_else(|| home.join(usual), PathBuf::from);
    let session = match pane.agent {
        Agent::Claude => claude_session(&dir("CLAUDE_CONFIG_DIR", ".claude"), pane.pid)?,
        Agent::Copilot => copilot_session(&dir("COPILOT_HOME", ".copilot"), pane.pid, system)?,
    };
    if !on {
        return Some(Report { pid: session.pid, command: None });
    }
    let cwd = session.cwd.or_else(|| system.cwd(session.pid)).filter(|d| Path::new(d).is_absolute() && plain(d))?;
    let mut last = match (session.started, pane.agent) {
        (false, _) => vec![],
        (true, Agent::Claude) => vec!["--resume".into(), session.id],
        (true, Agent::Copilot) => vec![format!("--resume={}", session.id)],
    };
    let mut argv = vec![pane.agent.command().to_owned()];
    argv.extend(kept(pane.agent, &pane.args));
    // Options the report can't carry are left out: the conversation matters more.
    if argv.len() + last.len() > MOST_ARGS || !argv.iter().all(|a| plain(a)) || argv.iter().map(|a| a.len()).sum::<usize>() > LONGEST / 2 {
        argv.truncate(1);
    }
    argv.append(&mut last);
    Some(Report { pid: session.pid, command: Some((argv, cwd)) })
}

/// The protocol takes no control characters.
fn plain(s: &str) -> bool {
    !s.chars().any(char::is_control)
}

fn is_token(token: &str) -> bool {
    (22..=64).contains(&token.len()) && token.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn frame(report: &Report, token: &str, now: u64) -> Option<Vec<u8>> {
    let encode = |s: &str| base64::engine::general_purpose::STANDARD.encode(s);
    let command = match &report.command {
        Some((argv, cwd)) => format!("argv={}:cwd={}", argv.iter().map(|a| encode(a)).collect::<Vec<_>>().join(","), encode(cwd)),
        None => "clear=1".into(),
    };
    let body = format!("pid={}:time={now}:{command}", report.pid);
    let mac = Sha256::new().chain_update(&body).chain_update(":").chain_update(token).finalize();
    let frame = format!("\x1b]7577;{body}:mac={mac:x}\x1b\\").into_bytes();
    (frame.len() <= LONGEST).then_some(frame)
}

/// Reports every pane whose conversation or options changed since `told`; with `on` false
/// (`restore_agents`), takes the reports back. Off the UI thread.
pub fn tend(panes: &[Pane], on: bool, home: &Path, now: u64, system: &dyn System, told: &mut HashMap<String, Report>) {
    told.retain(|address, _| panes.iter().any(|p| p.address == *address));
    for pane in panes {
        let Some(env) = system.env(pane.pid) else { continue };
        let Some(token) = env.get(TOKEN).filter(|t| is_token(t)) else { continue };
        let Some(report) = report(pane, on, &env, home, system) else { continue };
        if told.get(&pane.address) == Some(&report) {
            continue;
        }
        // The agent must be on this pane's own terminal: a tmux or ssh inside has another.
        let Some(tty) = system.tty(pane.root).filter(|t| system.tty(report.pid).as_ref() == Some(t)) else { continue };
        let Some(frame) = frame(&report, token, now) else { continue };
        match system.write(&tty, &frame) {
            Ok(()) => { told.insert(pane.address.clone(), report); }
            Err(e) => tracing::warn!("{}: cannot report how to resume {}: {e}", pane.address, pane.agent.command()),
        }
    }
}

pub struct Here;

#[cfg(any(target_os = "macos", target_os = "linux"))]
impl System for Here {
    fn env(&self, pid: u32) -> Option<HashMap<String, String>> {
        unix::env(pid)
    }
    fn parent(&self, pid: u32) -> Option<u32> {
        unix::parent_and_device(pid).map(|(parent, _)| parent)
    }
    fn tty(&self, pid: u32) -> Option<PathBuf> {
        unix::tty(pid)
    }
    fn cwd(&self, pid: u32) -> Option<String> {
        crate::process_cwd::read(pid.into())?.into_os_string().into_string().ok()
    }
    fn write(&self, tty: &Path, bytes: &[u8]) -> std::io::Result<()> {
        unix::write(tty, bytes)
    }
}

/// Windows has no terminal device to open: a report needs another way into the pane's console.
#[cfg(not(any(target_os = "macos", target_os = "linux")))]
impl System for Here {
    fn env(&self, _: u32) -> Option<HashMap<String, String>> { None }
    fn parent(&self, _: u32) -> Option<u32> { None }
    fn tty(&self, _: u32) -> Option<PathBuf> { None }
    fn cwd(&self, _: u32) -> Option<String> { None }
    fn write(&self, _: &Path, _: &[u8]) -> std::io::Result<()> { Err(std::io::ErrorKind::Unsupported.into()) }
}

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod unix {
    use std::collections::HashMap;
    use std::io::{Error, ErrorKind, Write};
    use std::os::unix::fs::{FileTypeExt, MetadataExt, OpenOptionsExt};
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    fn pairs<'a>(strings: impl Iterator<Item = &'a [u8]>) -> HashMap<String, String> {
        strings.filter_map(|s| std::str::from_utf8(s).ok()?.split_once('=')).map(|(k, v)| (k.to_owned(), v.to_owned())).collect()
    }

    #[cfg(target_os = "linux")]
    pub fn env(pid: u32) -> Option<HashMap<String, String>> {
        Some(pairs(std::fs::read(format!("/proc/{pid}/environ")).ok()?.split(|b| *b == 0)))
    }

    #[cfg(target_os = "macos")]
    pub fn env(pid: u32) -> Option<HashMap<String, String>> {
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
        procargs_env(&bytes)
    }

    /// `argc`, the program's path, zeros, then `argc` arguments and the environment.
    #[cfg(target_os = "macos")]
    pub fn procargs_env(bytes: &[u8]) -> Option<HashMap<String, String>> {
        let (argc, rest) = bytes.split_first_chunk::<4>()?;
        let argc = usize::try_from(i32::from_ne_bytes(*argc)).ok()?;
        let path = rest.iter().position(|b| *b == 0)?;
        let args = path + rest[path..].iter().position(|b| *b != 0)?;
        Some(pairs(rest[args..].split(|b| *b == 0).skip(argc).take_while(|s| !s.is_empty())))
    }

    #[cfg(target_os = "linux")]
    pub fn parent_and_device(pid: u32) -> Option<(u32, (u32, u32))> {
        let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
        // The name, in parentheses, can hold anything: state, parent, group, session, tty follow it.
        let mut fields = stat[stat.rfind(')')? + 1..].split_ascii_whitespace().skip(1);
        let parent = fields.next()?.parse().ok()?;
        let tty = fields.nth(2)?.parse::<i32>().ok()? as u32;
        Some((parent, ((tty >> 8) & 0xfff, (tty & 0xff) | ((tty >> 12) & 0xfff00))))
    }

    #[cfg(target_os = "macos")]
    pub fn parent_and_device(pid: u32) -> Option<(u32, (u32, u32))> {
        let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::zeroed();
        let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
        // The kernel writes a fixed-size record; reject failed or partial reads.
        if unsafe { libc::proc_pidinfo(i32::try_from(pid).ok()?, libc::PROC_PIDTBSDINFO, 0, info.as_mut_ptr().cast(), size) } != size {
            return None;
        }
        let info = unsafe { info.assume_init() };
        Some((info.pbi_ppid, split(info.e_tdev as i32)))
    }

    #[cfg(target_os = "macos")]
    fn split(device: i32) -> (u32, u32) {
        (((device >> 24) & 0xff) as u32, (device & 0xff_ffff) as u32)
    }

    pub fn tty(pid: u32) -> Option<PathBuf> {
        let (_, device) = parent_and_device(pid)?;
        let (dir, prefix) = if cfg!(target_os = "macos") { ("/dev", "ttys") } else { ("/dev/pts", "") };
        std::fs::read_dir(dir).ok()?.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(prefix))).map(|e| e.path()).find(|path| {
            std::fs::metadata(path).is_ok_and(|m| {
                #[cfg(target_os = "macos")]
                let own = split(m.rdev() as i32);
                #[cfg(target_os = "linux")]
                let own = (libc::major(m.rdev()), libc::minor(m.rdev()));
                m.file_type().is_char_device() && own == device
            })
        })
    }

    /// Whole or not at all, as far as a terminal allows: a full one gets a second to drain,
    /// then CAN ends the cut report so it can't swallow the agent's own output.
    pub fn write(tty: &Path, bytes: &[u8]) -> std::io::Result<()> {
        let mut file = std::fs::OpenOptions::new().write(true).custom_flags(libc::O_NOCTTY | libc::O_NONBLOCK).open(tty)?;
        let meta = file.metadata()?;
        if !meta.file_type().is_char_device() || meta.uid() != unsafe { libc::geteuid() } {
            return Err(ErrorKind::PermissionDenied.into());
        }
        let (mut rest, end) = (bytes, Instant::now() + Duration::from_secs(1));
        while !rest.is_empty() {
            match file.write(rest) {
                Ok(0) => return Err(ErrorKind::WriteZero.into()),
                Ok(n) => rest = &rest[n..],
                Err(e) if e.kind() == ErrorKind::Interrupted => {}
                Err(e) if e.kind() == ErrorKind::WouldBlock && Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                Err(e) => {
                    if rest.len() < bytes.len() {
                        let _ = file.write(b"\x18");
                    }
                    return Err(Error::new(e.kind(), format!("{}: {e}", tty.display())));
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::cell::RefCell;

    const ID: &str = "98eb3f24-ff28-46d9-b8ef-923a94959ad1";
    const OTHER: &str = "0baf6529-a466-4813-ad07-5edfed0205d8";
    const TOKEN_VALUE: &str = "dummy-token-replace-me";

    struct Fake {
        env: HashMap<String, String>,
        parents: HashMap<u32, u32>,
        ttys: HashMap<u32, &'static str>,
        written: RefCell<Vec<(PathBuf, String)>>,
        fails: bool,
    }

    impl System for Fake {
        fn env(&self, _: u32) -> Option<HashMap<String, String>> { Some(self.env.clone()) }
        fn parent(&self, pid: u32) -> Option<u32> { self.parents.get(&pid).copied() }
        fn tty(&self, pid: u32) -> Option<PathBuf> { self.ttys.get(&pid).map(PathBuf::from) }
        fn cwd(&self, _: u32) -> Option<String> { Some("/work".into()) }
        fn write(&self, tty: &Path, bytes: &[u8]) -> std::io::Result<()> {
            if self.fails { return Err(std::io::ErrorKind::WouldBlock.into()); }
            self.written.borrow_mut().push((tty.into(), String::from_utf8(bytes.into()).unwrap()));
            Ok(())
        }
    }

    fn fake() -> Fake {
        Fake {
            env: HashMap::from([(TOKEN.into(), TOKEN_VALUE.into())]),
            parents: HashMap::from([(20, 10), (21, 20)]),
            ttys: HashMap::from([(10, "/dev/a"), (20, "/dev/a"), (21, "/dev/a")]),
            written: RefCell::default(),
            fails: false,
        }
    }

    fn home(name: &str) -> PathBuf {
        let dir = crate::test_tmp().join(format!("apollo-resume-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(".claude/sessions")).unwrap();
        std::fs::create_dir_all(dir.join(".claude/projects/-work")).unwrap();
        std::fs::create_dir_all(dir.join(".copilot/session-state")).unwrap();
        dir
    }

    fn claude(home: &Path, pid: u32, id: &str, started: bool) {
        std::fs::write(home.join(format!(".claude/sessions/{pid}.json")), json!({"pid": pid, "kind": "interactive", "sessionId": id, "cwd": "/work"}).to_string()).unwrap();
        if started { std::fs::write(home.join(format!(".claude/projects/-work/{id}.jsonl")), "{}").unwrap(); }
    }

    fn copilot(home: &Path, pid: u32, id: &str, started: bool) {
        let dir = home.join(".copilot/session-state").join(id);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join(format!("inuse.{pid}.lock")), pid.to_string()).unwrap();
        if started { std::fs::write(dir.join("events.jsonl"), "{}").unwrap(); }
    }

    fn record(argv: &[&str]) -> Value {
        json!({"address": "t1", "state": "live", "keep": true, "pid": 10, "labels": {"herdr.space": "s"}, "foreground": {"pid": 20, "argv": argv, "cwd": "/work"}})
    }

    /// What the core would start: the report's argv and folder.
    fn sent(system: &Fake) -> Vec<(Vec<String>, String)> {
        system.written.borrow().iter().map(|(tty, frame)| {
            assert_eq!(tty, Path::new("/dev/a"));
            let body = frame.strip_prefix("\x1b]7577;").unwrap().strip_suffix("\x1b\\").unwrap();
            let (body, mac) = body.rsplit_once(":mac=").unwrap();
            assert_eq!(mac, format!("{:x}", Sha256::digest(format!("{body}:{TOKEN_VALUE}"))));
            let field = |key: &str| body.split(':').find_map(|p| p.strip_prefix(key)).unwrap().to_owned();
            let decode = |s: &str| String::from_utf8(base64::engine::general_purpose::STANDARD.decode(s).unwrap()).unwrap();
            (field("argv=").split(',').map(decode).collect(), decode(&field("cwd=")))
        }).collect()
    }

    fn run(record: Value, home: &Path, system: &Fake, told: &mut HashMap<String, Report>) {
        tend(&pane(&record).into_iter().collect::<Vec<_>>(), true, home, 1_795_543_200, system, told);
    }

    #[test]
    fn the_frame_matches_the_protocols_published_vector() {
        let report = Report { pid: 74877, command: Some((vec!["lazygit".into()], "/home/user/src/project".into())) };
        assert_eq!(String::from_utf8(frame(&report, TOKEN_VALUE, 1_795_543_200).unwrap()).unwrap(),
            "\x1b]7577;pid=74877:time=1795543200:argv=bGF6eWdpdA==:cwd=L2hvbWUvdXNlci9zcmMvcHJvamVjdA==:mac=35cb909805c380336efd3689a125acc774a9dec8422a1d21492ebec06ca758e1\x1b\\");
    }

    #[test]
    fn claude_comes_back_in_its_conversation_with_its_options_and_without_its_first_message() {
        let (home, system, mut told) = (home("claude"), fake(), HashMap::new());
        claude(&home, 20, ID, true);
        let argv = ["claude", "--model", "opus", "--permission-mode", "bypassPermissions", "--resume", OTHER, "--add-dir", "/a", "/b", "--verbose", "delete everything"];
        run(record(&argv), &home, &system, &mut told);
        run(record(&argv), &home, &system, &mut told);
        let expected: Vec<String> = ["claude", "--model", "opus", "--permission-mode", "bypassPermissions", "--add-dir", "/a", "/b", "--verbose", "--resume", ID].map(Into::into).into();
        assert_eq!(sent(&system), [(expected, "/work".into())], "once, until something changes");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_new_conversation_replaces_the_old_one_and_an_empty_one_just_starts_again() {
        let (home, system, mut told) = (home("switch"), fake(), HashMap::new());
        claude(&home, 20, ID, true);
        run(record(&["claude"]), &home, &system, &mut told);
        claude(&home, 20, OTHER, false);
        run(record(&["claude"]), &home, &system, &mut told);
        claude(&home, 20, OTHER, true);
        run(record(&["claude"]), &home, &system, &mut told);
        let argvs: Vec<Vec<String>> = sent(&system).into_iter().map(|(argv, _)| argv).collect();
        assert_eq!(argvs, [vec!["claude", "--resume", ID], vec!["claude"], vec!["claude", "--resume", OTHER]]);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn copilot_is_found_by_its_lock_behind_the_npm_wrapper() {
        let (home, system, mut told) = (home("copilot"), fake(), HashMap::new());
        copilot(&home, 99, OTHER, true);
        copilot(&home, 21, ID, true);
        run(record(&["node", "/opt/homebrew/bin/copilot", "--yolo", "--allow-tool", "write", "shell(git:*)", "-p", "do it"]), &home, &system, &mut told);
        let expected: Vec<String> = ["copilot", "--yolo", "--allow-tool", "write", "shell(git:*)", &format!("--resume={ID}")].map(Into::into).into();
        assert_eq!(sent(&system), [(expected, "/work".into())]);
        assert!(system.written.borrow()[0].1.contains("pid=21:"), "the process that holds the conversation owns the report");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn nothing_is_written_without_a_token_a_session_or_the_panes_own_terminal() {
        let home = home("silent");
        claude(&home, 20, ID, true);
        let quiet = |system: Fake, record: Value| {
            run(record, &home, &system, &mut HashMap::new());
            assert!(system.written.borrow().is_empty());
        };
        quiet(Fake { env: HashMap::new(), ..fake() }, record(&["claude"]));
        quiet(Fake { env: HashMap::from([(TOKEN.into(), "short".into())]), ..fake() }, record(&["claude"]));
        quiet(Fake { ttys: HashMap::from([(10, "/dev/a"), (20, "/dev/b")]), ..fake() }, record(&["claude"]));
        quiet(fake(), record(&["copilot"]));
        for argv in [&["vim", "claude"][..], &["bash", "claude"], &["node", "server.js", "claude"], &["node", "/bin/copilot-relay"], &["zsh"]] {
            assert_eq!(pane(&record(argv)), None, "{argv:?}");
        }
        for (path, value) in [("/address", json!("vps/t1")), ("/state", json!("finished")), ("/keep", json!(false)), ("/labels", json!({})), ("/foreground", Value::Null)] {
            let mut other = record(&["claude"]);
            *other.pointer_mut(path).unwrap() = value;
            assert_eq!(pane(&other), None, "{path}");
        }
        std::fs::write(home.join(".claude/sessions/20.json"), json!({"kind": "print", "sessionId": ID, "cwd": "/work"}).to_string()).unwrap();
        quiet(fake(), record(&["claude"]));
        std::fs::write(home.join(".claude/sessions/20.json"), json!({"sessionId": "../../x", "cwd": "/work"}).to_string()).unwrap();
        quiet(fake(), record(&["claude"]));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn a_failed_write_is_tried_again_and_a_closed_pane_is_forgotten() {
        let (home, mut told) = (home("retry"), HashMap::new());
        claude(&home, 20, ID, true);
        run(record(&["claude"]), &home, &Fake { fails: true, ..fake() }, &mut told);
        assert!(told.is_empty());
        let system = fake();
        run(record(&["claude"]), &home, &system, &mut told);
        assert_eq!((sent(&system).len(), told.len()), (1, 1));
        run(record(&["zsh"]), &home, &system, &mut told);
        assert!(told.is_empty(), "the same conversation in a later process is reported again");
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn turning_it_off_takes_the_reports_back() {
        let (home, system, mut told) = (home("off"), fake(), HashMap::new());
        claude(&home, 20, ID, true);
        let panes = [pane(&record(&["claude"])).unwrap()];
        for on in [true, false, false, true] { tend(&panes, on, &home, 1_795_543_200, &system, &mut told); }
        let kinds: Vec<bool> = system.written.borrow().iter().map(|(_, frame)| frame.contains(":clear=1:mac=")).collect();
        assert_eq!(kinds, [false, true, false]);
        assert!(system.written.borrow()[1].1.starts_with("\x1b]7577;pid=20:time=1795543200:clear=1:mac="));
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn options_a_report_cannot_carry_are_left_out_but_the_conversation_stays() {
        let (home, system, mut told) = (home("long"), fake(), HashMap::new());
        claude(&home, 20, ID, true);
        run(record(&["claude", "--append-system-prompt", "two\nlines"]), &home, &system, &mut told);
        run(record(&["claude", "--append-system-prompt", &"x".repeat(9000)]), &home, &system, &mut HashMap::new());
        for (argv, _) in sent(&system) { assert_eq!(argv, ["claude", "--resume", ID]); }
        assert_eq!(system.written.borrow().len(), 2);
        std::fs::remove_dir_all(home).unwrap();
    }

    #[test]
    fn unknown_options_go_with_their_value() {
        let keep = |agent, args: &[&str]| kept(agent, &args.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(keep(Agent::Claude, &["--new-option", "value", "--effort=high", "-c", "--fork-session", "-n", "old name", "--debug", "--", "--verbose"]), ["--effort=high", "--debug"]);
        assert_eq!(keep(Agent::Claude, &["--model"]), Vec::<String>::new());
        assert_eq!(keep(Agent::Copilot, &["--continue", "-i", "first message", "--model", "x", "--resume=old", "--session-id", ID]), ["--model", "x"]);
    }

    #[cfg(any(target_os = "macos", target_os = "linux"))]
    #[test]
    fn the_system_reads_processes_and_writes_a_terminal() {
        use std::io::Read;
        use std::os::fd::FromRawFd;
        let own = std::process::id();
        assert_eq!(Here.env(own).unwrap().get("PATH").cloned(), std::env::var("PATH").ok());
        assert_eq!(Here.parent(own), Some(std::os::unix::process::parent_id()));
        assert!(Here.env(u32::MAX).is_none() && Here.parent(u32::MAX).is_none() && Here.tty(u32::MAX).is_none());

        let (mut main, mut side) = (0, 0);
        let mut name = [0; 128];
        assert_eq!(unsafe { libc::openpty(&mut main, &mut side, name.as_mut_ptr(), std::ptr::null_mut(), std::ptr::null_mut()) }, 0);
        let path = PathBuf::from(unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_str().unwrap());
        let mut main = unsafe { std::fs::File::from_raw_fd(main) };
        let mut child = {
            use std::os::unix::process::CommandExt;
            let mut sleep = std::process::Command::new("sleep");
            sleep.arg("30");
            unsafe { sleep.pre_exec(move || if libc::setsid() < 0 || libc::ioctl(side, libc::TIOCSCTTY as _, 0) < 0 { Err(std::io::Error::last_os_error()) } else { Ok(()) }) };
            sleep.spawn().unwrap()
        };
        // macOS cuts a terminal off once its first process ends: write while it runs.
        let (found, wrote) = (Here.tty(child.id()), Here.write(&path, b"\x1b]7577;x\x1b\\"));
        let mut got = [0; 10];
        let read = main.read_exact(&mut got);
        child.kill().unwrap();
        child.wait().unwrap();
        assert_eq!(found, Some(path));
        wrote.unwrap();
        read.unwrap();
        assert_eq!(&got, b"\x1b]7577;x\x1b\\");
        unsafe { libc::close(side) };
        assert!(Here.write(Path::new("/dev/null"), b"x").is_err() || unsafe { libc::geteuid() } == 0, "only the person's own terminal");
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
            before = pane.pid;
            tend(&[pane], true, &home, crate::model::now_ms() / 1000, &Here, &mut told);
            !told.is_empty()
        });
        let (argv, _) = told[&t].command.clone().unwrap();
        eprintln!("RESULT reported {argv:?}");
        assert!(argv.len() > 1 && argv.last().unwrap().contains('-'), "a conversation to come back to");
        std::thread::sleep(std::time::Duration::from_secs(1));
        for holder in core.call("server.status", json!({})).unwrap()["holders"].as_array().unwrap() {
            unsafe { libc::kill(holder["pid"].as_i64().unwrap() as i32, libc::SIGKILL) };
        }
        until(&core, "back", &mut |record| pane(&record).is_some_and(|p| p.pid != before));
        let mut again = HashMap::new();
        // Copilot can start itself again with --yolo written out: the conversation is what counts.
        until(&core, "in the same conversation", &mut |record| {
            let Some(pane) = pane(&record) else { return false };
            tend(&[pane], true, &home, crate::model::now_ms() / 1000, &Here, &mut again);
            again.get(&t).and_then(|r| r.command.clone()).is_some_and(|(now, _)| now.last() == argv.last())
        });
        eprintln!("RESULT back in the same conversation, reported again");
        std::thread::sleep(std::time::Duration::from_secs(3));
        eprintln!("RESULT screen {}", core.call("terminal.read", json!({"terminal": t})).unwrap()["text"].as_str().unwrap().split_whitespace().take(60).collect::<Vec<_>>().join(" "));
        core.call("terminal.kill", json!({"terminal": t})).unwrap();
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn process_arguments_are_not_mistaken_for_its_environment() {
        let mut bytes = 2i32.to_ne_bytes().to_vec();
        bytes.extend(b"/bin/claude\0\0\0\0claude\0OSC7577_TOKEN=argument\0OSC7577_TOKEN=real\0HOME=/h\0\0junk=1\0");
        let env = unix::procargs_env(&bytes).unwrap();
        assert_eq!((env[TOKEN].as_str(), env["HOME"].as_str(), env.len()), ("real", "/h", 2));
        assert!(unix::procargs_env(&bytes[..3]).is_none());
    }
}
