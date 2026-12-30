//! Commands about one pane or its terminal, and what a start can say besides its program.
use super::*;
use super::machines::{Failure, call};
use crate::{history::{self, Opened}, mirror::local};
use apollo_layout::{Intent, Spot};

/// How long an alert waits: an agent that goes on by itself in that time needs nobody.
const ALERT_WAIT: Duration = Duration::from_secs(1);

/// The part of a split that the pane which is split keeps.
pub(super) fn ratio(args: &Value) -> Result<f32, String> {
    match &args["ratio"] {
        Value::Null => Ok(0.5),
        given => given.as_f64().filter(|r| *r > 0.0 && *r < 1.0).map(|r| r as f32).ok_or_else(|| format!("ratio is a number between 0 and 1, not {given}")),
    }
}

/// The variables a program starts with.
pub(super) fn env(args: &Value) -> Result<serde_json::Map<String, Value>, String> {
    let named = |name: &str| !name.is_empty() && !name.contains(['=', '\0']);
    match &args["env"] {
        Value::Null => Ok(Default::default()),
        Value::Object(env) if env.iter().all(|(name, value)| named(name) && value.is_string()) => Ok(env.clone()),
        _ => Err("env is an object of texts: {\"NAME\": \"value\"}".into()),
    }
}

/// A mod has no program that could have them.
pub(super) fn no_env(args: &Value) -> Result<(), String> {
    if args["env"].is_null() { Ok(()) } else { Err("env is for a program, not for a mod".into()) }
}

/// Two parts beside each other, by the part of the first. Without a `ratio` of its own a split stays as it is.
pub(super) fn share_out(root: &mut Node, first: &str, second: &str, ratio: f32) {
    let weight = |root: &Node, id: &str| match root.find(id).and_then(|n| n.size) { Some(Span::Weight { weight }) => weight, _ => 0.5 };
    let both = weight(root, first) + weight(root, second);
    for (id, part) in [(first, ratio), (second, 1.0 - ratio)] {
        if ratio != 0.5 && let Some(node) = root.find_mut(id) { node.size = Some(Span::Weight { weight: both * part }); }
    }
}

impl AppWindow {
    fn pane_json(&self, pane: &str) -> Value {
        json!({ "space": self.model.space_of(pane).map(|s| &s.id), "tab": self.model.tab_of(pane).map(|t| &t.id), "pane": pane })
    }

    /// `pane.move`: the pane gets another place, and its program doesn't notice.
    pub(super) fn move_pane(&mut self, args: &Value) -> Result<Value, String> {
        let pane = Self::owned(args, "pane").or_else(|| self.model.focused_pane()).ok_or("no pane to move")?;
        let to = Self::arg(args, "to").ok_or("pane.move to is \"tab\", \"space\", or the id of a space, tab or pane")?;
        let focus = Self::focus(args).ok_or("pane.move focus is true or false")?;
        let axis = match args.get("place").filter(|p| !p.is_null()) {
            None => Axis::Row,
            Some(place) => match place.as_str() { Some("right") => Axis::Row, Some("down") => Axis::Column, _ => return Err(format!("pane.move place is \"right\" or \"down\", not {place}")) },
        };
        let (space, tab) = match (self.model.space_of(&pane), self.model.tab_of(&pane)) {
            (Some(space), Some(tab)) if tab.root.find(&pane).is_some_and(Node::is_pane) => (space, tab),
            _ => return Err(format!("no pane {pane:?}")),
        };
        let alone = tab.root.panes().len() == 1;
        let new_tab = |of: &str| self.new_tab_spot(of, "", false, focus);
        let there = self.model.space(to).or_else(|| self.model.space_of(to));
        let spot = match to {
            "tab" => (!alone).then(|| new_tab(&space.id)),
            "space" => {
                let folder = self.model.address_of(&pane).and_then(|a| self.cwds.get(&a).cloned()).unwrap_or_else(|| space.folder.clone());
                (!alone || space.tabs.len() > 1).then_some(Spot::NewWorkspace { cwd: folder, name: None, tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, at: None })
            }
            _ => match there {
                None => return Err(format!("no tab, space or pane {to:?}")),
                Some(there) if there.machine != space.machine => {
                    let called = |s: &model::Space| s.machine.as_deref().map_or_else(|| "this computer".into(), machines::label);
                    return Err(format!("a pane stays on its machine: {pane} is on {}, and {to} on {}", called(space), called(there)));
                }
                Some(there) if there.id == to => (to != space.id || !alone).then(|| new_tab(to)),
                Some(_) => {
                    let beside = self.model.tab(to).map_or_else(|| Some(to.to_owned()).filter(|to| *to != pane), |t| t.focused_pane().filter(|_| t.id != tab.id));
                    beside.map(|beside| Self::beside(&beside, axis, 0.5))
                }
            },
        };
        // It is there already.
        let Some(spot) = spot else { return Ok(self.pane_json(&pane)) };
        let machine = shared::on(&pane).map(str::to_owned);
        let shown = self.swapped.remove(&pane);
        // The window knows what is in front without it.
        self.model.remove_pane(&pane);
        let made = self.share(machine.as_deref(), Intent::MovePane { pane: local(&pane, machine.as_deref()).to_owned(), to: spot })?;
        let (_, _, pane) = self.go_to_made(&made, machine.as_deref(), focus);
        if focus { self.focused_pane = None; }
        if let Some(shown) = shown { self.swapped.insert(pane.clone(), shown); }
        Ok(self.pane_json(&pane))
    }

    /// Asks a person where a pane goes: the picker, which lists the tabs and spaces.
    pub(super) fn ask_where_to_move(&mut self, args: &Value, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |why: String| json!({ "error": why });
        let Some(pane) = Self::owned(args, "pane").or_else(|| self.model.focused_pane()) else { return error("no pane to move".into()) };
        if self.model.tab_of(&pane).is_none() { return error(format!("no pane {pane:?}")); }
        let Some(picker) = self.view_mod("picker") else { return error("the picker is not there: say where with to".into()) };
        let mut spec = self.overlay_defaults("picker", picker);
        (spec["mod"], spec["props"]) = ("picker".into(), json!({ "move": pane }));
        self.close_overlay("mod-picker", window, cx);
        self.open_overlay("mod-picker".into(), spec, window, cx);
        json!({ "asked": "to" })
    }

    /// The pane after the focused one in its tab, or before it.
    pub(super) fn pane_beside(&self, next: bool) -> Option<String> {
        let (tab, focused) = (self.model.active_tab()?, self.model.focused_pane()?);
        let panes = tab.root.panes();
        let at = panes.iter().position(|p| p.id == focused)?;
        let to = &panes[(at + if next { 1 } else { panes.len() - 1 }) % panes.len()].id;
        (*to != focused).then(|| to.clone())
    }

    /// The pane that was focused before this one.
    pub(super) fn pane_before(&self) -> Option<String> {
        let now = self.model.focused_pane();
        self.pane_history.iter().rev().find(|p| Some(*p) != now.as_ref() && self.model.tab_of(p).is_some()).cloned()
    }

    /// Rings in a second, if the agent still is where it was then.
    pub(super) fn alert_soon(&mut self, terminal: String, alert: model::Alert, window: &mut Window, cx: &mut Context<Self>) {
        self.alerts_seen += 1;
        let number = self.alerts_seen;
        self.alerts_soon.insert(terminal.clone(), (number, alert));
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(ALERT_WAIT).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // A newer one of this terminal took its place.
                if this.alerts_soon.get(&terminal).is_none_or(|(n, _)| *n != number) { return; }
                this.alerts_soon.remove(&terminal);
                let word = this.model.agents.get(&terminal).and_then(|a| a.word.clone());
                let looking = this.window_active && this.visible_addresses().contains(&terminal);
                let waits = match (alert, word.as_deref()) {
                    (model::Alert::Blocked, Some("blocked" | "error")) => true,
                    (model::Alert::Done, Some("working" | "blocked" | "error")) | (model::Alert::Blocked, _) => false,
                    (model::Alert::Done, _) => !looking,
                };
                if waits && this.live.contains_key(&terminal) { this.alert(&terminal, alert, looking, window, cx); }
            });
        }).detach();
    }

    /// `agent.alert`: to the agent that rang last and still waits, as a click on its message goes.
    pub(super) fn go_to_alert(&mut self, person: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.alerted.retain(|a| self.live.contains_key(a) && matches!(self.model.status(a), Some("blocked" | "done")));
        let shown = self.shown_agent().filter(|_| self.shows_agent()).or_else(|| self.model.address_of(&self.model.focused_pane()?));
        // One that is in front already waits for an answer, not for this.
        let Some(terminal) = self.alerted.iter().rev().find(|a| Some(*a) != shown.as_ref()).cloned() else {
            if !person { self.fail("no agent needs you"); }
            return;
        };
        let about = |action: &Value| action["args"]["terminal"] == terminal.as_str();
        let messages: Vec<String> = self.overlays.iter().filter(|o| o.kind == OverlayKind::Toast && o.instance.as_ref().is_some_and(|i| about(&i.props["action"]))).map(|o| o.id.clone())
            .chain(self.notification_actions.iter().filter(|(_, action)| about(action)).map(|(id, _)| id.clone())).collect();
        for id in messages { self.close_overlay(&id, window, cx); }
        self.switch_to_agent(&terminal, window, cx);
        self.sync(window, cx);
    }

    /// `app.notify`: the message of a script, as every other one is shown.
    pub(super) fn show_message(&mut self, args: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<Value, String> {
        for name in ["title", "body", "level"] {
            if !args[name].is_null() && !args[name].is_string() { return Err(format!("app.notify {name} is text")); }
        }
        let level = Self::arg(args, "level").unwrap_or("info");
        if !matches!(level, "info" | "success" | "warning" | "error") { return Err(format!("app.notify level is info, success, warning or error, not {level:?}")); }
        let id = mods::new_overlay_id();
        self.open_overlay(id.clone(), json!({ "kind": "toast", "notification": { "title": args["title"], "body": args["body"], "level": level } }), window, cx);
        Ok(json!({ "message": id }))
    }

    /// `terminal.clear` and `terminal.history`: core does it, maybe on another machine.
    pub(super) fn terminal_job(&mut self, name: &str, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let Some(terminal) = self.agent_arg(args, window, cx).filter(|t| self.live.contains_key(t)) else {
            return json!({ "error": if name == "terminal.clear" { "no terminal to empty" } else { "no terminal to open the history of" } });
        };
        let asked = terminal.clone();
        if name == "terminal.clear" {
            self.machine_job(name, terminal, reply, move |core| call(core, "terminal.clear", json!({ "terminal": asked })), |_, _, _, _| None, window, cx);
            return json!({ "ok": true });
        }
        self.machine_job(name, terminal.clone(), reply, move |core| match history::open(core, &asked) {
            Ok(Opened::InTab { argv, env }) => Ok(json!({ "argv": argv, "env": env })),
            Ok(Opened::ByItself) => Ok(json!({ "ok": true })),
            Err(message) => Err(Failure { kind: String::new(), message }),
        }, move |this, result, window, cx| {
            let editor = result.as_ref().ok().filter(|editor| editor["argv"].is_array())?;
            Some(this.open_editor(&terminal, editor, window, cx).map_or_else(|error| {
                this.command_error("terminal.history", &error, window, cx);
                json!({ "error": error })
            }, |()| json!({ "ok": true })))
        }, window, cx);
        json!({ "ok": true })
    }

    /// The editor of a history, in a new tab of the space where that terminal is.
    fn open_editor(&mut self, terminal: &str, editor: &Value, window: &mut Window, cx: &mut Context<Self>) -> Result<(), String> {
        let machine = shared::on(terminal);
        let there = |s: &&model::Space| s.machine.as_deref() == machine;
        let space = self.model.pane_of(&self.root_agent(terminal)).and_then(|p| self.model.space_of(&p)).filter(there)
            .or_else(|| self.model.active_space().filter(there)).or_else(|| self.model.spaces.iter().find(there))
            .map(|s| s.id.clone()).ok_or("That machine has no space to open it in.")?;
        let mut launch = self.prepare_tab(Some(space), "History", self.cwds.get(terminal).cloned(), None, None, true, window)?;
        if let LaunchTarget::Tab { automatic, .. } = &mut launch.target { *automatic = true; }
        // The folder of that terminal, unless it is gone.
        launch.follow = true;
        launch.argv = Self::argv(editor);
        launch.env = editor["env"].as_object().cloned().unwrap_or_default();
        self.start_launch(launch, "terminal.history", None, window, cx);
        Ok(())
    }
}
