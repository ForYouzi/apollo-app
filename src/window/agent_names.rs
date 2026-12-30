//! What a person calls an agent, and which agents there are. apollo-core keeps the name, as labels on
//! the agent's terminal: as it was typed, with the kind of agent it was given to. Another kind in that
//! terminal, or none, doesn't show it; when that kind runs there again, the name is back.
use super::*;

const NAME: &str = "apollo.name";
const KIND: &str = "apollo.name-kind";

type Record = serde_json::Map<String, Value>;

/// An agent runs in a terminal now: it reports how it is going, or it is one Apollo knows.
fn runs(record: &Record) -> bool {
    record.get("status").is_some_and(Value::is_string) || crate::programs::runs_agent(&foreground(record))
}

/// What runs in front there. Never what the terminal was started with: that may have ended.
fn foreground(record: &Record) -> Vec<String> {
    let argv = record.get("foreground").and_then(|f| f["argv"].as_array());
    argv.into_iter().flatten().filter_map(|a| a.as_str().map(str::to_owned)).collect()
}

/// The kind of agent that runs in a terminal now, or None: none does, or nothing tells which.
fn kind(record: &Record) -> Option<String> {
    let app = record.get("report").and_then(|r| r["app"].as_str());
    runs(record).then(|| crate::programs::agent_kind(app, &foreground(record)))?
}

/// The name of the agent that runs in a terminal now, from a record as `terminals()` lists it.
pub(super) fn of(record: &Record) -> Option<&str> {
    let label = |key| record.get("labels")?.get(key)?.as_str().filter(|v| !v.is_empty());
    // Another program can write the label too: what nobody could type is no name.
    let name = typed(label(NAME)?).ok().filter(|name| !name.is_empty())?;
    (label(KIND)? == kind(record)?).then_some(name)
}

/// A typed name as core keeps it, or why it can't be one. Empty: no name.
fn typed(name: &str) -> Result<&str, &'static str> {
    let name = name.trim();
    if name.len() > 1024 { return Err("the name is too long: at most 1024 bytes"); }
    if name.chars().any(|c| c.is_control() || matches!(c, '\u{2028}' | '\u{2029}')) {
        return Err("a name is one line, without control characters");
    }
    Ok(name)
}

/// Labels a terminal. Without a clear no from core, what was asked may have been done all the same.
fn save(core: &Core, params: Value) -> Result<(), String> {
    let terminal = logs::terminal(params["terminal"].as_str().unwrap_or_default());
    core.call("terminal.label", params).map(drop).map_err(|e| {
        logs::error!("cannot save the name of the agent in {terminal}: {}", logs::why(e.as_ref()));
        let unsure = matches!(crate::apc::error_kind(&e), None | Some("unavailable"));
        format!("{e:#}{}", if unsure { ". It may have been saved all the same" } else { "" })
    })
}

/// A terminal shown over what is there without it, and the pane when it is shown in one.
#[derive(Clone, PartialEq)]
pub(super) struct ShownView { terminal: String, pane: Option<String> }

impl ShownView {
    pub(super) fn is(&self, terminal: &str) -> bool { self.terminal == terminal }
}

/// An agent without a pane, the agent it stands below in a list, and how many agents are above it there.
pub(super) struct Child { pub(super) address: String, pub(super) starter: String, pub(super) depth: usize }

/// When the view in front went by itself, and what is in front since then.
pub(super) struct LeftView { at: Instant, pane: Option<String>, front: Option<String> }

impl AppWindow {
    /// The agent a command is about: the one it names, else the one shown.
    pub(super) fn agent_arg(&self, args: &Value, window: &Window, cx: &App) -> Option<String> {
        Self::owned(args, "terminal").or_else(|| self.shown_child()).or_else(|| self.focused_terminal(window, cx).map(|t| t.address.clone()))
            .or_else(|| self.model.address_of(&self.model.focused_pane()?))
    }

    fn record(&self, terminal: &str) -> Option<&Record> {
        self.live.get(terminal)?.as_object()
    }

    pub(super) fn agent_name(&self, terminal: &str) -> Option<&str> {
        self.live.get(terminal)?["agent_name"].as_str()
    }

    pub(super) fn agent_kind(&self, terminal: &str) -> Option<String> {
        kind(self.record(terminal)?)
    }

    /// Whether an agent runs in a terminal now, or why there is none to name.
    pub(super) fn agent_runs(&self, terminal: Option<&str>) -> Result<(), String> {
        match terminal.and_then(|t| Some((t, self.record(t)?))) {
            None => Err("no agent to rename".into()),
            Some((terminal, record)) if !runs(record) => Err(format!("no agent runs in {terminal} now")),
            _ => Ok(()),
        }
    }

    /// The terminal a pane shows now: a swapped-in one, else its own.
    pub(super) fn terminal_in(&self, pane: &str) -> Option<String> {
        self.swapped.get(pane).cloned().or_else(|| self.model.address_of(pane))
    }

    /// The agent a pane shows now, for what is named in its header.
    pub(super) fn agent_in(&self, pane: &str) -> Option<String> {
        self.terminal_in(pane).filter(|t| self.record(t).is_some_and(runs))
    }

    /// What a tab without a name of its own is called: the agent in its focused pane. A named agent
    /// in another split doesn't lend its name to it.
    pub(super) fn tab_agent_name(&self, tab: &model::Tab) -> Option<&str> {
        let terminal = self.terminal_in(&tab.focused_pane()?)?;
        self.agent_name(&terminal).filter(|_| tab.name.is_empty() || tab.automatic)
    }

    /// Names an agent in apollo-core, and answers once it is saved there.
    pub(super) fn rename_agent(&mut self, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |message: &str| json!({ "error": message });
        let Some(terminal) = self.agent_arg(args, window, cx).filter(|t| self.live.contains_key(t)) else { return error("no agent to rename") };
        let Some(name) = Self::arg(args, "name") else { return error("agent.rename needs name (empty: its own title)") };
        let name = match typed(name) {
            Ok(name) => name.to_owned(),
            Err(why) => return error(why),
        };
        let kind = self.agent_kind(&terminal);
        if let Some(asked) = Self::arg(args, "kind") {
            if kind.as_ref().is_some_and(|kind| kind != asked) { return error("another agent runs there now"); }
            // Whoever runs: the name that is kept there can be of one that came in between.
            let kept = self.live[&terminal].pointer("/labels/apollo.name-kind").and_then(Value::as_str).filter(|kind| !kind.is_empty());
            if name.is_empty() && kept.is_some_and(|kind| kind != asked) { return error("the name there is another agent's now"); }
        }
        // Taking a name away works at any time, also while it isn't shown.
        let kind = if name.is_empty() { String::new() } else {
            if let Err(why) = self.agent_runs(Some(&terminal)) { return error(&why); }
            let Some(kind) = kind else { return error(concat!(crate::brand::name!(), " can't tell which agent this is yet")) };
            kind
        };
        // One at a time, or an earlier name could be the one that stays.
        if !self.renaming.insert(terminal.clone()) { return error("still saving the last name"); }
        let params = json!({ "terminal": terminal, "labels": { (NAME): name, (KIND): kind } });
        let (core, reply) = (self.core.clone(), reply.take());
        cx.spawn_in(window, async move |this, cx| {
            let saved = cx.background_executor().spawn(async move { save(&core, params) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                this.renaming.remove(&terminal);
                if let Err(why) = &saved && reply.is_none() && !this.draining { this.error_notice("Couldn't name the agent", why, window, cx); }
            });
            if let Some(reply) = reply { let _ = reply.send(saved.map_or_else(|error| json!({ "error": error }), |()| json!({ "ok": true }))); }
        }).detach();
        json!({ "ok": true })
    }

    /// The agents an agent started, and those they started, that have no pane of their own, each after
    /// the agent that started it. What else it started (a server, a test) is no agent.
    pub(super) fn child_agents(&self, root: &str) -> Vec<Child> {
        let (mut found, mut seen, mut next) = (Vec::new(), HashSet::new(), vec![(root.to_owned(), root.to_owned(), 1)]);
        // What a program that is no agent started stands below the agent that started the program.
        while let Some((at, mut starter, mut depth)) = next.pop() {
            if !seen.insert(at.clone()) { continue; }
            if at != root && self.model.status(&at).is_some() {
                // One with a pane is in the list by itself, and those it started after it.
                if self.model.pane_of(&at).is_some() { continue; }
                found.push(Child { address: at.clone(), starter, depth });
                (starter, depth) = (at.clone(), depth + 1);
            }
            let mut started: Vec<_> = self.live.iter().filter(|(_, r)| r["parent"] == at.as_str() && r["state"] == "live").map(|(a, r)| (r["created_ms"].as_u64(), a.clone())).collect();
            started.sort();
            next.extend(started.into_iter().rev().map(|(_, a)| (a, starter.clone(), depth)));
        }
        found
    }

    /// An agent as `agents()` lists it, in the space it belongs to; what its pane adds is empty.
    pub(super) fn agent_json(&self, address: &str, space: &model::Space, home: &str) -> Value {
        let (agent, record) = (self.model.agents.get(address), self.live.get(address));
        // A child reports to its starter: that it is done is no news for the person.
        let status = self.model.status(address).map(|s| if s == "done" { "idle" } else { s });
        json!({
            "address": address, "pane": "", "space": space.id, "space_name": self.model.space_name(space, home),
            "tab": "", "tab_index": 0, "tab_name": "", "pane_name": null, "agent_name": self.agent_name(address),
            "status": status, "app": agent.and_then(|a| a.app.clone()), "program": self.program(address),
            "title": record.and_then(|r| r["title"].as_str()).unwrap_or_default(),
            "seq": agent.map_or(0, |a| a.seq), "since": record.and_then(crate::apc::agent_since),
            "pinned": record.and_then(|r| r.pointer("/labels/apollo.pinned")).and_then(Value::as_str).is_some_and(|v| !v.is_empty()),
            "focused": false, "starter": null, "depth": 0,
        })
    }

    /// The agent without a pane that is shown now: over the tab, or in an agent block.
    pub(super) fn shown_child(&self) -> Option<String> {
        let shown = if self.shows_agent() { self.shown_agent() } else {
            let peek = self.overlays.iter().find(|o| o.id == PEEK).and_then(|o| o.layout.as_ref());
            peek.and_then(|l| l.terminals().first().and_then(|n| n.terminal().map(str::to_owned)))
        };
        shown.filter(|a| self.model.pane_of(a).is_none() && self.model.status(a).is_some())
    }

    /// The view of another terminal in this pane; without one, the view in front: over the tab, in an
    /// agent block, or in the focused pane.
    pub(super) fn shown_view(&self, pane: Option<&str>) -> Option<ShownView> {
        if pane.is_none() {
            let peek = self.overlays.iter().find(|o| o.id == PEEK).and_then(|o| o.layout.as_ref());
            let block = || self.shown_agent().filter(|a| self.shows_agent() && self.model.pane_of(a).is_none());
            let over = peek.and_then(|l| l.terminals().first()?.terminal().map(str::to_owned)).or_else(block);
            if let Some(terminal) = over { return Some(ShownView { terminal, pane: None }); }
        }
        let pane = pane.map(str::to_owned).or_else(|| self.model.focused_pane())?;
        let terminal = self.swapped.get(&pane).filter(|t| self.live.contains_key(*t))?.clone();
        Some(ShownView { terminal, pane: Some(pane) })
    }

    fn front(&self) -> Option<String> {
        self.shown_view(None).map(|v| v.terminal).or_else(|| if self.shows_agent() { self.shown_agent() } else { self.model.address_of(&self.model.focused_pane()?) })
    }

    /// Notes that the view that was in front went by itself: its terminal ended, and not because the person ended it.
    pub(super) fn note_left(&mut self, was: Option<ShownView>, cx: &App) {
        let Some(was) = was.filter(|v| !self.person_ended.contains(&v.terminal) && self.shown_view(None).is_none_or(|now| now.terminal != v.terminal)) else { return };
        self.left_view = Some(LeftView { at: cx.background_executor().now(), pane: was.pane, front: self.front() });
    }

    /// Whether what a close was for is gone, so that it must not close what is there instead: the view
    /// that was in front went by itself less than a second ago, or since the menu with this command opened.
    /// `pane`: the one a click names.
    pub(super) fn close_is_late(&self, pane: Option<&str>, person: bool, cx: &App) -> bool {
        let about = |of: &Option<String>| pane.is_none() || of.is_none() || of.as_deref() == pane;
        self.menu_view.as_ref().is_some_and(|v| person && about(&v.pane) && self.shown_view(v.pane.as_deref()).as_ref() != Some(v))
            || self.left_view.as_ref().is_some_and(|v| about(&v.pane) && cx.background_executor().now() - v.at < Duration::from_secs(1) && self.front() == v.front)
    }

    /// Closes the view of another terminal in a pane or an agent block, and ends nothing: what is
    /// there without it is back. False: there is none in this pane (default: the focused one).
    pub(super) fn close_shown_view(&mut self, pane: Option<&str>, window: &mut Window, cx: &mut Context<Self>) -> bool {
        // What is shown counts, not whether an agent runs there now: one stopped with Ctrl+Z is still in front.
        let here = |a: &str| self.live.contains_key(a) && (self.model.pane_of(a).is_some() || self.model.status(a).is_some());
        if pane.is_none() && self.shows_agent() && let Some(child) = self.shown_agent().filter(|a| self.model.pane_of(a).is_none()) {
            self.agent = self.live.get(&child).and_then(|r| r["parent"].as_str()).filter(|a| here(a)).map(str::to_owned);
        } else if !pane.map(str::to_owned).or_else(|| self.model.focused_pane()).is_some_and(|p| self.swapped.remove(&p).is_some()) {
            return false;
        }
        self.focused_pane = None;
        self.sync(window, cx);
        true
    }

    /// What the pane and the space of a new terminal are called, for the first thing the core logs
    /// about it. `write_where` goes on from there.
    pub(super) fn launch_names(&self, launch: &TerminalLaunch) -> (u32, String, String) {
        let home = home();
        let space = self.model.space(&launch.space);
        let name = match &launch.target {
            LaunchTarget::Space { name, .. } if name.is_empty() => model::folder_name(&launch.cwd, &home),
            LaunchTarget::Space { name, .. } => name.clone(),
            _ => space.map(|s| self.model.space_name(s, &home)).unwrap_or_default(),
        };
        // Also the numbers of those that are on their way.
        let coming = self.pending_launches.values().filter(|(space, _)| *space == launch.space).map(|(_, number)| *number);
        let taken: HashSet<_> = space.iter().flat_map(|s| &s.tabs).flat_map(|t| t.root.panes()).filter_map(|p| p.number).chain(coming).collect();
        let number = (1..).find(|n| !taken.contains(n)).unwrap_or_default();
        (number, format!("{name} #{number}"), name)
    }

    /// Every terminal with the name of its agent, null without one, for `apollo-app status`.
    pub(super) fn names_json(&self) -> Value {
        let mut all: Vec<_> = self.live.keys().collect();
        all.sort();
        all.into_iter().map(|t| json!({ "terminal": t, "agent_name": self.agent_name(t) })).collect()
    }

    /// A click beside the view of an agent without a pane closes it. On the card of an agent one click
    /// goes on to that one; nothing else gets it.
    pub(super) fn leave_child(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(PEEK, window, cx);
        // As the shipped lists name their cards. The one that was pressed: the list may have changed since.
        let card = apollo_shell::under_press(at).iter().find_map(|id| {
            let agent = id.strip_prefix("agent-").or_else(|| id.strip_prefix("ag-"))?;
            self.live.get(agent).and(self.model.status(agent)).map(|_| agent.to_owned())
        });
        if let Some(agent) = card { self.run("agent.focus", json!({ "terminal": agent }), window, cx); }
    }

    /// Goes to an agent: to its pane, or over the tab when it has none.
    pub(super) fn switch_to_agent(&mut self, address: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.pane_of(address).is_none() && !self.shows_agent() { return self.peek_terminal(address, window, cx); }
        self.close_overlay(PEEK, window, cx);
        self.focus_agent(address);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::std::prelude::v1::test] // gpui has a `test` of its own
    fn a_machine_that_answers_after_seven_seconds_has_saved_the_name() {
        let core = crate::apc::with_test_rpc(|_| { std::thread::sleep(Duration::from_secs(7)); Some(Ok(json!({}))) });
        assert_eq!(save(&core, json!({ "terminal": "vps/t1", "labels": { (NAME): "x", (KIND): "claude" } })), Ok(()));
    }
}
