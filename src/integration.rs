//! `apollo-app integration`: the hooks that tell core which conversation an agent has open, so that
//! it comes back in it. The same words as in Apollo TUI. What belongs into which file only
//! `apollo-agents` knows; here it is read and written, through the core of the machine that the agent
//! runs on, so this computer, WSL and other machines are the same.

use crate::{apc::{Core, error_kind}, logs};
use anyhow::{Context as _, Result, anyhow, bail};
use apollo_agents::{Agent, Os, hooks::{self, Files, Hook, HookState, Machine, Step}};
use base64::{Engine as _, engine::general_purpose::STANDARD};
use serde_json::json;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

const USAGE: &str = "\
usage: apollo-app integration install <agent> [--machine <name>]
       apollo-app integration uninstall <agent> [--machine <name>]
       apollo-app integration update [--machine <name>]
       apollo-app integration status [--outdated-only] [--machine <name>]";

#[derive(Debug, PartialEq)]
enum Verb { Install(Agent), Uninstall(Agent), Update, Status { outdated_only: bool } }

/// Any word for an agent; the hook's own name counts too.
fn agent(name: &str) -> Result<Agent> {
    let known = |agent: &Agent| hooks::name(*agent) == name || Agent::parse(name) == Some(*agent);
    hooks::AGENTS.into_iter().find(known).ok_or_else(|| {
        anyhow!("{name:?} has no hook; these have one: {}", hooks::AGENTS.map(hooks::name).join(", "))
    })
}

fn parse(args: &[String]) -> Result<(Verb, Option<String>)> {
    let (mut words, mut machine, mut outdated_only) = (Vec::new(), None, false);
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--machine" => machine = Some(args.next().context("--machine needs the name of a machine")?.clone()),
            "--outdated-only" => outdated_only = true,
            _ => words.push(arg.as_str()),
        }
    }
    let verb = match words[..] {
        ["install", name] => Verb::Install(agent(name)?),
        ["uninstall", name] => Verb::Uninstall(agent(name)?),
        ["update"] => Verb::Update,
        ["status"] => Verb::Status { outdated_only },
        _ => bail!("{USAGE}"),
    };
    if outdated_only && !matches!(verb, Verb::Status { .. }) { bail!("{USAGE}"); }
    Ok((verb, machine))
}

pub fn run(args: &[String]) -> i32 {
    if matches!(args.first().map(String::as_str), Some("-h" | "--help" | "help")) {
        println!("{USAGE}");
        return 0;
    }
    let (verb, machine) = match parse(args) {
        Ok(parsed) => parsed,
        Err(e) => {
            eprintln!("{e:#}");
            return 2;
        }
    };
    let done = crate::prepare_check().map_err(anyhow::Error::msg).and_then(|()| Core::connect()).and_then(|core| {
        // The same check as for the window.
        crate::apc::check(&core.hello).map_err(|_| anyhow!("this apollo-core doesn't fit {}: run apc update", crate::brand::NAME))?;
        There::new(core, machine.as_deref().map(crate::window::machines::plain))?.does(&verb)
    });
    match done {
        Ok(lines) => {
            for line in lines { println!("{line}"); }
            0
        }
        Err(e) => {
            eprintln!("apollo-app integration: {e:#}");
            1
        }
    }
}

/// At the start of the app, for this computer: see `There::renew`. Nothing waits for it.
#[cfg(not(test))]
pub fn renew(core: &Arc<Core>) {
    let core = core.clone();
    std::thread::spawn(move || match There::new(core, None).and_then(There::as_the_agents_see_it) {
        Ok(there) => drop(there.renew()),
        Err(e) => logs::debug!("cannot look after the hooks of agents: {}", logs::why(e.as_ref())),
    });
}

/// The version that a file of ours says at its start; none when it isn't ours or doesn't say one.
fn version_of_ours(bytes: &[u8]) -> Option<u32> {
    let text = String::from_utf8_lossy(bytes);
    let says = |what: &str| text.lines().take(10).find_map(|line| line.trim().trim_start_matches(['/', '#']).trim().strip_prefix(what).map(|rest| rest.trim().to_owned()));
    says("APOLLO_INTEGRATION_ID=")?;
    says("APOLLO_INTEGRATION_VERSION=")?.parse().ok()
}

#[cfg(test)]
pub(crate) fn does(core: &Arc<Core>, words: &[&str], on: Option<&str>) -> Result<Vec<String>> {
    let (verb, _) = parse(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>())?;
    There::new(core.clone(), on.map(str::to_owned))?.does(&verb)
}

#[cfg(test)]
pub(crate) fn write(core: &Arc<Core>, path: &std::path::Path, text: &str, only: serde_json::Value, on: Option<&str>) -> Result<()> {
    There::new(core.clone(), on.map(str::to_owned))?.write(path.to_str().unwrap(), text.as_bytes(), only)
}

/// Somebody else wrote this file since the plan was made.
#[derive(Debug)]
struct Changed(String);

impl std::fmt::Display for Changed {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result { write!(f, "{} was changed meanwhile: try again", self.0) }
}

impl std::error::Error for Changed {}

/// Those of the variables that a shell wrote which move the folder of an agent.
fn known(out: &str) -> BTreeMap<String, String> {
    let lines = crate::remote_shell::written(out).lines().filter_map(|line| line.trim_end_matches('\r').split_once('='));
    lines.filter(|(name, _)| hooks::VARIABLES.contains(name)).map(|(name, value)| (name.to_owned(), value.to_owned())).collect()
}

/// A machine, and its files through its core.
struct There { core: Arc<Core>, on: Option<String>, machine: Machine }

impl There {
    fn new(core: Arc<Core>, on: Option<String>) -> Result<There> {
        let facts = match &on {
            None => core.hello["facts"].clone(),
            Some(name) => {
                let list = core.call("machine.list", json!({}))?;
                let machine = list["machines"].as_array().into_iter().flatten().find(|m| m["name"] == name.as_str());
                machine.with_context(|| format!("no machine {name:?}: see apc machine ls"))?["facts"].clone()
            }
        };
        let home = facts["home"].as_str().context("its home folder isn't known yet: connect to the machine first")?.to_owned();
        let mut there = There { core, on, machine: Machine { os: facts["os"].as_str().map_or(Os::HERE, Os::read), home, env: BTreeMap::new() } };
        there.machine.env = there.variables()?;
        Ok(there)
    }

    /// Those that move the folder of an agent, as its programs have them. Here that is this shell;
    /// elsewhere the person's shell there is asked, since core may have none of them.
    fn variables(&self) -> Result<BTreeMap<String, String>> {
        if self.on.is_none() && crate::wsl::active().is_none() {
            return Ok(hooks::VARIABLES.iter().filter_map(|name| Some(((*name).to_owned(), std::env::var(name).ok()?))).collect());
        }
        let all = if self.machine.os == Os::Windows { self.exec(["cmd", "/c", "set"].map(str::to_owned).into())? } else { self.shell("env")? };
        Ok(known(&all.1))
    }

    /// An app that was started from the Dock or a menu has not the variables of the person's shell, which move the folder of
    /// an agent. Without them nobody knows where its hook is. Windows gives them to every program.
    fn as_the_agents_see_it(mut self) -> Result<There> {
        if self.machine.os == Os::Windows { return Ok(self); }
        let (code, out, _) = self.shell("env")?;
        if code != Some(0) || !out.contains("HOME=") { bail!("the shell of the person doesn't say its variables"); }
        self.machine.env = known(&out);
        Ok(self)
    }

    /// Its exit code, and what it wrote and said was wrong.
    fn exec(&self, argv: Vec<String>) -> Result<(Option<i64>, String, String)> { self.exec_with(argv, json!({})) }

    /// The same for a line in the person's shell.
    fn shell(&self, line: &str) -> Result<(Option<i64>, String, String)> { self.exec_with(crate::remote_shell::background(), json!({(crate::remote_shell::LINE): line})) }

    fn exec_with(&self, argv: Vec<String>, mut env: serde_json::Value) -> Result<(Option<i64>, String, String)> {
        // `cmd` looks for a program in the folder it runs in first, unless this says no.
        if self.machine.os == Os::Windows { env["NoDefaultCurrentDirectoryInExePath"] = "1".into(); }
        let answer = self.core.call_timeout("machine.exec", json!({"argv": argv, "on": self.on, "env": env, "timeout": 30}), Duration::from_secs(70))?;
        let text = |name: &str| STANDARD.decode(answer[name].as_str().unwrap_or_default()).map(|bytes| String::from_utf8_lossy(&bytes).into_owned()).unwrap_or_default();
        Ok((answer["code"].as_i64(), text("stdout"), text("stderr")))
    }

    fn does(&self, verb: &Verb) -> Result<Vec<String>> {
        match verb {
            Verb::Install(agent) => self.install(*agent),
            Verb::Uninstall(agent) => self.follow(|| hooks::remove(*agent, &self.machine, self)),
            Verb::Update => {
                let mut lines = Vec::new();
                for (agent, _) in self.states()?.into_iter().filter(|(_, hook)| hook.state == HookState::Outdated) { lines.extend(self.install(agent)?); }
                if lines.is_empty() { lines.push("every installed hook is current".into()); }
                Ok(lines)
            }
            Verb::Status { outdated_only } => {
                let states = self.states()?.into_iter().filter(|(_, hook)| !outdated_only || hook.state == HookState::Outdated);
                Ok(states.map(|(agent, hook)| format!("{}: {} ({})", hooks::name(agent), describe(&hook), hook.path)).collect())
            }
        }
    }

    /// Every agent at once: each needs a few trips to its machine.
    fn states(&self) -> Result<Vec<(Agent, Hook)>> {
        std::thread::scope(|scope| {
            let asked = hooks::AGENTS.map(|agent| (agent, scope.spawn(move || hooks::check(agent, &self.machine, self))));
            asked.into_iter().filter_map(|(agent, asked)| match asked.join().expect("no check panics") {
                Ok(hook) => Some(Ok((agent, hook?))),
                Err(e) => Some(Err(anyhow!("{}: {e}", hooks::name(agent)))),
            }).collect()
        })
    }

    /// Writes the hooks again that an older Apollo wrote here, and says which. Only when that is all there is to do: a
    /// change in the person's settings, a file that is not ours, and a hook that is newer or only partly there wait for
    /// `update`. One agent with something wrong is no reason for the others to wait.
    fn renew(&self) -> Vec<Agent> {
        let renewed = |agent: &Agent| match self.renew_one(*agent) {
            Ok(done) => done,
            Err(e) => {
                logs::debug!("the older hook of {} stays: {}", hooks::name(*agent), logs::why(e.as_ref()));
                false
            }
        };
        hooks::AGENTS.into_iter().filter(renewed).collect()
    }

    fn renew_one(&self, agent: Agent) -> Result<bool> {
        let Some(hook) = hooks::check(agent, &self.machine, self).map_err(anyhow::Error::msg)? else { return Ok(false) };
        if hook.state != HookState::Outdated || hook.installed.is_none_or(|installed| installed >= hook.expected) { return Ok(false); }
        let plan = hooks::install(agent, &self.machine, self).map_err(anyhow::Error::msg)?;
        // By what the plan was made from: it is only written over that. A newer Apollo can have been here since the check.
        let older = |step: &Step| matches!(step, Step::Put { before: Some(before), bytes, .. } if before == bytes || version_of_ours(before).is_some_and(|version| version < hook.expected));
        // Another window can have been quicker.
        let new = plan.steps.iter().any(|step| matches!(step, Step::Put { before: Some(before), bytes, .. } if before != bytes));
        if !new || !plan.steps.iter().all(older) || !plan.trouble.is_empty() { return Ok(false); }
        self.carry_out(plan)?;
        logs::info!("the hook of {} is written again: it was of an older version", hooks::name(agent));
        Ok(true)
    }

    fn install(&self, agent: Agent) -> Result<Vec<String>> {
        let warning = match hooks::needed_version(agent) {
            None => None,
            Some(needed) => {
                let answer = if self.machine.os == Os::Windows {
                    self.exec(["cmd", "/c"].into_iter().chain(needed.argv.iter().copied()).map(str::to_owned).collect())
                } else {
                    self.shell(&needed.argv.join(" "))
                };
                let answer = answer.ok().filter(|(code, ..)| *code == Some(0));
                needed.check(answer.as_ref().map(|(_, out, _)| crate::remote_shell::written(out))).map_err(anyhow::Error::msg)?
            }
        };
        let mut lines = self.follow(|| hooks::install(agent, &self.machine, self))?;
        lines.extend(warning);
        Ok(lines)
    }

    /// The file of a step that takes something away still has what the plan was made from. One that is
    /// gone needs no removing.
    fn is_as_before(&self, step: &Step) -> Result<()> {
        let (path, is) = match step {
            Step::Put { path, before, .. } | Step::Change { path, before, .. } => (path, self.read(path).map(|now| now == *before)),
            Step::Remove { path, before } => (path, self.read(path).map(|now| now.is_none_or(|now| now == *before))),
            _ => return Ok(()),
        };
        if !is.map_err(anyhow::Error::msg)? { return Err(Changed(path.to_owned()).into()); }
        Ok(())
    }

    /// Makes a plan and does it, and starts again with what is there when somebody else changed a file meanwhile.
    fn follow(&self, plan: impl Fn() -> Result<hooks::Plan, String>) -> Result<Vec<String>> {
        let once = || self.carry_out(plan().map_err(anyhow::Error::msg)?);
        for _ in 0..2 {
            match once() {
                Err(e) if e.is::<Changed>() => {}
                done => return done,
            }
        }
        once()
    }

    /// Does what the plan says. Nothing is written when a file of the person has something else by then.
    fn carry_out(&self, plan: hooks::Plan) -> Result<Vec<String>> {
        for step in &plan.steps { self.is_as_before(step)?; }
        // Core compares and writes in one go: a change that the person makes meanwhile is never lost.
        let only = |before: &Option<Vec<u8>>| match before {
            Some(old) => json!({"replaces": STANDARD.encode(old)}),
            None => json!({"create": true}),
        };
        for step in &plan.steps {
            match step {
                Step::Put { path, before, bytes, program } => {
                    self.write(path, bytes, only(before))?;
                    // Agents start it with its interpreter, so it works without.
                    if *program && self.machine.os != Os::Windows { let _ = self.exec(vec!["chmod".into(), "755".into(), path.clone()]); }
                }
                Step::Change { path, before, after } => self.write(path, after, only(before))?,
                Step::Remove { path, .. } => {
                    self.is_as_before(step)?;
                    self.remove(path)?;
                }
                // Somebody may have put something there: then it stays.
                Step::RemoveFolder { path } => drop(self.exec(match self.machine.os {
                    Os::Windows => vec!["cmd".into(), "/c".into(), "rmdir".into(), path.clone()],
                    _ => vec!["rmdir".into(), path.clone()],
                })?),
            }
        }
        if !plan.trouble.is_empty() { bail!("{}", plan.trouble.join("; ")); }
        Ok(plan.say)
    }

    /// `only`: what has to be there, in core's words.
    fn write(&self, path: &str, bytes: &[u8], only: serde_json::Value) -> Result<()> {
        let mut write = json!({"path": path, "data": STANDARD.encode(bytes), "on": self.on});
        for (name, value) in only.as_object().into_iter().flatten() { write[name] = value.clone(); }
        match self.core.call_timeout("file.write", write, Duration::from_secs(40)) {
            Err(e) if error_kind(&e) == Some("conflict") => Err(Changed(path.to_owned()).into()),
            done => done.with_context(|| format!("cannot write {path}")).map(drop),
        }
    }

    /// Core has no call for it.
    fn remove(&self, path: &str) -> Result<()> {
        let argv = match self.machine.os {
            Os::Windows => vec!["powershell".into(), "-NoProfile".into(), "-Command".into(), format!("Remove-Item -Force -ErrorAction Stop -LiteralPath {}", crate::programs::powershell_quote(path))],
            _ => vec!["rm".into(), "-f".into(), path.to_owned()],
        };
        let (code, _, why) = self.exec(argv)?;
        if code != Some(0) && self.read(path) != Ok(None) { bail!("cannot remove {path}: {}", why.trim()); }
        Ok(())
    }
}

impl Files for There {
    fn read(&self, path: &str) -> Result<Option<Vec<u8>>, String> {
        match self.core.call("file.read", json!({"path": path, "on": self.on})) {
            Ok(file) => Ok(Some(file["text"].as_str().unwrap_or_default().into())),
            Err(e) if error_kind(&e) == Some("not_found") => Ok(None),
            Err(e) => Err(format!("cannot read {path}: {e:#}")),
        }
    }

    fn is_folder(&self, path: &str) -> Result<bool, String> {
        let stat = self.core.call("file.stat", json!({"path": path, "on": self.on})).map_err(|e| format!("cannot look at {path}: {e:#}"))?;
        Ok(stat["kind"] == "folder" || stat["to_kind"] == "folder")
    }
}

fn describe(hook: &Hook) -> String {
    let version = hook.installed.map_or("legacy".to_owned(), |version| format!("v{version}"));
    match hook.state {
        HookState::NotInstalled => "not installed".into(),
        HookState::Current => format!("current ({version})"),
        HookState::Outdated if hook.installed.is_some_and(|installed| installed >= hook.expected) => format!("needs repair ({version})"),
        HookState::Outdated => format!("outdated ({version} < v{})", hook.expected),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn words(line: &str) -> Vec<String> { line.split_whitespace().map(str::to_owned).collect() }

    #[test]
    fn the_words_are_those_of_apollo_tui() {
        for (line, expected) in [
            ("install claude", (Verb::Install(Agent::Claude), None)),
            ("install antigravity-cli --machine box", (Verb::Install(Agent::Antigravity), Some("box"))),
            ("uninstall qoder", (Verb::Uninstall(Agent::Qodercli), None)),
            ("--machine box update", (Verb::Update, Some("box"))),
            ("status --outdated-only", (Verb::Status { outdated_only: true }, None)),
        ] {
            assert_eq!(parse(&words(line)).unwrap(), (expected.0, expected.1.map(str::to_owned)), "{line}");
        }
        for wrong in ["", "install", "install gemini", "install vim", "status claude", "update --outdated-only", "status --machine", "remove claude"] {
            assert!(parse(&words(wrong)).is_err(), "{wrong}");
        }
    }

    /// git on Windows may check them out with one, and then `sh` can't run them.
    #[test]
    fn no_installed_hook_has_a_carriage_return() {
        struct Empty;
        impl Files for Empty {
            fn read(&self, _: &str) -> Result<Option<Vec<u8>>, String> { Ok(None) }
            fn is_folder(&self, _: &str) -> Result<bool, String> { Ok(true) }
        }
        for (os, home) in [(Os::Macos, "/home/me"), (Os::Linux, "/home/me"), (Os::Windows, r"C:\Users\me")] {
            for agent in hooks::AGENTS {
                let plan = hooks::install(agent, &Machine { os, home: home.into(), env: BTreeMap::new() }, &Empty).unwrap();
                let files: Vec<_> = plan.steps.iter().filter_map(|step| match step {
                    Step::Put { path, bytes, .. } | Step::Change { path, after: bytes, .. } => Some((path, bytes)),
                    _ => None,
                }).collect();
                assert!(!files.is_empty());
                for (path, bytes) in files { assert!(!bytes.contains(&b'\r'), "{agent:?} {os:?}: {path}"); }
            }
        }
    }

    /// Core's calls about files, on a folder of the test.
    #[cfg(unix)]
    fn core(home: &std::path::Path) -> Arc<Core> {
        let machines = json!({"machines": [{"name": "box", "facts": {"os": std::env::consts::OS, "home": home}}, {"name": "new", "facts": null}]});
        crate::apc::stand_in(json!({}), move |method, params, _| {
            assert!(method == "machine.list" || params["on"] == "box", "{method} {params}");
            let path = std::path::Path::new(params["path"].as_str().unwrap_or_default());
            Ok(match method {
                "machine.list" => machines.clone(),
                "file.read" => {
                    let text = std::fs::read_to_string(path).map_err(|_| json!({"message": "no", "data": {"kind": "not_found"}}))?;
                    // What somebody writes right after that.
                    let _ = std::fs::rename(path.with_extension("next"), path);
                    json!({"text": text})
                }
                "file.stat" => json!({"exists": path.exists(), "kind": if path.is_dir() { "folder" } else { "file" }}),
                "file.write" => {
                    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                    let bytes = |name: &str| params[name].as_str().map(|text| STANDARD.decode(text).unwrap());
                    let (create, replaces) = (params["create"] == true, bytes("replaces"));
                    // Somebody else is quicker, as often as this file says.
                    let quicker = path.with_file_name("quicker");
                    if (create || replaces.is_some()) && let Ok(times) = std::fs::read_to_string(&quicker) {
                        let times: usize = times.parse().unwrap();
                        if times > 1 { std::fs::write(&quicker, (times - 1).to_string()).unwrap(); } else { std::fs::remove_file(&quicker).unwrap(); }
                        std::fs::write(path, format!("{{\"theirs\": {times}}}")).unwrap();
                    }
                    if create && path.exists() || replaces.is_some() && std::fs::read(path).ok() != replaces {
                        return Err(json!({"message": "not as expected", "data": {"kind": "conflict"}}));
                    }
                    std::fs::write(path, bytes("data").unwrap()).unwrap();
                    json!({})
                }
                "machine.exec" => {
                    let argv: Vec<String> = serde_json::from_value(params["argv"].clone()).unwrap();
                    assert_eq!(params["env"]["NoDefaultCurrentDirectoryInExePath"] == "1", cfg!(windows));
                    let env: BTreeMap<String, String> = serde_json::from_value(params["env"].clone()).unwrap();
                    let done = std::process::Command::new(&argv[0]).args(&argv[1..]).envs(env).env("SHELL", "/bin/sh").env_remove("CLAUDE_CONFIG_DIR").env_remove("CODEX_HOME").env_remove("XDG_CONFIG_HOME").output().unwrap();
                    json!({"code": done.status.code(), "stdout": STANDARD.encode(done.stdout), "stderr": STANDARD.encode(done.stderr)})
                }
                other => panic!("{other}"),
            })
        })
    }

    #[cfg(unix)]
    fn tree(folder: &std::path::Path) -> BTreeMap<std::path::PathBuf, String> {
        let mut all = BTreeMap::new();
        for entry in std::fs::read_dir(folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() { all.extend(tree(&path)); } else { all.insert(path.clone(), std::fs::read_to_string(&path).unwrap()); }
        }
        all
    }

    /// At the start, once: an older hook that Apollo wrote is written again, and nothing else is touched.
    #[cfg(unix)]
    #[test]
    fn an_older_hook_of_ours_is_renewed_and_nothing_else() {
        let home = crate::test_tmp().join(format!("apollo-integration-renew-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for folder in [".claude", ".codex", ".copilot"] { std::fs::create_dir_all(home.join(folder)).unwrap(); }
        let there = There::new(core(&home), Some("box".into())).unwrap();
        // None is installed by it.
        let before = tree(&home);
        assert_eq!((there.renew(), tree(&home) == before), (vec![], true));
        there.does(&Verb::Install(Agent::Claude)).unwrap();
        let (hook, settings) = (home.join(".claude/hooks/apollo-agent-state.sh"), home.join(".claude/settings.json"));
        let (now, whole) = (std::fs::read_to_string(&hook).unwrap(), tree(&home));
        let version: u32 = now.split("APOLLO_INTEGRATION_VERSION=").nth(1).unwrap().lines().next().unwrap().parse().unwrap();
        let says = |v: u32| now.replace(&format!("APOLLO_INTEGRATION_VERSION={version}"), &format!("APOLLO_INTEGRATION_VERSION={v}"));
        assert_eq!(there.renew(), [], "it is current");
        std::fs::write(&hook, says(version - 1)).unwrap();
        assert_eq!(there.renew(), [Agent::Claude]);
        assert!(tree(&home) == whole);
        // Something wrong with one agent is no reason for another one to wait.
        there.does(&Verb::Install(Agent::Codex)).unwrap();
        let codex = home.join(".codex/apollo-agent-state.sh");
        let of_codex = std::fs::read_to_string(&codex).unwrap();
        let older = |text: &str| { let v: u32 = text.split("APOLLO_INTEGRATION_VERSION=").nth(1).unwrap().lines().next().unwrap().parse().unwrap(); text.replace(&format!("VERSION={v}"), &format!("VERSION={}", v - 1)) };
        std::fs::write(&codex, older(&of_codex)).unwrap();
        std::fs::write(&hook, says(version - 1)).unwrap();
        let good = std::fs::read_to_string(&settings).unwrap();
        std::fs::write(&settings, "{ not json").unwrap();
        assert_eq!(there.renew(), [Agent::Codex]);
        assert_eq!((std::fs::read_to_string(&codex).unwrap() == of_codex, std::fs::read_to_string(&hook).unwrap() == says(version - 1)), (true, true));
        std::fs::write(&settings, good).unwrap();
        // A newer Apollo wrote it between the look and the plan.
        std::fs::write(hook.with_extension("next"), says(version + 1)).unwrap();
        assert_eq!((there.renew(), std::fs::read_to_string(&hook).unwrap() == says(version + 1)), (vec![], true));
        // A newer one, one without a version, one that is not ours, and one that needs a change in the person's settings stay.
        let own = std::fs::read_to_string(&settings).unwrap();
        for (text, set) in [(says(version + 1), &own), (now.replace("APOLLO_INTEGRATION_VERSION", "VERSION"), &own), (format!("echo mine\n# APOLLO_INTEGRATION_VERSION={}\n", version - 1), &own), (says(version - 1), &"{}".to_owned())] {
            std::fs::write(&hook, &text).unwrap();
            std::fs::write(&settings, set).unwrap();
            let before = tree(&home);
            assert_eq!((there.renew(), tree(&home) == before), (vec![], true), "{}", &text[..text.len().min(300)]);
        }
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// The folder that the person's shell says, whatever the app was started with, and no guess when it says nothing.
    #[cfg(unix)]
    #[test]
    fn renewing_asks_the_shell_where_an_agent_has_its_folder() {
        let home = crate::test_tmp().join(format!("apollo-integration-shell-{}", std::process::id()));
        std::fs::create_dir_all(&home).unwrap();
        let there = |path: &str| { let mut there = There::new(core(&home), Some("box".into())).unwrap(); there.machine.env.insert("CODEX_HOME".into(), path.into()); there };
        assert_eq!(there("/old").as_the_agents_see_it().unwrap().machine.env.get("CODEX_HOME"), None);
        assert_eq!(known("CLAUDE_CONFIG_DIR=/mine\nOTHER=1\n").get("CLAUDE_CONFIG_DIR").map(String::as_str), Some("/mine"));
        assert_eq!((version_of_ours(b"#!/bin/sh\n# APOLLO_INTEGRATION_ID=claude\n# APOLLO_INTEGRATION_VERSION=15\n"), version_of_ours(b"# APOLLO_INTEGRATION_VERSION=15\n")), (Some(15), None));
        std::fs::remove_dir_all(&home).unwrap();
    }

    /// Its plan must see each file once.
    #[cfg(unix)]
    #[test]
    fn what_a_person_saves_while_the_plan_is_made_stays() {
        let home = crate::test_tmp().join(format!("apollo-integration-plan-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join(".claude")).unwrap();
        let settings = home.join(".claude/settings.json");
        let there = There::new(core(&home), Some("box".into())).unwrap();
        for verb in [Verb::Install(Agent::Claude), Verb::Uninstall(Agent::Claude)] {
            if !settings.exists() { std::fs::write(&settings, "{\"theme\": \"dark\"}").unwrap(); }
            let saved = std::fs::read_to_string(&settings).unwrap().replace("dark", "light");
            std::fs::write(settings.with_extension("next"), saved).unwrap();
            there.does(&verb).unwrap();
            let now = std::fs::read_to_string(&settings).unwrap();
            assert!(now.contains("light") && now.contains("apollo-agent-state") == (verb == Verb::Install(Agent::Claude)), "{verb:?}: {now}");
            std::fs::write(&settings, now.replace("light", "dark")).unwrap();
        }
        // A person has a file of the hook's name by the time that it goes.
        there.does(&Verb::Install(Agent::Claude)).unwrap();
        let hook = home.join(".claude/hooks/apollo-agent-state.sh");
        std::fs::write(hook.with_extension("next"), "echo mine").unwrap();
        there.does(&Verb::Uninstall(Agent::Claude)).unwrap();
        assert_eq!(std::fs::read_to_string(&hook).unwrap(), "echo mine");
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_hook_goes_in_and_out_and_a_persons_settings_stay() {
        use std::os::unix::fs::PermissionsExt;
        let home = crate::test_tmp().join(format!("apollo-integration-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        for folder in [".claude", ".codex", ".qwen"] { std::fs::create_dir_all(home.join(folder)).unwrap(); }
        std::fs::write(home.join(".claude/settings.json"), "{\n  \"theme\" : \"dark\",\n  \"hooks\": {\"Stop\": [ {\"hooks\": []} ]}\n}\n").unwrap();
        std::fs::write(home.join(".qwen/settings.json"), "{ \"model\": 1 }\n").unwrap();
        let before = tree(&home);
        let there = There::new(core(&home), Some("box".into())).unwrap();
        let state = |name: &str| there.does(&Verb::Status { outdated_only: false }).unwrap().into_iter().find(|line| line.starts_with(&format!("{name}:"))).unwrap();
        assert!(state("claude").contains("not installed"));
        for agent in [Agent::Claude, Agent::Qwen] { assert!(there.does(&Verb::Install(agent)).unwrap()[0].contains("installed")); }
        let hook = home.join(".claude/hooks/apollo-agent-state.sh");
        assert_eq!(std::fs::metadata(&hook).unwrap().permissions().mode() & 0o777, 0o755);
        assert!(tree(&home)[&home.join(".claude/settings.json")].contains("\"theme\" : \"dark\","));
        assert!(state("claude").contains("claude: current (v"));
        // An older one is replaced, and no other is touched.
        let text = std::fs::read_to_string(&hook).unwrap();
        let version = text.lines().find(|line| line.contains("APOLLO_INTEGRATION_VERSION")).unwrap();
        std::fs::write(&hook, text.replace(version, "# APOLLO_INTEGRATION_VERSION=1")).unwrap();
        assert_eq!(there.does(&Verb::Status { outdated_only: true }).unwrap().len(), 1);
        assert!(there.does(&Verb::Update).unwrap()[0].contains("claude"));
        assert_eq!(there.does(&Verb::Update).unwrap(), ["every installed hook is current"]);
        // The hook is there, and nothing starts it: a write failed, or somebody took the entry out.
        std::fs::write(home.join(".claude/settings.json"), &before[&home.join(".claude/settings.json")]).unwrap();
        assert!(state("claude").contains("claude: needs repair (v"), "{}", state("claude"));
        assert!(there.does(&Verb::Update).unwrap()[0].contains("claude"));
        assert!(state("claude").contains("claude: current (v") && tree(&home)[&home.join(".claude/settings.json")].contains("apollo-agent-state"));
        for agent in [Agent::Claude, Agent::Qwen] { there.does(&Verb::Uninstall(agent)).unwrap(); }
        let after = tree(&home);
        assert_eq!(after, before);
        assert!(!home.join(".claude/hooks").exists(), "no folder is left");

        // What somebody wrote since the plan was made stays.
        let plan = hooks::install(Agent::Claude, &there.machine, &there).unwrap();
        std::fs::write(home.join(".claude/settings.json"), "{\"new\": 1}").unwrap();
        let now = tree(&home);
        assert!(there.carry_out(plan).unwrap_err().to_string().contains("changed meanwhile"));
        assert_eq!(tree(&home), now);
        // Written between the look and the write: it goes into the newer text, or says so in the end.
        // Also when there was no file.
        let quicker = home.join(".claude/quicker");
        for before in [Some("{\"new\": 1}"), None] {
            match before {
                Some(text) => std::fs::write(home.join(".claude/settings.json"), text).unwrap(),
                None => std::fs::remove_file(home.join(".claude/settings.json")).unwrap(),
            }
            std::fs::write(&quicker, "2").unwrap();
            there.does(&Verb::Install(Agent::Claude)).unwrap();
            let settings = std::fs::read_to_string(home.join(".claude/settings.json")).unwrap();
            assert!(settings.contains("\"theirs\": 1") && settings.contains("apollo-agent-state"), "{before:?}: {settings}");
            there.does(&Verb::Uninstall(Agent::Claude)).unwrap();
        }
        std::fs::write(&quicker, "3").unwrap();
        assert!(there.does(&Verb::Install(Agent::Claude)).unwrap_err().to_string().contains("changed meanwhile"));
        assert_eq!(std::fs::read_to_string(home.join(".claude/settings.json")).unwrap(), "{\"theirs\": 1}");

        assert!(there.does(&Verb::Install(Agent::Droid)).unwrap_err().to_string().contains("droid"), "one that isn't there");
        assert!(There::new(core(&home), Some("gone".into())).err().unwrap().to_string().contains("no machine"));
        assert!(There::new(core(&home), Some("new".into())).err().unwrap().to_string().contains("connect"));
        std::fs::remove_dir_all(&home).unwrap();
    }
}
