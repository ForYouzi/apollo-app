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
    let name = label(NAME)?;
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
        // A tab made for an agent has its program's name, or the one it was started with.
        let given = |name: &Value| name == tab.name.as_str();
        let automatic = tab.name.is_empty() || given(&self.program(&terminal)["name"]) || self.live.get(&terminal).is_some_and(|r| given(&r["name"]));
        self.agent_name(&terminal).filter(|_| automatic)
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
        // Taking a name away works at any time, also while it isn't shown.
        let kind = if name.is_empty() { String::new() } else {
            if let Err(why) = self.agent_runs(Some(&terminal)) { return error(&why); }
            let Some(kind) = self.agent_kind(&terminal) else { return error(concat!(crate::brand::name!(), " can't tell which agent this is yet")) };
            if Self::arg(args, "kind").is_some_and(|asked| asked != kind) { return error("another agent runs there now"); }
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

    /// The agents an agent started, and those they started, that have no pane of their own. What else
    /// it started (a server, a test) is no agent.
    pub(super) fn child_agents(&self, starter: &str) -> Vec<String> {
        let (mut found, mut seen, mut next) = (Vec::new(), HashSet::new(), vec![starter.to_owned()]);
        while let Some(at) = next.pop() {
            if !seen.insert(at.clone()) { continue; }
            if at != starter && self.model.status(&at).is_some() {
                // One with a pane is in the list by itself, and those it started after it.
                if self.model.pane_of(&at).is_some() { continue; }
                found.push(at.clone());
            }
            let mut started: Vec<_> = self.live.iter().filter(|(_, r)| r["parent"] == at.as_str() && r["state"] == "live").map(|(a, r)| (r["created_ms"].as_u64(), a.clone())).collect();
            started.sort();
            next.extend(started.into_iter().rev().map(|(_, a)| a));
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
            "focused": false,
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

    /// A click beside the view of an agent without a pane closes it. On the list of agents that click
    /// is for the agent under it, so one click goes on to that one.
    pub(super) fn leave_child(&mut self, at: Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        self.close_overlay(PEEK, window, cx);
        let lists = |n: &&Node| matches!(&n.kind, Kind::Block { content: Content::Mod { name, .. } } if name == "sheet-side" || name == "agents");
        let hit = |n: &Node| self.bounds.borrow().get(&n.id).is_some_and(|b| b.contains(&at));
        if !self.shown_chrome().walk().into_iter().filter(lists).any(hit) { return; }
        // Once the window is drawn without the view. If it isn't yet, the click gets here again.
        cx.spawn_in(window, async move |_, cx| {
            cx.background_executor().timer(Duration::from_millis(50)).await;
            let _ = cx.update(|window, cx| {
                let (button, position) = (MouseButton::Left, at);
                window.dispatch_event(PlatformInput::MouseDown(MouseDownEvent { button, position, click_count: 1, ..Default::default() }), cx);
                window.dispatch_event(PlatformInput::MouseUp(MouseUpEvent { button, position, click_count: 1, ..Default::default() }), cx);
            });
        }).detach();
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
