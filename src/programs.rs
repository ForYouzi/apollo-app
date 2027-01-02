//! What runs in a terminal, as people see it: a name, an icon and a tile.
//! One table for every mod: `defaults/programs.json` (built in), with the
//! person's `programs.json` in the home folder on top (entry by entry). The
//! shipped icons are written to `icons/` in the home folder (the app's;
//! rewritten when they change). Mods read the result as `program` on
//! panes, agents and terminals.

use apollo_agents::{Agent, Elsewhere, ForegroundJob, ForegroundProcess, identify_agent_in_job, is_shell};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use std::cell::RefCell;
use std::collections::BTreeMap;

const BUILT_IN: &str = include_str!("../defaults/programs.json");
include!(concat!(env!("OUT_DIR"), "/default_icons.rs"));

#[derive(Deserialize, Default, Clone)]
struct Table {
    #[serde(default)]
    shells: Vec<String>,
    #[serde(default)]
    interpreters: Vec<String>,
    #[serde(default)]
    programs: BTreeMap<String, Entry>,
}

#[derive(Deserialize, Serialize, Default, Clone)]
struct Entry {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    name: Option<String>,
    /// A path in the home folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    icon: Option<String>,
    /// A one-color glyph, drawn in `color` (or the text color); else a picture.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tint: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    tile: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    color: Option<String>,
    /// Other process names (or agents' 7501 app names) for this entry.
    #[serde(default, rename = "match", skip_serializing_if = "Vec::is_empty")]
    also: Vec<String>,
    /// How to start it, for an agent people can start from a menu (`knownAgents()`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    run: Vec<String>,
    /// The vendor's own command that installs it, for Settings → Agents.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    install: Option<Install>,
    /// Only in the person's table: without `run` it is no agent to them.
    #[serde(skip)]
    own: bool,
}

/// A line for a Unix shell and one for PowerShell; an agent may have only one.
#[derive(Deserialize, Serialize, Default, Clone)]
struct Install {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    unix: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    windows: Option<String>,
}

impl Install {
    /// `{ command, argv }`: the line people read, and how a new tab runs it.
    fn here(&self, windows: bool) -> Option<Value> {
        let command = if windows { &self.windows } else { &self.unix }.as_deref()?.trim();
        // The installer can fail in its own way, so this claims nothing about the result.
        let argv = if windows {
            let script = format!("Write-Host {}; {command}; Write-Host ''; Write-Host 'The installer has finished.'", powershell_quote(&format!("> {command}")));
            json!(["powershell.exe", "-NoLogo", "-ExecutionPolicy", "Bypass", "-Command", script])
        } else {
            json!(["/bin/sh", "-c", r#"printf '$ %s\n\n' "$1"; eval "$1"; printf '\nThe installer has finished.\n'"#, "install", command])
        };
        (!command.is_empty()).then(|| json!({ "command": command, "argv": argv }))
    }
}

/// What a new tab runs to install an agent with `command`.
#[cfg(test)]
pub(crate) fn install_argv(command: &str) -> Vec<String> {
    let install = Install { unix: Some(command.into()), windows: Some(command.into()) };
    serde_json::from_value(install.here(cfg!(windows)).unwrap()["argv"].clone()).unwrap()
}

impl Entry {
    fn over(&mut self, mine: Entry) {
        self.name = mine.name.or(self.name.take());
        self.icon = mine.icon.or(self.icon.take());
        self.tint = mine.tint.or(self.tint);
        self.tile = mine.tile.or(self.tile.take());
        self.color = mine.color.or(self.color.take());
        if !mine.also.is_empty() {
            self.also = mine.also;
        }
        if !mine.run.is_empty() {
            self.run = mine.run;
        }
        self.install = mine.install.or(self.install.take());
    }
}

/// The agents people pick most, first in menus; the rest follow by name.
const AGENTS_FIRST: &[&str] = &["claude", "codex", "pi", "opencode", "cursor", "copilot", "amp", "gemini", "grok"];

/// Every agent the table can start (entries with `run`), most picked first:
/// `{ key, name, icon, tint, tile, color, run, install? }`.
pub fn startable() -> Vec<Value> {
    TABLE.with(|t| {
        let t = t.borrow();
        let mut keys: Vec<&String> = t.programs.iter().filter(|(_, e)| !e.run.is_empty()).map(|(k, _)| k).collect();
        keys.sort_by_key(|k| (AGENTS_FIRST.iter().position(|f| f == k).unwrap_or(AGENTS_FIRST.len()), k.to_string()));
        keys.into_iter()
            .map(|k| {
                let e = &t.programs[k];
                let mut v = shown(k, e, None, false, true);
                v["run"] = json!(e.run);
                if let Some(install) = e.install.as_ref().and_then(|i| i.here(cfg!(windows) && crate::wsl::active().is_none())) {
                    v["install"] = install;
                }
                v
            })
            .collect()
    })
}

/// Which of `commands` this machine can start, asked of the shell agents start
/// in (so an app opened from the Dock finds what the person's terminal finds).
/// On another machine (`on`): its login/interactive shell, as remote agents start.
pub fn installed(commands: &[String], on: Option<&str>) -> Result<Vec<String>, String> {
    if commands.is_empty() {
        return Ok(Vec::new());
    }
    // Each found one as a marked line: an interactive shell may print its own
    // things (a prompt's escapes, a greeting) around the answer.
    let result = match on {
        Some(m) => {
            let argv = crate::remote_shell::check(commands);
            let result = match crate::mods::run_remote(m, &argv[0], &argv[1..], None) {
                Err(e) if e.contains("cannot start sh: program not found") => {
                    crate::mods::run_remote(m, "powershell.exe", &installed_powershell(commands), None)
                }
                r => r,
            };
            result.map(|(code, out, err)| (code, String::from_utf8_lossy(&out).into_owned(), String::from_utf8_lossy(&err).into_owned()))
        }
        None if cfg!(windows) && crate::wsl::active().is_none() => {
            // The core refreshes user/system PATH; the app may have inherited only the system PATH.
            let mut args = vec!["exec".into(), "--".into(), crate::window::shell()];
            args.extend(installed_powershell(commands));
            crate::mods::run_blocking(&crate::core_bin::path().to_string_lossy(), &args, None, std::time::Duration::from_secs(30))
        }
        None => return installed_here(&crate::window::shell(), commands),
    };
    installed_result(commands, result)
}

fn installed_here(shell: &str, commands: &[String]) -> Result<Vec<String>, String> {
    let limit = std::time::Duration::from_secs(30);
    let mode = if cfg!(target_os = "macos") || crate::wsl::active().is_some() { "-lic" } else { "-ic" };
    let line = installed_line(commands, base(shell) == "fish");
    installed_result(commands, crate::mods::run_blocking(shell, &[mode.into(), line], None, limit)).or_else(|err| {
        // A shell that can't run the check (nushell): sh searches the runtime PATH,
        // which is where agents for such shells start (`window::unix_agent_argv`).
        let sh = crate::mods::run_blocking("/bin/sh", &["-c".into(), installed_line(commands, false)], None, limit);
        installed_result(commands, sh).map_err(|_| err)
    })
}

fn installed_result(commands: &[String], result: Result<(i32, String, String), String>) -> Result<Vec<String>, String> {
    let (code, out, err) = result?;
    if code != 0 || !out.lines().any(|line| line == "apollo-check-complete") {
        return Err(format!("could not check installed agents (exit {code}): {}", err.trim()));
    }
    let found: std::collections::HashSet<&str> = out.split("apollo-has:").skip(1).filter_map(|s| s.split_whitespace().next()).collect();
    Ok(commands.iter().filter(|c| found.contains(c.as_str())).cloned().collect())
}

fn installed_powershell(commands: &[String]) -> Vec<String> {
    let list = commands.iter().map(|c| powershell_quote(c)).collect::<Vec<_>>().join(",");
    let script = format!(
        "[Console]::OutputEncoding = [System.Text.UTF8Encoding]::new($false); foreach($c in @({list})){{ if(Get-Command $c -ErrorAction SilentlyContinue){{ \"apollo-has:$c\" }} }}; \"apollo-check-complete\""
    );
    vec!["-NoLogo".into(), "-Command".into(), script]
}

/// Check in the shell itself for functions, but not aliases (`"$@"` cannot run them).
fn installed_line(commands: &[String], fish: bool) -> String {
    let checks = commands
        .iter()
        .map(|c| {
            let word = format!("'{}'", c.replace('\'', "'\\''"));
            let unalias = if fish { String::new() } else { format!("unalias -- {word} 2>/dev/null; ") };
            format!("{unalias}command -v {word} >/dev/null 2>&1 && printf 'apollo-has:%s\\n' {word};")
        })
        .collect::<Vec<_>>()
        .join(" ");
    format!("{checks} printf '\\napollo-check-complete\\n'")
}

thread_local! {
    static TABLE: RefCell<Table> = RefCell::new(serde_json::from_str(BUILT_IN).expect("defaults/programs.json"));
}

pub fn path() -> std::path::PathBuf {
    crate::mods::app_dir().join("programs.json")
}

/// Writes the shipped icons into the home folder.
pub fn install_icons() {
    let dir = crate::mods::app_dir().join("icons");
    let _ = std::fs::create_dir_all(&dir);
    for (name, bytes) in DEFAULT_ICONS {
        let file = dir.join(name);
        if std::fs::read(&file).ok().as_deref() != Some(*bytes) {
            let _ = crate::persist::write_atomic(&file, bytes);
        }
    }
}

/// Reads the person's table on top of the built-in one. Err: what's wrong with their file.
pub fn load() -> Result<(), String> {
    let mut table: Table = serde_json::from_str(BUILT_IN).expect("defaults/programs.json");
    let result = match std::fs::read_to_string(path()) {
        Err(_) => Ok(()),
        Ok(text) => match serde_json::from_str::<Table>(&text) {
            Err(e) => Err(format!("programs.json: {e}")),
            Ok(mine) => {
                table.shells.extend(mine.shells);
                table.interpreters.extend(mine.interpreters);
                for (key, entry) in mine.programs {
                    table.programs.entry(key).or_insert_with(|| Entry { own: true, ..Entry::default() }).over(entry);
                }
                Ok(())
            }
        },
    };
    TABLE.with(|t| *t.borrow_mut() = table);
    result
}

/// What the window has read, for work on another thread: each thread has a table of its own, which knows nothing of
/// the person's.
pub struct Rules(Table);

pub fn rules() -> Rules { TABLE.with(|t| Rules(t.borrow().clone())) }

impl Rules {
    /// Does this with them.
    pub fn with<T>(self, work: impl FnOnce() -> T) -> T {
        let before = TABLE.with(|t| t.replace(self.0));
        let done = work();
        TABLE.with(|t| t.replace(before));
        done
    }
}

/// How a terminal shows: from the agent's own report (`app`), else the
/// program it runs (`argv`). `{ key, name, icon, tint, tile, color, shell, agent }`.
pub fn of(app: Option<&str>, argv: &[String]) -> Value {
    TABLE.with(|t| resolve(&t.borrow(), app, argv))
}

/// How the app calls an agent ("Kiro finished"), from its 7501 `app`: the
/// name `of` shows for it (the person's `programs.json` included), else the `app`.
pub fn name(app: &str) -> String {
    TABLE.with(|t| find(&t.borrow(), app).map(|(key, e)| e.name.clone().unwrap_or_else(|| key.to_owned()))).unwrap_or_else(|| app.to_owned())
}

/// Whether the program in front (`argv` of the foreground process) is an agent: one that
/// `apollo-agents` finds there, or one of the person's or the app's own table that people start
/// (`run`). `bash --rcfile /tmp/claude` or `node server.js claude` never count.
pub fn runs_agent(argv: &[String]) -> bool {
    TABLE.with(|t| runs_agent_in(&t.borrow(), argv))
}

/// The agent that `apollo-agents` finds in this command, as both clients do. Not behind a shell: one
/// that was started for an agent stays when that has ended (PowerShell's `-NoExit`).
fn agent_in(argv: &[String]) -> Option<Agent> {
    let of_cmd = run_by_cmd(argv);
    let argv = of_cmd.as_ref().map_or(argv, std::slice::from_ref);
    let name = argv.first()?.rsplit(['/', '\\']).next().filter(|name| !is_shell(name))?.to_owned();
    let process = ForegroundProcess { pid: 1, name, argv0: argv.first().cloned(), argv: Some(argv.to_vec()), cmdline: None };
    identify_agent_in_job(&ForegroundJob { process_group_id: 1, processes: vec![process] }, &Elsewhere).map(|(agent, _)| agent)
}

/// What a `cmd` of Windows was started for, such as npm's `claude.cmd`: it ends with that. A path with
/// spaces comes in several words.
fn run_by_cmd(argv: &[String]) -> Option<String> {
    argv.first().filter(|program| base(program).eq_ignore_ascii_case("cmd"))?;
    let at = argv.iter().position(|word| ["/c", "/k"].iter().any(|flag| word.eq_ignore_ascii_case(flag))).filter(|at| argv[*at].eq_ignore_ascii_case("/c"))?;
    let line = argv[at + 1..].join(" ");
    let small = line.to_ascii_lowercase();
    let end = [".cmd", ".bat", ".exe"].iter().filter_map(|end| Some(small.find(end)? + end.len())).min().or_else(|| line.find(' ')).unwrap_or(line.len());
    Some(line[..end].to_owned())
}

/// Whether two words mean one kind of agent: the table's keys are not everywhere the words of
/// `apollo-agents`, which labels, documents and hooks have.
pub fn same_agent(one: &str, other: &str) -> bool {
    one == other || Agent::parse(one).is_some_and(|agent| Agent::parse(other) == Some(agent))
}

/// Which agent it is, so that what is kept for one isn't taken for another's: the key of one Apollo
/// knows, else the name it reports, else its program. None when that is only a shell or interpreter.
pub fn agent_kind(app: Option<&str>, argv: &[String]) -> Option<String> {
    TABLE.with(|t| agent_kind_in(&t.borrow(), app, argv))
}

/// Interpreters and wrappers that are no agent either. Not in `interpreters` of `programs.json`:
/// that decides how a row looks, too.
const RUNNERS: &[&str] = &[
    "ash", "mksh", "rbash", "busybox", "nodejs", "tsx", "ts-node", "npm", "pythonw", "pypy", "ipython", "py", "pipx", "poetry", "perl", "raku", "php",
    "lua", "luajit", "tclsh", "wish", "expect", "awk", "gawk", "osascript", "julia", "R", "Rscript", "java", "dotnet", "erl", "escript", "iex", "elixir", "ghci", "runghc", "ocaml", "groovy", "scala", "kotlin",
    "nohup", "doas", "setsid", "stdbuf", "caffeinate", "xargs",
];

/// Whether a program only runs others or scripts, in any version of it (`python3.12`, `zsh-5.9`).
fn only_runs(t: &Table, name: &str) -> bool {
    let digit = |c: char| c.is_ascii_digit();
    let plain = name.strip_suffix('t').filter(|n| n.ends_with(digit)).unwrap_or(name).trim_end_matches(|c| digit(c) || c == '.').trim_end_matches('-');
    t.shells.iter().chain(&t.interpreters).map(String::as_str).chain(RUNNERS.iter().copied()).any(|l| l.eq_ignore_ascii_case(name) || l.eq_ignore_ascii_case(plain))
}

fn agent_kind_in(t: &Table, app: Option<&str>, argv: &[String]) -> Option<String> {
    let known = |entry: Option<(&str, &Entry)>| entry.map(|(key, _)| key.to_owned()).filter(|key| !matches!(key.as_str(), "agent" | "program" | "shell"));
    let kind = |name: &str, entry| {
        if name.is_empty() || only_runs(t, name) { return None; }
        // `irb` is known as `ruby`, which is no agent either.
        let key = known(entry).unwrap_or_else(|| name.to_owned());
        (!only_runs(t, &key)).then_some(key)
    };
    let program = || match agent_in(argv) {
        Some(agent) => kind(agent.label(), find(t, agent.label())),
        None => argv.first().map(|a| base(a)).and_then(|name| kind(name, find(t, name))),
    };
    app.and_then(|app| kind(app, find(t, app))).or_else(program)
}

fn runs_agent_in(t: &Table, argv: &[String]) -> bool {
    let Some(name) = argv.first().map(|a| base(a)) else { return false };
    let any = |list: &[String]| list.iter().any(|l| l.eq_ignore_ascii_case(name));
    if any(&t.shells) { return agent_in(argv).is_some(); }
    if any(&t.interpreters) { return agent_in(argv).is_some(); }
    match find(t, name) {
        // The entry the display shows: a person's own one without `run` isn't an agent.
        Some((_, e)) if e.own || !e.run.is_empty() => !e.run.is_empty(),
        _ => agent_in(argv).is_some(),
    }
}

fn base(s: &str) -> &str {
    let s = s.rsplit(['/', '\\']).next().unwrap_or(s);
    let s = s.trim_start_matches('-');
    // Windows: `pwsh.exe` is `pwsh`.
    match s.len().checked_sub(4) {
        Some(i) if s.is_char_boundary(i) && s[i..].eq_ignore_ascii_case(".exe") => &s[..i],
        _ => s,
    }
}

/// PowerShell's single quotes, which include the curly ones.
const PS_QUOTES: [char; 5] = ['\'', '\u{2018}', '\u{2019}', '\u{201A}', '\u{201B}'];

/// `& 'prog' 'arg 1'`: a command for PowerShell's `-Command`, each word quoted.
pub fn powershell_line(cmd: &[String]) -> String {
    format!("& {}", cmd.iter().map(|w| powershell_quote(w)).collect::<Vec<_>>().join(" "))
}

/// PowerShell's `cd` never tells Windows, so core couldn't see the folder of a shell that stays after its agent
/// ended. Each prompt does, after the person's own ran, as core has it for the shells it starts itself
/// (`PROMPT_HOOK` in its windows_exec.rs).
const PROMPT_HOOK: &str = "$global:__apc_prompt = $function:prompt; function global:prompt { $p = & $global:__apc_prompt; \
     $l = $ExecutionContext.SessionState.Path.CurrentLocation; \
     if ($l.Provider.Name -eq 'FileSystem') { try { [Environment]::CurrentDirectory = $l.ProviderPath } catch {} }; $p }; ";

/// `powershell_line` for a shell that stays (`-NoExit`). The prompt first: Ctrl+C can end the rest.
pub fn powershell_stays(cmd: &[String]) -> String { format!("{PROMPT_HOOK}{}", powershell_line(cmd)) }

pub(crate) fn powershell_quote(word: &str) -> String {
    let mut s = String::from("'");
    for ch in word.chars() {
        if PS_QUOTES.contains(&ch) {
            s.push(ch);
        }
        s.push(ch);
    }
    s + "'"
}

/// The words back from `powershell_line` and `powershell_stays`.
fn powershell_words(line: &str) -> Option<Vec<String>> {
    let mut chars = line.strip_prefix(PROMPT_HOOK).unwrap_or(line).strip_prefix("& ")?.chars().peekable();
    let mut words = Vec::new();
    while let Some(c) = chars.next() {
        if c == ' ' {
            continue;
        }
        if !PS_QUOTES.contains(&c) {
            return None;
        }
        let mut w = String::new();
        while let Some(ch) = chars.next() {
            if PS_QUOTES.contains(&ch) {
                if chars.peek().is_some_and(|n| PS_QUOTES.contains(n)) {
                    w.push(chars.next().unwrap_or(ch));
                    continue;
                }
                break;
            }
            w.push(ch);
        }
        words.push(w);
    }
    Some(words)
}

fn find<'a>(t: &'a Table, name: &str) -> Option<(&'a str, &'a Entry)> {
    let lower = name.to_lowercase();
    let by_key = t.programs.iter().find(|(k, _)| k.as_str() == name || k.to_lowercase() == lower);
    let by_match = t.programs.iter().find(|(_, e)| e.also.iter().any(|a| a == name || a.to_lowercase() == lower));
    // An explicit key wins — including a person's own `programs.json` entry —
    // except the generic `agent` fallback, which yields to a `match` (Cursor's
    // CLI process is named `agent`).
    match (by_key, by_match) {
        (Some((k, _)), Some((mk, me))) if k.as_str() == "agent" => Some((mk.as_str(), me)),
        (Some((k, e)), _) => Some((k.as_str(), e)),
        (None, Some((k, e))) => Some((k.as_str(), e)),
        (None, None) => None,
    }
}

fn resolve(t: &Table, app: Option<&str>, argv: &[String]) -> Value {
    if let Some(app) = app.filter(|a| !a.is_empty()) {
        return match find(t, app) {
            Some((key, e)) => shown(key, e, None, false, true),
            None => shown("agent", t.programs.get("agent").unwrap_or(&Entry::default()), Some(app), false, true),
        };
    }
    // The app starts commands in the person's shell: `zsh -ic '"$@"; exec "$0" -i' zsh <cmd>...`,
    // or fish's `command $argv[2..]; exec $argv[1] -i`; on macOS both as login shells (`-lic`, `-li`).
    if argv.len() > 4
        && t.shells.iter().any(|s| s == base(&argv[0]))
        && argv[1].starts_with('-')
        && argv[1].ends_with('c')
        && (argv[2].contains("\"$@\"") || matches!(argv[2].as_str(), "command $argv[2..]; exec $argv[1] -i" | "command $argv[2..]; exec $argv[1] -li"))
    {
        return resolve(t, None, &argv[4..]);
    }
    // On Windows: `pwsh -NoExit -Command "& 'codex' ..."`.
    if argv.len() == 4
        && t.shells.iter().any(|s| s == base(&argv[0]))
        && argv[1] == "-NoExit"
        && argv[2] == "-Command"
        && let Some(words) = powershell_words(&argv[3])
    {
        return resolve(t, None, &words);
    }
    let Some(first) = argv.first().map(|a| base(a)) else {
        return shown("shell", t.programs.get("shell").unwrap_or(&Entry::default()), None, true, false);
    };
    // `node .../vite.js dev`, `npx vite`, `uv run pytest`: the program they run, when it's known.
    if t.interpreters.iter().any(|i| i == first) {
        if let Some((key, e)) = agent_in(argv).and_then(|agent| find(t, agent.label())) { return shown(key, e, None, false, false); }
        for arg in argv[1..].iter().filter(|a| !a.starts_with('-')) {
            // A script's name without its extension (`vite.js`), never a module path (`http.server`).
            let name = base(arg);
            let stem = [".js", ".mjs", ".cjs", ".ts", ".py", ".rb"].iter().find_map(|x| name.strip_suffix(x)).unwrap_or(name);
            if let Some((key, e)) = find(t, stem).filter(|(k, e)| !t.interpreters.iter().any(|i| i == k) && (e.own || Agent::parse(k).is_none())) {
                return shown(key, e, None, false, false);
            }
        }
    }
    if let Some((key, e)) = find(t, first).or_else(|| find(t, agent_in(argv)?.label())) {
        return shown(key, e, None, false, false);
    }
    if t.shells.iter().any(|s| s == first) {
        return shown("shell", t.programs.get("shell").unwrap_or(&Entry::default()), Some(first), true, false);
    }
    let mut e = t.programs.get("program").cloned().unwrap_or_default();
    e.tile = Some(hash_color(first).into());
    e.color = Some("#ffffff".into());
    shown("program", &e, Some(first), false, false)
}

fn shown(key: &str, e: &Entry, name: Option<&str>, shell: bool, agent: bool) -> Value {
    json!({
        "key": key,
        "name": name.map(str::to_owned).or_else(|| e.name.clone()).unwrap_or_else(|| key.to_owned()),
        "icon": e.icon,
        "tint": e.tint.unwrap_or(true),
        "tile": e.tile,
        "color": e.color,
        "shell": shell,
        "agent": agent,
    })
}

/// A color for a program nobody listed, the same every time.
fn hash_color(s: &str) -> &'static str {
    const PALETTE: [&str; 8] = ["#6d5bd0", "#2f80ed", "#0f9d8a", "#d9822b", "#c2417d", "#3a7d44", "#8a5a44", "#4e5d94"];
    let h = s.bytes().fold(2166136261u32, |h, b| (h ^ b as u32).wrapping_mul(16777619));
    PALETTE[(h % PALETTE.len() as u32) as usize]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn t() -> Table {
        serde_json::from_str(BUILT_IN).unwrap()
    }
    fn key(app: Option<&str>, argv: &[&str]) -> String {
        let argv: Vec<String> = argv.iter().map(|s| s.to_string()).collect();
        resolve(&t(), app, &argv)["key"].as_str().unwrap().to_owned()
    }

    /// A close that keeps agents asks on a thread of its own what is one.
    #[test]
    fn another_thread_knows_an_agent_of_the_persons_own_by_the_rules_of_the_window() {
        let record = serde_json::json!({"state":"live","foreground":{"pid":5,"argv":["my-own-agent"]}});
        let mut table = t();
        table.programs.insert("my-own-agent".into(), serde_json::from_value(serde_json::json!({"name":"Mine","run":["my-own-agent"]})).unwrap());
        table.programs.get_mut("my-own-agent").unwrap().own = true;
        let window = Rules(table).with(rules);
        let (here, there) = (record.clone(), record);
        assert!(std::thread::spawn(move || crate::window::is_surely_no_agent(&here)).join().unwrap());
        assert!(std::thread::spawn(move || {
            let asked = window.with(|| crate::window::is_surely_no_agent(&there));
            !asked && crate::window::is_surely_no_agent(&there)
        }).join().unwrap(), "and only there");
    }

    #[test]
    fn an_install_command_is_the_one_for_the_system() {
        let install = |windows| t().programs["codex"].install.as_ref().unwrap().here(windows).unwrap();
        assert_eq!(install(false)["command"], "curl -fsSL https://chatgpt.com/codex/install.sh | sh");
        assert_eq!(install(false)["argv"][4], install(false)["command"]);
        assert_eq!(install(true)["command"], "irm https://chatgpt.com/codex/install.ps1 | iex");
        assert_eq!(install(true)["argv"][0], "powershell.exe");
        assert!(t().programs["goose"].install.as_ref().unwrap().here(true).is_none(), "goose has no one-line install on Windows");
        for (key, e) in &t().programs {
            assert!(e.install.is_none() || !e.run.is_empty(), "{key} can be installed but not started");
            for line in e.install.iter().flat_map(|i| [&i.unix, &i.windows]).flatten() {
                assert!(!line.contains('"') && !line.contains("http://") && !line.contains("sudo"), "{key}: {line}");
            }
        }
        let mut claude = t().programs["claude"].clone();
        claude.over(serde_json::from_str(r#"{"install":{"unix":"brew install --cask claude-code"}}"#).unwrap());
        assert_eq!(claude.install.as_ref().unwrap().here(false).unwrap()["command"], "brew install --cask claude-code");
    }

    /// Both clients find the same agents, and each has its entry here with a name and an icon.
    #[test]
    fn every_agent_of_the_crate_is_one_here_and_a_script_with_its_name_is_not() {
        let t = t();
        for agent in Agent::ALL {
            let (name, program) = (agent.label(), agent.command(apollo_agents::Os::Linux));
            let (entry, _) = find(&t, name).unwrap_or_else(|| panic!("{name} has no entry"));
            assert!(same_agent(entry, name) && !same_agent(entry, "goose"), "{entry} {name}");
            for argv in [program.to_owned(), format!("/opt/bin/{program}")] {
                assert_eq!((key(None, &[&argv]), key(Some(name), &["zsh"])), (entry.to_owned(), entry.to_owned()));
                assert!(runs_agent_in(&t, &[argv.clone()]), "{name}");
                assert_eq!(agent_kind_in(&t, None, &[argv]).as_deref(), Some(entry));
            }
            assert_eq!(key(None, &["python3", &format!("{name}.py")]), "python", "{name}");
        }
        // What npm and others start.
        for (argv, entry) in [(["node", "/lib/node_modules/@qwen-code/qwen-code/dist/index.js"], "qwen"), (["node", "/usr/local/bin/codex"], "codex"), (["bun", "/home/me/.bun/bin/opencode"], "opencode")] {
            assert_eq!(key(None, &argv), entry);
            assert!(runs_agent_in(&t, &argv.map(String::from)));
        }
        // Another name for it changes nothing else.
        let mut mine = t;
        mine.programs.get_mut("kilo").unwrap().over(serde_json::from_str(r#"{"name":"My Kilo"}"#).unwrap());
        assert_eq!(resolve(&mine, None, &["kilo".into()])["name"], "My Kilo");
        assert!(runs_agent_in(&mine, &["kilo".into()]));
    }

    /// The agents list keeps a running agent whose status the core reset: only
    /// the program in front counts, by its own name.
    #[test]
    fn only_the_program_in_front_runs_an_agent() {
        let t = t();
        let runs = |t: &Table, argv: &[&str]| runs_agent_in(t, &argv.iter().map(|s| s.to_string()).collect::<Vec<_>>());
        assert!(runs(&t, &["claude", "--resume", "x"]));
        assert!(runs(&t, &["/opt/homebrew/bin/claude"]));
        assert!(runs(&t, &[r"C:\Users\me\.local\bin\Claude.Exe"]));
        assert!(runs(&t, &["codex"]));
        assert!(runs(&t, &["agent"]), "Cursor's CLI");
        // Never an argument, an option's value, or a launcher's script.
        for argv in [
            &["python3", "-m", "http.server", "--directory", "/tmp/claude"][..],
            &["python3", "serve.py", "claude"],
            &["bash", "--rcfile", "/tmp/claude", "-i"],
            &["node", "--require", "./claude.js", "server.js"],
            &["vim", "claude"],
            &["pwsh", "-NoExit", "-Command", "& 'claude'"],
            &["nvim", "x.rs"],
            &["zsh"],
            &[],
        ] {
            assert!(!runs(&t, argv), "{argv:?}");
        }
        // A person's own agent counts by the names it shows under (key, `match`),
        // and then the row shows that entry.
        let mut mine = t;
        mine.programs.insert("claude-alt".into(), Entry { name: Some("Claude (alt)".into()), run: vec!["my-claude-alt".into()], also: vec!["my-claude-alt".into()], ..Entry::default() });
        assert!(runs(&mine, &["/usr/local/bin/my-claude-alt"]));
        let shown = resolve(&mine, None, &["/usr/local/bin/my-claude-alt".to_string()]);
        assert_eq!((shown["key"].as_str(), shown["name"].as_str()), (Some("claude-alt"), Some("Claude (alt)")));
        // Without a `match`, the program isn't shown as that entry, so it isn't inferred either.
        mine.programs.insert("bare".into(), Entry { run: vec!["my-bare".into()], ..Entry::default() });
        assert!(!runs(&mine, &["my-bare"]));
        // A person's own entry without `run` wins over a built-in alias, as on display.
        mine.programs.insert("cursor-agent".into(), Entry { name: Some("My tool".into()), own: true, ..Entry::default() });
        assert!(!runs(&mine, &["cursor-agent"]));
    }

    #[test]
    fn powershell_words_survive_quotes() {
        let words: Vec<String> = ["pi", "it's \u{2019}fine\u{2019}", "", "a  b"].map(String::from).to_vec();
        let line = powershell_line(&words);
        assert_eq!(line, "& 'pi' 'it''s \u{2019}\u{2019}fine\u{2019}\u{2019}' '' 'a  b'");
        assert_eq!(powershell_words(&line), Some(words));
    }

    #[test]
    fn powershell_checks_keep_command_names_literal() {
        let argv = installed_powershell(&["claude".into(), "missing'command; $x".into(), "O’Brien".into()]);
        assert_eq!(argv[..2], ["-NoLogo", "-Command"]);
        assert!(argv[2].contains("@('claude','missing''command; $x','O’’Brien')"));
        assert!(argv[2].contains("[Console]::OutputEncoding"));
    }

    #[cfg(windows)]
    #[test]
    fn powershell_finds_installed_commands() {
        let commands = ["cmd.exe".into(), "apollo_missing_agent_440".into()];
        let result = crate::mods::run_blocking("powershell.exe", &installed_powershell(&commands), None, std::time::Duration::from_secs(30));
        assert_eq!(installed_result(&commands, result).unwrap(), ["cmd.exe"]);
    }

    #[test]
    fn agents_shells_tools_and_what_interpreters_run() {
        assert_eq!(key(Some("claude-code"), &["/bin/zsh"]), "claude");
        assert_eq!(key(Some("grok-build"), &["/bin/zsh"]), "grok");
        assert_eq!(key(Some("dsh-tui"), &["/bin/zsh"]), "dsh-tui");
        assert_eq!(key(None, &["dsh-tui"]), "dsh-tui");
        assert_eq!(key(Some("goose"), &["/bin/zsh"]), "goose");
        assert_eq!(key(None, &["goose"]), "goose");
        assert_eq!(key(None, &["agent"]), "cursor");
        assert_eq!(key(Some("agent"), &[]), "cursor");
        assert_eq!(key(Some("cursor-agent"), &[]), "cursor");
        assert_eq!(key(Some("newagent"), &[]), "agent");
        assert!(startable().iter().any(|a| a["key"] == "cursor" && a["run"] == json!(["agent"])));
        // A person's own key still beats a built-in `match` (python matches python3).
        let mut personal = t();
        personal.programs.insert(
            "python3".into(),
            Entry { name: Some("Project Python".into()), ..Entry::default() },
        );
        assert_eq!(resolve(&personal, None, &["python3".into()])["key"], "python3");
        assert_eq!(resolve(&personal, None, &["python3".into()])["name"], "Project Python");
        assert_eq!(key(None, &["/bin/zsh"]), "shell");
        assert_eq!(key(None, &["-zsh"]), "shell");
        assert_eq!(key(None, &["nvim", "x.rs"]), "nvim");
        assert_eq!(key(None, &["vi"]), "vim");
        assert_eq!(key(None, &["node", "/x/node_modules/.bin/vite", "dev"]), "vite");
        assert_eq!(key(None, &["npx", "vitest"]), "vitest");
        assert_eq!(key(None, &["node", "server.js"]), "node");
        assert_eq!(key(None, &["python3", "-m", "http.server", "8799"]), "python");
        assert_eq!(key(None, &["uv", "run", "pytest"]), "pytest");
        assert_eq!(key(None, &["mytool"]), "program");
        assert_eq!(key(None, &["/bin/zsh", "-ic", "\"$@\"; exec \"$0\" -i", "/bin/zsh", "vi", "x"]), "vim");
        assert_eq!(key(None, &["/usr/bin/fish", "-ic", "command $argv[2..]; exec $argv[1] -i", "/usr/bin/fish", "vi", "x"]), "vim");
        // macOS starts agents from a login shell (`-lic`, then `exec fish -li`).
        assert_eq!(key(None, &["/bin/zsh", "-lic", "\"$@\"; exec \"$0\" -li", "/bin/zsh", "cursor-agent"]), "cursor");
        assert_eq!(key(None, &["/opt/homebrew/bin/fish", "-lic", "command $argv[2..]; exec $argv[1] -li", "/opt/homebrew/bin/fish", "cursor-agent"]), "cursor");
        let line = powershell_line(&["codex".into(), "fix it".into()]);
        assert_eq!(key(None, &["pwsh.exe", "-NoExit", "-Command", &line]), "codex");
        let stays = powershell_stays(&["codex".into(), "fix it".into()]);
        assert!(stays.starts_with("$global:__apc_prompt = ") && stays.ends_with(&format!("; {line}")), "{stays}");
        assert_eq!(key(None, &["pwsh.exe", "-NoExit", "-Command", &stays]), "codex");
        assert_eq!(key(None, &[r"C:\Program Files\PowerShell\7\pwsh.exe", "-NoExit", "-Command", &line]), "codex");
        assert_eq!(key(None, &[r"C:\Program Files\PowerShell\7\pwsh.exe"]), "shell");
        assert_eq!(key(None, &[r"C:\Windows\powershell.exe"]), "shell");
    }

    #[cfg(unix)]
    #[test]
    fn installed_checks_functions_and_quoted_names_but_not_aliases() {
        let commands = ["issue57_function", "issue57_alias", "printf", "missing'command; false"].map(String::from);
        let line = installed_line(&commands, false);
        let out = std::process::Command::new("sh")
            .args(["-c", &format!("issue57_function() {{ :; }}; alias issue57_alias='printf alias'; {line}")])
            .output()
            .unwrap();
        assert!(out.status.success());
        assert_eq!(installed_result(&commands, Ok((0, String::from_utf8(out.stdout).unwrap(), String::new()))).unwrap(), ["issue57_function", "printf"]);
    }

    #[cfg(unix)]
    #[test]
    fn the_check_runs_in_the_persons_shell_and_falls_back_to_sh_only_when_it_cannot() {
        use std::os::unix::fs::PermissionsExt;
        let temp = if cfg!(target_os = "linux") { std::path::PathBuf::from("/var/tmp") } else { std::env::temp_dir() };
        let dir = temp.join(format!("apollo-other-shell-check-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("rc")).unwrap();
        let script = |name: &str, body: &str| {
            let path = dir.join(name);
            std::fs::write(&path, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
            path.to_string_lossy().into_owned()
        };
        // Only the person's shell can find it: its rc adds `rc` to PATH.
        script("rc/issue240-rc-agent", "");
        // A sh-compatible shell under a name nothing knows; and nushell, which rejects sh syntax.
        let posix = script("mksh-custom", &format!("PATH={}:$PATH exec /bin/sh \"$@\"", dir.join("rc").display()));
        let nu = script("nu", "echo \"Error: nu::parser::shell_outerr\" >&2\nexit 1");
        let commands = ["sh", "issue240-rc-agent", "issue240-missing-agent"].map(String::from);
        let (posix, nu) = (installed_here(&posix, &commands), installed_here(&nu, &commands));
        std::fs::remove_dir_all(&dir).unwrap();
        assert_eq!(posix.unwrap(), ["sh", "issue240-rc-agent"]);
        assert_eq!(nu.unwrap(), ["sh"]);
    }

    /// npm's agents are `.cmd` files on Windows. Core lists the `cmd` that runs one, with the words that
    /// Windows makes of its line: PowerShell writes `cmd /c ""C:\...\claude.cmd" --model opus"`.
    #[test]
    fn an_agent_that_npm_installed_on_windows_is_one() {
        const CMD: &str = r"C:\Windows\System32\cmd.exe";
        for (argv, agent) in [
            (&[CMD, "/c", r"C:\Users\me\AppData\Roaming\npm\claude.cmd --model opus"][..], "claude"),
            (&[CMD, "/c", r"C:\Users\Jane", r"Doe\AppData\Roaming\npm\claude.cmd"], "claude"),
            (&["cmd.exe", "/d", "/s", "/C", r"C:\npm\prefix\codex.CMD", "fix it"], "codex"),
            (&["cmd.exe", "/c", "claude"], "claude"),
        ] {
            let words: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
            assert!(runs_agent_in(&t(), &words), "{argv:?}");
            assert_eq!((agent_kind_in(&t(), None, &words).as_deref(), key(None, argv).as_str()), (Some(agent), agent), "{argv:?}");
        }
        // It stays when what it started has ended, or starts something else.
        for argv in [&[CMD][..], &["cmd.exe", "/k", "claude.cmd"], &["cmd.exe", "/c", r"C:\npm\prefix\vite.cmd claude"], &["cmd.exe", "/c", "echo", "claude"]] {
            let words: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
            assert!(!runs_agent_in(&t(), &words), "{argv:?}");
            assert_eq!(key(None, argv), "shell", "{argv:?}");
        }
    }

    #[test]
    fn installed_check_failures_are_not_missing_agents() {
        let commands = ["claude".into()];
        assert_eq!(installed_result(&commands, Ok((0, "\napollo-check-complete\n".into(), String::new()))).unwrap(), Vec::<String>::new());
        assert!(installed_result(&commands, Err("machine offline".into())).unwrap_err().contains("machine offline"));
        for (code, output) in [(1, "apollo-check-complete\n"), (0, ""), (0, "apollo-has:claude\n")] {
            assert!(installed_result(&commands, Ok((code, output.into(), "shell failed".into()))).is_err());
        }
    }

    #[test]
    fn every_entry_has_its_icon() {
        for (k, e) in t().programs {
            let icon = e.icon.unwrap_or_else(|| panic!("{k} has no icon"));
            let file = icon.strip_prefix("icons/").unwrap();
            let (_, svg) = DEFAULT_ICONS.iter().find(|(n, _)| *n == file).unwrap_or_else(|| panic!("{k}: {icon} not shipped"));
            // A picture keeps its own colors; a glyph takes the text color.
            let glyph = String::from_utf8_lossy(svg).contains("currentColor");
            assert!(!(glyph && e.tint == Some(false)), "{k} would be black in every theme");
            // One in a single color has to stand out from its tile (the Terminals layout).
            let svg = String::from_utf8_lossy(svg);
            let mut colors: Vec<&str> = svg.split("fill=\"#").skip(1).filter_map(|s| s.get(..6)).collect();
            colors.dedup();
            if let ([color], Some(tile), Some(false)) = (&colors[..], e.tile.as_deref(), e.tint) {
                let light = |hex: &str| {
                    let part = |i: usize| (f32::from(u8::from_str_radix(&hex[i..i + 2], 16).unwrap()) / 255.0).powf(2.2);
                    0.2126 * part(0) + 0.7152 * part(2) + 0.0722 * part(4) + 0.05
                };
                let (a, b) = (light(color), light(tile.trim_start_matches('#')));
                assert!(a.max(b) / a.min(b) >= 2.5, "{k}: {color} on {tile}");
            }
        }
    }

    #[test]
    fn an_agents_kind_never_stands_for_another_agent() {
        let kind = |app: Option<&str>, argv: &[&str]| super::agent_kind(app, &argv.iter().map(|a| a.to_string()).collect::<Vec<_>>());
        assert_eq!(kind(Some("claude-code"), &["node", "cli.js"]).as_deref(), Some("claude"), "the key, however it is reported");
        assert_eq!(kind(None, &["/opt/bin/claude", "--resume"]).as_deref(), Some("claude"));
        // Agents Apollo doesn't know share a look, never a kind.
        assert_eq!(kind(Some("nova"), &[]).as_deref(), Some("nova"));
        assert_eq!(kind(Some("node"), &["/usr/bin/nova"]).as_deref(), Some("nova"));
        assert_eq!(kind(None, &["/usr/bin/nova"]).as_deref(), Some("nova"));
        for unclear in [&["zsh"][..], &["-bash"], &["node", "nova.js"], &["python3"], &[]] {
            assert_eq!(kind(None, unclear), None, "{unclear:?}");
        }
        // Whatever runs scripts, in any version: two scripts are not one agent.
        for unclear in ["perl", "perl5.34", "/usr/bin/python3.12", "python3.13t", "Python3.exe", "node18", "zsh-5.9", "ruby3.3", "lua5.4", "php8.4", "tsx", "ts-node", "java", "osascript", "nohup",
            // Known by the name of what they are a part of.
            "jshell", "irb", "iex", "mix", "rails", "pip3", "erl", "ghci"] {
            assert_eq!((kind(None, &[unclear, "watch.x"]), kind(Some(base(unclear)), &[])), (None, None), "{unclear}");
        }
        // A number in an agent's own name is part of it.
        assert_eq!(kind(None, &["nova2"]).as_deref(), Some("nova2"));
    }
}
