//! The app's log, `app.log` in its home: `error!`, `info!` and `debug!`, each one line written with
//! one call, as apollo-core writes its own. This is the one place that writes one.
//!
//! Never what is typed, what programs print, their arguments, prompts, the clipboard, what documents
//! and settings say, keys, or a text from a server, ssh, git, an agent or a mod: it is said in words
//! of ours, with the kind of an error (`why`). The names of agents, panes, spaces, machines and mods
//! are the exception. In a command, such as `apollo-app check`, they tell the person who runs it.

use std::collections::{BTreeSet, HashMap};
use std::error::Error;
use std::fmt;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock, PoisonError};

use apollo_shell::logs::{Kind, Report, SCRIPT};
use serde_json::Value;

pub const FILE: &str = "app.log";
/// A full one is renamed to `app.log.1`, in place of an older one.
const LIMIT: u64 = 1 << 20;
/// The level of one start, whatever settings.json says.
const VAR: &str = "APOLLO_APP_LOG";

/// Something didn't work, and the person lost something or may have to act.
macro_rules! error {
    ($($text:tt)*) => { $crate::logs::write($crate::logs::Level::Error, format_args!($($text)*)) };
}
/// The life of the app: rare.
macro_rules! info {
    ($($text:tt)*) => { $crate::logs::write($crate::logs::Level::Info, format_args!($($text)*)) };
}
/// What helps to find a fault.
macro_rules! debug {
    ($($text:tt)*) => { $crate::logs::write($crate::logs::Level::Debug, format_args!($($text)*)) };
}
pub(crate) use {debug, error, info};

#[derive(Clone, Copy, Debug, Default, PartialEq, PartialOrd, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Error,
    #[default]
    Info,
    Debug,
}

impl Level {
    pub fn is_info(&self) -> bool {
        *self == Self::Info
    }
}

static PATH: OnceLock<PathBuf> = OnceLock::new();
static LEVEL: AtomicU8 = AtomicU8::new(Level::Info as u8);
/// `APOLLO_APP_LOG` counts, not the setting.
static FIXED: AtomicBool = AtomicBool::new(false);
static OPENED: AtomicBool = AtomicBool::new(false);
/// What goes on at the moment: things that fail and are tried again, a machine that is away.
static GOING_ON: Mutex<BTreeSet<String>> = Mutex::new(BTreeSet::new());
/// What a line calls each terminal of the last listing.
static NAMES: Mutex<Option<HashMap<String, String>>> = Mutex::new(None);

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// From now on this process is the window's. Before it has threads: what it starts gets no `APOLLO_APP_LOG`.
pub fn start() {
    start_in(&crate::mods::app_dir());
    let asked = std::env::var(VAR).ok().filter(|name| !name.is_empty());
    unsafe { std::env::remove_var(VAR) };
    if let Some(name) = asked {
        let level = serde_json::from_value(name.as_str().into());
        set_level(*level.as_ref().unwrap_or(&Level::Info));
        FIXED.store(true, Ordering::Relaxed);
        if level.is_err() {
            error!("{VAR} is not error, info or debug: it counts as info");
        }
    }
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |panic| {
        let at = panic.location().map(|at| format!(" at {}:{}", at.file(), at.line())).unwrap_or_default();
        // Only a text that is written in the source: any other can hold what was read or typed.
        match panic.payload().downcast_ref::<&'static str>() {
            Some(text) => error!("panic{at}: {text}"),
            None => error!("panic{at}"),
        }
        if !OPENED.load(Ordering::Relaxed) {
            default(panic);
        }
    }));
}

fn start_in(home: &Path) {
    let _ = std::fs::create_dir_all(home);
    let _ = PATH.set(home.join(FILE));
    apollo_shell::logs::listen(runtime);
    let _ = log::set_logger(&Others);
}

/// The window is there: from now on nothing goes to the terminal it was started from, whoever prints
/// it (AppKit does).
pub fn opened() {
    OPENED.store(true, Ordering::Relaxed);
    #[cfg(unix)]
    if let Ok(nowhere) = std::fs::OpenOptions::new().write(true).open("/dev/null") {
        use std::os::fd::AsRawFd;
        for output in [1, 2] {
            unsafe { libc::dup2(nowhere.as_raw_fd(), output) };
        }
    }
}

/// `"log"` in settings.json.
pub fn set_level(level: Level) {
    if !FIXED.load(Ordering::Relaxed) {
        LEVEL.store(level as u8, Ordering::Relaxed);
        log::set_max_level(if level == Level::Debug { log::LevelFilter::Error } else { log::LevelFilter::Off });
    }
}

/// What the macros call.
pub fn write(level: Level, text: fmt::Arguments) {
    if level as u8 > LEVEL.load(Ordering::Relaxed) {
        return;
    }
    let text = one_line(&text.to_string());
    let Some(path) = PATH.get() else {
        if !cfg!(test) {
            eprintln!("apollo-app: {text}");
        }
        return;
    };
    static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());
    let _held = held(&ONE_AT_A_TIME);
    append(path, &line(jiff::Timestamp::now(), level, &text));
}

/// Opened for each line, which are few: one that somebody deleted is there again. Without room on the disk the app goes on.
fn append(path: &Path, line: &str) {
    if std::fs::metadata(path).is_ok_and(|log| log.len() + line.len() as u64 > LIMIT) {
        let _ = std::fs::rename(path, path.with_extension("log.1"));
    }
    let mut options = std::fs::OpenOptions::new();
    options.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let _ = options.open(path).and_then(|mut log| log.write_all(line.as_bytes()));
}

fn line(at: jiff::Timestamp, level: Level, text: &str) -> String {
    let level = match level {
        Level::Error => "error",
        Level::Info => "info",
        Level::Debug => "debug",
    };
    format!("{at:.3} {level:<5} app[{}]: {text}\n", std::process::id())
}

/// With everything escaped that could make it two.
pub(crate) fn one_line(text: &str) -> String {
    let mut line = String::with_capacity(text.len());
    for c in text.chars() {
        // Line breaks, and what turns the rest of a line around.
        let odd = matches!(c, '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}');
        if c.is_control() || odd { line.extend(c.escape_default()) } else { line.push(c) }
    }
    line
}

/// Notes that `what` goes on. Whether it is news.
pub fn began(what: &str) -> bool {
    held(&GOING_ON).insert(what.into())
}

/// Notes that `what` is over, and every `what: …`. Whether any went on until now.
pub fn ended(what: &str) -> bool {
    let mut going_on = held(&GOING_ON);
    let before = going_on.len();
    going_on.retain(|name| !name.strip_prefix(what).is_some_and(|rest| rest.is_empty() || rest.starts_with(": ")));
    going_on.len() < before
}

/// `what` failed and may be tried again: one line when that begins, and `debug` ones until it `ended`.
pub fn failing(what: &str, level: Level, text: fmt::Arguments) {
    write(if began(what) { level } else { Level::Debug }, text);
}

/// A file of the app's that can't be written, once until it can.
pub fn written<T>(path: &Path, result: &std::io::Result<T>) {
    let what = format!("write {}", path.display());
    match result {
        Err(e) => failing(&what, Level::Error, format_args!("cannot write {}: {}", path.display(), why(e))),
        Ok(_) if ended(&what) => info!("{} can be written again", path.display()),
        Ok(_) => {}
    }
}

/// An error whose reason is in words of ours, which quote nothing: a log can have them.
#[derive(Debug)]
pub struct Known {
    pub message: String,
    pub why: &'static str,
}

impl fmt::Display for Known {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.message)
    }
}

impl Error for Known {}

/// What a log can have of an error that may come from anywhere: the system's words or ours, the kind
/// core gives it, or where a file is wrong. Never what it quotes.
pub fn why(e: &(dyn Error + 'static)) -> String {
    let mut next = Some(e);
    while let Some(e) = next {
        if let Some(e) = e.downcast_ref::<Known>() {
            return e.why.into();
        }
        if let Some(e) = e.downcast_ref::<crate::apc::RpcError>() {
            return format!("core says {}", e.kind().map_or("no", word));
        }
        if let Some(e) = e.downcast_ref::<crate::apc::ConnectError>() {
            return format!("core says {}", word(&e.kind));
        }
        if let Some(e) = e.downcast_ref::<serde_json::Error>() {
            return format!("not valid at line {}, column {}", e.line(), e.column());
        }
        if let Some(notify::Error { kind: notify::ErrorKind::Io(e), .. }) = e.downcast_ref::<notify::Error>() {
            return why(e);
        }
        if let Some(e) = e.downcast_ref::<std::io::Error>() {
            return if e.raw_os_error().is_some() { e.to_string() } else { e.kind().to_string() };
        }
        next = e.source();
    }
    "an error of another kind".into()
}

/// A code or a version that came from elsewhere, if it looks like one.
pub fn word(text: &str) -> &str {
    let plain = (1..=40).contains(&text.len()) && text.bytes().all(|b| b.is_ascii_alphanumeric() || b"_-.+".contains(&b));
    if plain { text } else { "something unusual" }
}

/// The names that people gave, by what a line calls them. An agent's name is `agent_name`: its label
/// can be from an agent that ran there before. Never `names`: a program's title can be in there.
fn known_as(address: &str, record: &Value) -> String {
    const LONGEST: usize = 60;
    let label = |key: &str| record["labels"][key].as_str();
    let names = [("agent", record["agent_name"].as_str()), ("pane", label("apollo.given-pane")), ("space", label("apollo.given-space"))];
    let names = names.into_iter().filter_map(|(what, name)| {
        let name = name.filter(|name| !name.trim().is_empty())?;
        let mut short: String = name.chars().take(LONGEST).collect();
        if short.len() < name.len() {
            short.push('…');
        }
        // Whatever is in it, it ends at its last quote.
        Some(format!("{what} \"{}\"", short.replace('\\', "\\\\").replace('"', "\\\"")))
    });
    let names: Vec<_> = record["name"].as_str().map(String::from).into_iter().chain(names).collect();
    if names.is_empty() { address.into() } else { format!("{address} ({})", names.join(", ")) }
}

/// The terminals there are, as `terminal` calls them until the next listing.
pub fn know(terminals: &HashMap<String, Value>) {
    *held(&NAMES) = Some(terminals.iter().map(|(address, record)| (address.clone(), known_as(address, record))).collect());
}

/// `t7 (web, agent "Fix login", pane "server", space "storefront")`, with the names there are, as core has it.
pub fn terminal(address: &str) -> String {
    held(&NAMES).as_ref().and_then(|names| names.get(address)).cloned().unwrap_or_else(|| address.into())
}

/// `this machine`, or its name.
pub fn machine(name: &str) -> String {
    if name.is_empty() { "this machine".into() } else { format!("machine {name:?}") }
}

/// What the runtime of mods says, without what it quotes. A mod that goes on failing is one line
/// until somebody edits it.
fn runtime(report: &Report) {
    // The policy's name is the mod's, and the props of its copy.
    let name = report.application.as_deref().map(|name| name.split(['{', '[']).next().unwrap_or_default());
    let mod_ = name.map_or("a mod".into(), |name| format!("mod {name:?}"));
    let what = format!("mod {}: {}:{}", name.unwrap_or_default(), report.from, report.line);
    match report.kind {
        Kind::Printed => {}
        Kind::Error => failing(&what, Level::Error, format_args!("{mod_}: {}", report.text)),
        Kind::Failed => failing(&what, Level::Info, format_args!("{mod_} failed: {}", report.text)),
        // It would come with every frame.
        Kind::Advice if !began(&what) => {}
        Kind::Advice if report.from == SCRIPT => debug!("{mod_} warns with {}", report.text),
        Kind::Advice | Kind::Debug => debug!("{mod_}: {}", report.text),
    }
}

/// What the libraries say, such as the one that draws the window: where, once each. Their text can hold anything.
struct Others;

impl log::Log for Others {
    fn enabled(&self, metadata: &log::Metadata) -> bool {
        metadata.level() == log::Level::Error
    }

    fn log(&self, record: &log::Record) {
        let from = format!("{}:{}", record.module_path_static().unwrap_or("a library"), record.line().unwrap_or(0));
        if self.enabled(record.metadata()) && began(&format!("library: {from}")) {
            debug!("an error in {from}");
        }
    }

    fn flush(&self) {}
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn folder(name: &str) -> PathBuf {
        let folder = crate::test_tmp().join(format!("apollo-logs-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_line_has_the_time_the_level_the_process_and_one_text() {
        let at = "2026-12-29T17:30:12.0079Z".parse().unwrap();
        let text = one_line("cannot save: a\nb\r\u{1b}[31m\u{2028}c: No space");
        assert_eq!(
            line(at, Level::Info, &text),
            format!("2026-12-29T17:30:12.007Z info  app[{}]: cannot save: a\\nb\\r\\u{{1b}}[31m\\u{{2028}}c: No space\n", std::process::id())
        );
    }

    #[test]
    fn of_an_error_from_elsewhere_only_its_kind_is_said() {
        let refused = |data: Value| anyhow::Error::new(crate::apc::RpcError(json!({"message": "SECRET", "data": data}))).context("SECRET");
        assert_eq!(why(refused(json!({"kind": "not_found", "hint": "SECRET"})).as_ref()), "core says not_found");
        assert_eq!(why(refused(json!({"kind": "SECRET token"})).as_ref()), "core says something unusual");
        assert_eq!(why(refused(Value::Null).as_ref()), "core says no");
        assert_eq!(why(&crate::apc::ConnectError { message: "SECRET".into(), kind: "unavailable".into() }), "core says unavailable");
        assert_eq!(why(&serde_json::from_str::<u32>(r#""SECRET""#).unwrap_err()), "not valid at line 1, column 8");
        assert_eq!(why(&std::io::Error::other("SECRET")), "other error");
        assert!(why(&std::io::Error::from_raw_os_error(2)).contains("os error 2"));
        assert_eq!(why(&notify::Error::io(std::io::Error::other("SECRET"))), "other error");
        assert_eq!(why(&*anyhow::Error::new(Known { message: "SECRET".into(), why: "lost the core" }).context("SECRET")), "lost the core");
        assert_eq!(why(&*anyhow::anyhow!("SECRET")), "an error of another kind");
    }

    #[test]
    fn a_terminal_has_the_names_there_are_as_core_says_them() {
        assert_eq!(known_as("box/t7", &json!({"labels": {"note": "private", "apollo.name": "of another agent"}})), "box/t7");
        assert_eq!(known_as("t7", &json!({"agent_name": " ", "labels": {"apollo.given-pane": ""}})), "t7");
        let labels = json!({"apollo.given-space": "storefront", "apollo.given-pane": "server", "apollo.pane-name": "storefront #1", "apollo.space-name": "old"});
        assert_eq!(known_as("t7", &json!({"agent_name": "Fix login", "labels": labels})), r#"t7 (agent "Fix login", pane "server", space "storefront")"#);
        let names = json!({"agent": "SECRET", "short": "SECRET", "given": true, "tab": "SECRET", "workspace": "SECRET", "folder": "SECRET", "cwd": "/SECRET"});
        assert_eq!(known_as("t7", &json!({"title": "SECRET", "names": names, "labels": {}})), "t7");
        assert_eq!(known_as("t7", &json!({"name": "web", "agent_name": r#"修复 "b" \n"#})), r#"t7 (web, agent "修复 \"b\" \\n")"#);
        for (long, short) in [("界".repeat(60), "界".repeat(60)), ("界".repeat(61), "界".repeat(60) + "…")] {
            assert_eq!(known_as("t7", &json!({"labels": {"apollo.given-pane": long}})), format!("t7 (pane \"{short}\")"));
        }
    }

    #[test]
    fn a_full_log_is_moved_aside_and_there_are_two_at_most() {
        let folder = folder("limit");
        let log = folder.join(FILE);
        for text in ["first\n", "second\n", "third\n"] {
            append(&log, text);
            std::fs::write(&log, text.to_owned() + &"x".repeat(LIMIT as usize - text.len())).unwrap();
        }
        append(&log, "fourth\n");
        let files: BTreeSet<_> = std::fs::read_dir(&folder).unwrap().map(|file| file.unwrap().file_name().into_string().unwrap()).collect();
        assert_eq!(files, ["app.log", "app.log.1"].map(String::from).into());
        assert_eq!(std::fs::read_to_string(&log).unwrap(), "fourth\n");
        assert!(std::fs::read_to_string(folder.join("app.log.1")).unwrap().starts_with("third\n"));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn what_fails_again_and_again_begins_once_and_ends_once() {
        assert!(!ended("logs test"));
        assert_eq!([began("logs test"), began("logs test"), began("logs test 2")], [true, false, true]);
        assert_eq!([ended("logs test"), ended("logs test"), ended("logs test 2")], [true, false, true]);
        assert_eq!([began("logs test: a"), began("logs test: b"), began("logs test: a")], [true, true, false]);
        assert_eq!([ended("logs test"), ended("logs test")], [true, false]);
    }

    /// Runs a test of this file in a process of its own: stderr, a panic hook and the log are everybody's.
    fn alone(name: &str, env: &[(&str, &str)]) -> (String, Vec<String>) {
        let home = folder(name);
        let out = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", &format!("logs::tests::{name}"), "--nocapture", "--test-threads=1"])
            .env("APOLLO_APP_HOME", &home).env("APOLLO_TEST_LOGS", name).env_remove(VAR).envs(env.iter().copied()).output().unwrap();
        let log = std::fs::read_to_string(home.join(FILE)).unwrap();
        std::fs::remove_dir_all(home).unwrap();
        let texts = log.lines().map(|line| line.split_once(": ").unwrap().1.into()).collect();
        (String::from_utf8_lossy(&out.stderr).into_owned(), texts)
    }

    #[test]
    fn panics() {
        if std::env::var("APOLLO_TEST_LOGS").as_deref() != Ok("panics") { return; }
        start();
        let panic = |text: &'static str, quote: &'static str| drop(std::thread::spawn(move || if quote.is_empty() { panic!("words of the source") } else { panic!("{text} {quote}") }).join());
        panic("before", "SECRET");
        opened();
        eprintln!("printed after");
        println!("printed after");
        panic("after", "SECRET");
        panic("", "");
    }

    #[cfg(unix)]
    #[test]
    fn a_window_from_a_shell_says_there_only_why_it_cannot_start() {
        let (said, log) = alone("panics", &[]);
        assert!(said.contains("before SECRET") && !said.contains("after") && !said.contains("words"), "{said}");
        assert_eq!(log.len(), 3, "{log:?}");
        assert!(log.iter().all(|text| text.starts_with("panic at ") && !text.contains("SECRET")), "{log:?}");
        assert!(log[2].ends_with(": words of the source"), "{log:?}");
    }

    #[test]
    fn levels() {
        if std::env::var("APOLLO_TEST_LOGS").as_deref() != Ok("levels") { return; }
        start();
        let folder = crate::mods::app_dir().join("not/there.json");
        for level in [Level::Info, Level::Error, Level::Debug] {
            set_level(level);
            error!("an error at {level:?}");
            info!("an info at {level:?}");
            debug!("a debug at {level:?}");
        }
        set_level(Level::Info);
        for _ in 0..100 { written(&folder, &std::fs::write(&folder, "")); }
        written(&folder, &Ok(()));
        assert!(std::env::var_os(VAR).is_none(), "what the app starts has a level of its own");
    }

    #[test]
    fn the_setting_counts_at_once_and_the_variable_for_one_start() {
        let all = |level: &str| ["an error", "an info", "a debug"].map(|what| format!("{what} at {level}"));
        let written = alone("levels", &[]).1;
        let expected: Vec<_> = [&all("Info")[..2], &all("Error")[..1], &all("Debug")[..]].concat();
        assert_eq!(written[..6], expected);
        assert!(written[6].starts_with("cannot write ") && written[7].ends_with("can be written again") && written.len() == 8, "{written:?}");
        let errors = alone("levels", &[(VAR, "error")]).1;
        assert_eq!(errors.len(), 4, "100 failures in a row are one: {errors:?}");
        let debug = alone("levels", &[(VAR, "debug")]).1;
        assert_eq!(debug.len(), 9 + 101);
        assert!(alone("levels", &[(VAR, "loud")]).1[0].starts_with("APOLLO_APP_LOG is not error, info or debug"));
    }

    /// Only this file writes logs. What commands answer in a terminal is no log.
    #[test]
    fn nothing_writes_a_log_but_this_file() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR"));
        let answers = ["src/main.rs", "src/control.rs", "src/import.rs", "src/github_mods.rs", "src/integration.rs", "src/check.rs", "src/report.rs", "src/completion.rs", "src/macos_check.rs", "crates/apollo-shell/src/host.rs"];
        let around = regex::Regex::new(r"\b(tracing|log|env_logger)::|\be?print(ln)?!|\bdbg!|\bstd(err|out)\(\)|OutputDebugString|NSLog").unwrap();
        let mut folders = vec![root.join("src"), root.join("crates/apollo-shell/src")];
        let (mut wrong, mut files) = (Vec::new(), 0);
        while let Some(folder) = folders.pop() {
            for entry in std::fs::read_dir(folder).unwrap() {
                let path = entry.unwrap().path();
                let name = path.strip_prefix(root).unwrap().to_str().unwrap().replace('\\', "/");
                if path.is_dir() {
                    if !name.ends_with("/tests") && !name.ends_with("/look") { folders.push(path); }
                    continue;
                }
                if !name.ends_with(".rs") || name.ends_with("_tests.rs") || name.ends_with("/look.rs") || name == "src/logs.rs" { continue; }
                files += 1;
                let text = std::fs::read_to_string(&path).unwrap().replace("\r\n", "\n");
                let code = text.split("\nmod tests {").next().unwrap();
                // From `logs::start` on it is the window.
                let window = if name == "src/main.rs" { code.find("logs::start()").unwrap() } else if answers.contains(&name.as_str()) { code.len() } else { 0 };
                for (n, line) in code[window..].lines().enumerate() {
                    let code = line.split("//").next().unwrap();
                    if around.is_match(code) && !line.contains("WARN  apollo_app::mods: check:") { wrong.push(format!("{name}, {n}: {line}")); }
                }
            }
        }
        assert!(files > 100, "{files}");
        assert!(wrong.is_empty(), "use crate::logs:\n{}", wrong.join("\n"));
        for manifest in ["Cargo.toml", "crates/apollo-shell/Cargo.toml"] {
            assert!(!std::fs::read_to_string(root.join(manifest)).unwrap().contains("\ntracing"), "{manifest}");
        }
    }
}
