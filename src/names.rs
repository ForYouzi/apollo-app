//! The names that people give agents: the document `apollo.names` in the core of each machine, which
//! every window and Apollo TUI share. Who has a name is decided by `apollo-agents`, and here it is
//! read and written, always with the version that it was made from.
use crate::apc::{Core, error_kind};
use apollo_agents::names::{DOCUMENT, KIND_LABEL, NAME_LABEL, Names, Running};
use serde_json::{Value, json};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::time::{Duration, Instant};

pub const TAKEN: &str = "Agent name already in use";
/// Of one change: each time somebody else wrote in between.
const TRIES: usize = 8;

/// The names of one machine as this window has them.
#[derive(Default)]
pub struct Slot {
    pub names: Names,
    pub version: u64,
    /// It was read, so what is above is the core's.
    pub known: bool,
    /// The newest version that the core told of.
    pub news: u64,
    /// A read or a write is under way.
    pub busy: bool,
    /// The last one failed: the next comes later.
    pub failed: Option<Instant>,
    /// The labels that terminals get from here, until core has listed them so for a while.
    pub labeled: HashMap<String, Asked>,
    /// Terminals that no list here has, and core does.
    pub there: HashSet<String>,
}

pub struct Asked {
    /// The name, and the kind of agent it belongs to.
    pub labels: (String, String),
    pub at: Instant,
    /// Core didn't answer yet. One write at a time, or the earlier one could be the last.
    pub busy: bool,
}

impl Slot {
    /// The name on the label of a terminal. What core lists can be older than what was written from
    /// here, and must not count as the word of another client then.
    pub fn label<'a>(&'a self, terminal: &str, listed: Option<&'a str>) -> Option<&'a str> {
        match self.labeled.get(terminal).map(|asked| asked.labels.0.as_str()) {
            None => listed,
            Some("") => self.names.cleared.get(terminal).map(String::as_str),
            name => name,
        }
    }

    /// The same for what runs there now. The name of another kind of agent is not its own; only one
    /// that was taken away still counts, until its label is gone.
    pub fn label_of<'a>(&'a self, terminal: &str, (listed, of): (Option<&'a str>, Option<&str>), kind: Option<&str>) -> Option<&'a str> {
        let of = self.labeled.get(terminal).map(|asked| asked.labels.1.as_str()).filter(|of| !of.is_empty()).or(of);
        let anothers = of.zip(kind).is_some_and(|(of, kind)| !crate::programs::same_agent(of, kind));
        self.label(terminal, listed).filter(|name| !anothers || self.names.cleared.get(terminal).map(String::as_str) == Some(name))
    }

    /// What is in the core now. An answer that comes late says nothing new.
    pub fn take(&mut self, names: Names, version: u64) {
        if self.known && version < self.version { return; }
        (self.names, self.version, self.known, self.failed) = (names, version, true, None);
    }

    pub fn rests(&self) -> bool { self.busy || self.failed.is_some_and(|at| at.elapsed() < Duration::from_secs(5)) }

    /// Terminals with a name that neither the window nor the layout knows.
    pub fn strangers(&self, known: impl Fn(&str) -> bool) -> Vec<String> {
        let names = self.names.live.values().map(|live| &live.terminal).chain(self.names.dormant.keys()).chain(self.names.cleared.keys());
        names.filter(|terminal| !known(terminal) && !self.there.contains(*terminal)).cloned().collect()
    }
}

/// `Running` with texts of its own, for the background.
#[derive(Clone, Debug, PartialEq)]
pub struct Agent { pub terminal: String, pub kind: Option<String>, pub session: Option<String>, pub label: Option<String> }

impl Agent {
    pub fn running(&self) -> Running<'_> {
        Running { terminal: &self.terminal, kind: self.kind.as_deref(), session: self.session.as_deref(), label: self.label.as_deref() }
    }
}

/// Hides the names of agents that ended, gives them back, and takes over what another client put on a
/// label. `agents`: the oldest first, which keeps a name that two have.
pub fn tidy(names: &mut Names, agents: &[Agent], now_ms: u64) {
    names.tidy(&agents.iter().map(Agent::running).collect::<Vec<_>>(), now_ms);
}

fn on(machine: &str) -> Option<&str> { (!machine.is_empty()).then_some(machine) }

pub fn read(core: &Core, machine: &str) -> anyhow::Result<(Names, u64)> {
    let answer = core.call("doc.get", json!({"name": DOCUMENT, "on": on(machine)}))?;
    let names = match &answer["value"] {
        Value::Null => Names::default(),
        value => serde_json::from_value(value.clone())?,
    };
    Ok((names, answer["version"].as_u64().unwrap_or_default()))
}

/// Changes the names, on what is in the core at that moment. `known`: what the window has of them.
/// What `edit` refuses is not written.
pub fn change(core: &Core, machine: &str, mut known: Option<(Names, u64)>, mut edit: impl FnMut(&mut Names) -> anyhow::Result<()>) -> anyhow::Result<(Names, u64)> {
    for _ in 0..TRIES {
        let (before, version) = match known.take() {
            Some(known) => known,
            None => read(core, machine)?,
        };
        let mut names = before.clone();
        edit(&mut names)?;
        if names == before { return Ok((names, version)); }
        match core.call("doc.set", json!({"name": DOCUMENT, "on": on(machine), "version": version, "value": names})) {
            Ok(answer) => return Ok((names, answer["version"].as_u64().unwrap_or(version + 1))),
            Err(e) if error_kind(&e) == Some("conflict") => {}
            Err(e) => return Err(e),
        }
    }
    anyhow::bail!("others change the names all the time: try again")
}

/// Whether another agent has this name now. One whose terminal the window doesn't know may have
/// started just now, or be gone: the core knows.
pub fn is_taken(core: &Core, machine: &str, names: &Names, name: &str, terminal: &str, live: &HashSet<String>) -> bool {
    let Some(owner) = names.live.get(name).map(|live| live.terminal.as_str()).filter(|owner| *owner != terminal) else { return false };
    live.contains(owner) || match core.call("terminal.get", json!({"terminal": crate::mirror::qualify(owner, on(machine))})) {
        Ok(record) => record["state"] != "finished",
        Err(e) => error_kind(&e) != Some("not_found"),
    }
}

/// Of these terminals those that the core has. None: it can't tell now.
pub fn still_there(core: &Core, machine: &str, terminals: &[String]) -> Option<HashSet<String>> {
    let list = core.call("terminal.list", json!({"on": on(machine)})).ok()?;
    let listed: HashSet<_> = list["terminals"].as_array()?.iter().filter(|t| t["state"] != "finished").filter_map(|t| t["address"].as_str()).map(|a| crate::mirror::local(a, on(machine))).collect();
    Some(terminals.iter().filter(|t| listed.contains(t.as_str())).cloned().collect())
}

pub fn labels(record: &Value) -> BTreeMap<String, String> {
    record["labels"].as_object().into_iter().flatten().filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_owned()))).collect()
}

/// The labels follow the names: programs that read only these see them too.
pub fn label(core: &Core, address: &str, (name, kind): &(String, String)) -> bool {
    let done = core.call("terminal.label", json!({"terminal": address, "labels": {NAME_LABEL: name, KIND_LABEL: kind}}));
    if let Err(e) = &done {
        crate::logs::failing(&format!("name {address}"), crate::logs::Level::Error, format_args!("cannot put the name of the agent on {}: {}", crate::logs::terminal(address), crate::logs::why(e.as_ref())));
    }
    done.is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Arc, Mutex};

    /// A core that keeps the document. `between` writes first, once, as another client does.
    fn core(value: Value, mut between: Option<Value>) -> (Arc<Core>, Arc<Mutex<(Value, u64)>>) {
        let kept = Arc::new(Mutex::new((value, 1)));
        let document = kept.clone();
        let core = crate::apc::stand_in(json!({}), move |method, params, _| {
            let mut document = document.lock().unwrap();
            match method {
                "doc.get" => Ok(json!({"value": document.0, "version": document.1})),
                "doc.set" => {
                    if let Some(other) = between.take() { *document = (other, document.1 + 1); }
                    if params["version"] != document.1 { return Err(json!({"message": "conflict", "data": {"kind": "conflict"}})); }
                    *document = (params["value"].clone(), document.1 + 1);
                    Ok(json!({"version": document.1}))
                }
                "terminal.get" if params["terminal"] == "t7" => Ok(json!({"address": "t7", "state": "live"})),
                "terminal.get" => Err(json!({"message": "no", "data": {"kind": "not_found"}})),
                "terminal.list" => Ok(json!({"terminals": [{"address": "t7", "state": "live"}, {"address": "t8", "state": "finished"}]})),
                other => panic!("{other}"),
            }
        });
        (core, kept)
    }

    fn agent(terminal: &str, label: Option<&str>) -> Agent { Agent { terminal: terminal.into(), kind: Some("claude".into()), session: None, label: label.map(str::to_owned) } }

    fn of(names: &Names) -> Vec<(&str, &str)> { names.live.iter().map(|(name, live)| (name.as_str(), live.terminal.as_str())).collect() }

    #[test]
    fn of_two_clients_that_give_one_name_at_once_one_is_told() {
        let theirs = json!({"live": {"Fix login": {"terminal": "t7", "kind": "codex"}}, "later": 1});
        let (core, kept) = core(Value::Null, Some(theirs.clone()));
        let give = |name: &'static str| {
            let core = core.clone();
            change(&core.clone(), "", Some((Names::default(), 1)), move |names| {
                if is_taken(&core, "", names, name, "t1", &HashSet::new()) { anyhow::bail!(TAKEN); }
                names.give(name, agent("t1", None).running(), None);
                Ok(())
            })
        };
        assert_eq!(give("Fix login").unwrap_err().to_string(), TAKEN);
        assert_eq!(kept.lock().unwrap().0, theirs);
        // Another name goes beside it, and what this version doesn't know stays.
        let (names, version) = give("Tests").unwrap();
        assert_eq!((of(&names), version), (vec![("Fix login", "t7"), ("Tests", "t1")], 3));
        assert_eq!(kept.lock().unwrap().0["later"], 1);
    }

    #[test]
    fn a_name_of_a_terminal_that_is_gone_is_free() {
        let (core, _) = core(Value::Null, None);
        let mut names = Names::default();
        names.give("api", agent("t9", None).running(), None);
        let taken = |names: &Names, terminal: &str, live: &[&str]| is_taken(&core, "", names, "api", terminal, &live.iter().map(|t| t.to_string()).collect());
        assert!(!taken(&names, "t1", &[]) && taken(&names, "t1", &["t9"]) && !taken(&names, "t9", &["t9"]));
        names.give("api", agent("t7", None).running(), None);
        assert!(taken(&names, "t1", &[]), "it started just now");
        let slot = Slot { names, ..Slot::default() };
        assert_eq!(slot.strangers(|t| t == "t1"), ["t7", "t9"]);
        assert_eq!(still_there(&core, "", &["t7".into(), "t8".into(), "t9".into()]), Some(HashSet::from(["t7".into()])));
    }

    #[test]
    fn the_older_terminal_keeps_a_name_that_two_have() {
        let mut names = Names::default();
        tidy(&mut names, &[agent("t1", Some("api")), agent("t2", Some("api"))], 1);
        assert_eq!(of(&names), [("api", "t1"), ("api 2", "t2")]);
    }

    /// Claude had it, and Codex runs there before the label is another one.
    #[test]
    fn a_label_of_another_kind_of_agent_says_nothing() {
        let mut slot = Slot::default();
        let label = |slot: &Slot, of: Option<&str>, kind: Option<&str>| slot.label_of("t1", (Some("api"), of), kind).map(str::to_owned);
        for (of, kind, counts) in [
            (Some("claude"), Some("codex"), false), (Some("claude"), Some("claude"), true), (Some("agy"), Some("antigravity"), true),
            (Some("claude"), None, true), (None, Some("codex"), true),
        ] {
            assert_eq!(label(&slot, of, kind).is_some(), counts, "{of:?} {kind:?}");
        }
        // One that was taken away is known until its label is gone, or it would be back with the next Claude.
        slot.names.clear("t1", Some("api"));
        assert_eq!(label(&slot, Some("claude"), Some("codex")).as_deref(), Some("api"));
        // Written from here, and core doesn't list it yet.
        let mut slot = Slot::default();
        slot.labeled.insert("t1".into(), Asked { labels: ("web".into(), "claude".into()), at: Instant::now(), busy: false });
        assert_eq!((label(&slot, None, Some("codex")), label(&slot, None, Some("claude"))), (None, Some("web".into())));
    }

    #[test]
    fn an_answer_that_comes_late_says_nothing_new() {
        let mut slot = Slot::default();
        slot.take(Names::default(), 0);
        assert!(slot.known);
        let mut names = Names::default();
        names.give("api", agent("t1", None).running(), None);
        slot.take(names.clone(), 4);
        slot.take(Names::default(), 3);
        assert_eq!((&slot.names, slot.version), (&names, 4));
    }
}
