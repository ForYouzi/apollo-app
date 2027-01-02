//! Commands about one pane or its terminal, and what a start can say besides its program.
use super::*;
use super::machines::{Failure, call};
use crate::{history::{self, Opened}, mirror::{local, qualify}};
use apollo_layout::{Intent, Spot, What};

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

fn side(name: &str) -> Option<apollo_layout::Side> {
    use apollo_layout::Side;
    [("left", Side::Left), ("right", Side::Right), ("up", Side::Up), ("down", Side::Down)].into_iter().find(|(side, _)| *side == name).map(|(_, side)| side)
}

impl AppWindow {
    fn pane_json(&self, pane: &str) -> Value {
        json!({ "space": self.model.space_of(pane).map(|s| &s.id), "tab": self.model.tab_of(pane).map(|t| &t.id), "pane": pane })
    }

    /// `pane.move`: the pane gets another place, and its program doesn't notice.
    pub(super) fn move_pane(&mut self, args: &Value) -> Result<Value, String> {
        let pane = Self::owned(args, "pane").or_else(|| self.model.focused_pane()).ok_or("no pane to move")?;
        let to = Self::arg(args, "to").ok_or("pane.move to is \"tab\", \"space\", a side, or the id of a space, tab or pane")?;
        if let Some(side) = side(to) {
            if args.get("place").is_some_and(|place| !place.is_null()) { return Err("pane.move takes place only for a tab or pane that it goes beside".into()); }
            return self.step_pane(&pane, side);
        }
        let focus = Self::focus(args);
        let (axis, before) = match args.get("place").filter(|p| !p.is_null()).map_or(Some("right"), Value::as_str) {
            Some("left") => (Axis::Row, true),
            Some("right") => (Axis::Row, false),
            Some("up") => (Axis::Column, true),
            Some("down") => (Axis::Column, false),
            _ => return Err(format!("pane.move place is \"left\", \"right\", \"up\" or \"down\", not {}", args["place"])),
        };
        let (space, tab) = match (self.model.space_of(&pane), self.model.tab_of(&pane)) {
            (Some(space), Some(tab)) if tab.root.find(&pane).is_some_and(Node::is_pane) => (space, tab),
            _ => return Err(format!("no pane {pane:?}")),
        };
        // One that runs on another machine goes back to that, also when nothing else is in its tab here.
        let (home, seen_elsewhere) = (self.at_home(&pane), self.is_shown_from_elsewhere(&pane));
        let alone = tab.root.panes().len() == 1;
        let new_tab = |of: &str| self.new_tab_spot(of, "", false, focus);
        let there = self.model.space(to).or_else(|| self.model.space_of(to));
        let spot = match to {
            "tab" => (!alone || seen_elsewhere).then(|| new_tab(&space.id)),
            "space" => {
                let folder = self.model.address_of(&pane).and_then(|a| self.cwds.get(&a).cloned()).or_else(|| self.folder_at(&home)).unwrap_or_else(|| space.folder.clone());
                (!alone || space.tabs.len() > 1 || seen_elsewhere).then_some(Spot::NewWorkspace { cwd: folder, name: None, tab_name: None, worktree: None, asked_for: None, tab_asked_for: None, group: None, at: None })
            }
            _ => match there {
                None => return Err(format!("no tab, space or pane {to:?}")),
                Some(there) if there.id == to => (to != space.id || !alone).then(|| new_tab(to)),
                Some(_) => {
                    let beside = self.model.tab(to).map_or_else(|| Some(to.to_owned()).filter(|to| *to != pane), |t| t.focused_pane().filter(|_| t.id != tab.id));
                    beside.map(|beside| {
                        let mut spot = Self::beside(&beside, axis, 0.5);
                        if let Spot::Beside { before: first, .. } = &mut spot { *first = before; }
                        spot
                    })
                }
            },
        };
        // It is there already.
        let Some(spot) = spot else { return Ok(self.pane_json(&pane)) };
        let machine = shared::on(&pane).map(str::to_owned);
        let into = there.filter(|_| !matches!(to, "tab" | "space")).map_or_else(|| machine.clone(), |there| there.machine.clone());
        // A program of another machine: it is seen elsewhere from now on, and runs on where it is.
        if into != machine || seen_elsewhere && matches!(to, "tab" | "space") {
            let home = shared::on(&home).map(str::to_owned);
            let shown = self.swapped.get(&pane).cloned();
            let seen = match to {
                "tab" => self.bring_home(&pane)?,
                "space" => self.show_pane(&pane, home.as_deref(), spot)?,
                _ => self.show_pane(&pane, into.as_deref(), spot)?,
            };
            if let Some(shown) = shown { self.swapped.remove(&pane); self.swapped.insert(seen.clone(), shown); }
            if focus { self.show_pane_in_front(&seen); self.focused_pane = None; }
            return Ok(self.pane_json(&seen));
        }
        let shown = self.swapped.remove(&pane);
        // The window knows what is in front without it.
        self.model.remove_pane(&pane);
        let made = self.share(machine.as_deref(), Intent::MovePane { pane: local(&pane, machine.as_deref()).to_owned(), to: spot })?;
        let (_, _, pane) = self.go_to_made(&made, machine.as_deref(), focus);
        if focus { self.focused_pane = None; }
        if let Some(shown) = shown { self.swapped.insert(pane.clone(), shown); }
        Ok(self.pane_json(&pane))
    }

    /// One step to a side, by the rule that Apollo TUI has, too. At the edge, and where nobody sees what
    /// it does (a hidden pane, a zoomed tab), nothing happens.
    fn step_pane(&mut self, pane: &str, to: apollo_layout::Side) -> Result<Value, String> {
        let tab = self.model.tab_of(pane).filter(|tab| tab.root.find(pane).is_some_and(Node::is_pane)).ok_or_else(|| format!("no pane {pane:?}"))?;
        let stays = Ok(self.pane_json(pane));
        let (id, machine) = (tab.id.clone(), shared::on(pane).map(str::to_owned));
        let seen: HashSet<_> = tab.root.visible_blocks().into_iter().map(|node| local(&node.id, machine.as_deref())).collect();
        let of = local(pane, machine.as_deref());
        let Some(slot) = self.documents.get(machine.as_deref().unwrap_or("")).filter(|_| tab.zoomed.is_none() && seen.contains(of)) else { return stays };
        let layout = slot.shared.layout();
        let there = layout.workspaces.iter().flat_map(|space| &space.tabs).find(|tab| tab.id == local(&id, machine.as_deref()));
        let unseen = there.into_iter().flat_map(|tab| tab.panes.keys()).filter(|pane| !seen.contains(pane.as_str())).cloned().collect();
        let step = Intent::StepPane { pane: of.to_owned(), to, unseen };
        if matches!(layout.apply(&step), Err(apollo_layout::Refused::Edge)) { return stays; }
        let axis = |this: &Self| this.model.tab_of(pane).and_then(|tab| tab.root.parent_of(pane)).and_then(Node::axis);
        let before = axis(self);
        self.share(machine.as_deref(), step)?;
        // A width is no height.
        if axis(self) != before && let Some(node) = self.model.tab_mut(&id).and_then(|tab| tab.root.find_mut(pane)).filter(|node| matches!(node.size, Some(crate::layout::Size::Px { .. }))) {
            node.size = None;
            self.share_tab(&id);
        }
        stays
    }

    /// Why this tab can't go into that one, for a person.
    pub(super) fn why_not_merge(&self, tab: &str, into: &str) -> Option<String> {
        let (from, to) = (self.model.space_of(tab)?, self.model.space_of(into)?);
        if from.machine == to.machine { return None; }
        if self.model.tab(tab).is_some_and(|tab| model::addresses(&tab.root).is_empty()) { return Some("A tab without a program stays on its machine.".into()); }
        self.why_not_together([from.machine.as_deref(), to.machine.as_deref()])
    }

    /// What a person should know before the last tab of a space goes into that one.
    pub(super) fn goes_with(&self, tab: &str, into: &str) -> Option<String> {
        let space = self.model.space_of(tab).filter(|space| space.tabs.len() == 1 && space.tab(into).is_none() && self.model.parts(&space.id).len() == 1)?;
        Some(format!("{} closes, its programs run on", space.name))
    }

    /// `tab.merge`: the whole tab goes beside a pane, or beside all of another tab, and its programs run on.
    pub(super) fn merge_tab(&mut self, args: &Value) -> Result<Value, String> {
        let tab = Self::owned(args, "id").or_else(|| self.model.active_tab().map(|tab| tab.id.clone())).ok_or("no tab to move")?;
        let to = Self::arg(args, "to").ok_or("tab.merge to is the id of a tab or pane")?;
        let (axis, before) = match args.get("place").filter(|p| !p.is_null()).map_or(Some("right"), Value::as_str) {
            Some("left") => (Axis::Row, true),
            Some("right") => (Axis::Row, false),
            Some("up") => (Axis::Column, true),
            Some("down") => (Axis::Column, false),
            _ => return Err(format!("tab.merge place is \"left\", \"right\", \"up\" or \"down\", not {}", args["place"])),
        };
        let (focus, machine) = (Self::focus(args), shared::on(&tab).map(str::to_owned));
        let front = self.model.tab(&tab).ok_or_else(|| format!("no tab {tab:?}"))?.focused_pane();
        // The outermost row of a tab has the id of the tab.
        let into = match self.model.tab_of(to) {
            _ if self.model.tab(to).is_some() => to.to_owned(),
            Some(tab) if tab.root.find(to).is_some_and(Node::is_pane) => tab.id.clone(),
            _ => return Err(format!("no tab or pane {to:?}")),
        };
        if into == tab { return Err("a tab can't go into itself".into()); }
        if let Some(why) = self.why_not_merge(&tab, &into) { return Err(why); }
        let there = shared::on(&into).map(str::to_owned);
        let of = local(to, there.as_deref()).to_owned();
        let what = if into == to { What::Tab(of) } else { What::Pane(of) };
        let panes: Vec<_> = self.model.tab(&tab).into_iter().flat_map(|tab| tab.root.panes()).map(|pane| pane.id.clone()).collect();
        if there != machine {
            let programs: Vec<_> = panes.iter().filter_map(|pane| Some((pane.clone(), self.model.address_of(pane)?))).collect();
            let front = front.and_then(|pane| self.model.address_of(&pane));
            self.show_tab_in(&tab, &into, what, (axis, before))?;
            for (pane, address) in &programs {
                if let Some(shown) = self.swapped.remove(pane) && let Some(new) = self.model.pane_of(address) { self.swapped.insert(new, shown); }
            }
            let front = front.or_else(|| programs.first().map(|(_, address)| address.clone())).and_then(|address| self.model.pane_of(&address));
            if let Some(tab) = self.model.tab_mut(&into) { tab.zoomed = None; }
            if focus && let Some(pane) = &front { self.show_pane_in_front(pane); self.focused_pane = None; }
            let space = self.model.space_of(&into).map(|space| &space.id);
            return Ok(json!({ "space": space, "tab": into, "pane": front }));
        }
        let moved = self.seen_from(&tab);
        self.share(machine.as_deref(), Intent::MergeTab { tab: local(&tab, machine.as_deref()).to_owned(), into: what, split: crate::shared::split(axis), ratio: 0.5, before })?;
        self.still_seen(moved);
        // In another space its panes have new ids.
        let now = |this: &Self, pane: &str| this.documents.get(machine.as_deref().unwrap_or("")).map(|slot| qualify(slot.shared.layout().resolve(local(pane, machine.as_deref())), machine.as_deref()));
        for pane in panes {
            if let Some(new) = now(self, &pane).filter(|new| *new != pane) && let Some(shown) = self.swapped.remove(&pane) { self.swapped.insert(new, shown); }
        }
        let front = front.and_then(|pane| now(self, &pane));
        if let Some(tab) = self.model.tab_mut(&into) { tab.zoomed = None; }
        if focus {
            self.model.select_tab(&into);
            if let (Some(tab), Some(pane)) = (self.model.tab_mut(&into), &front) { tab.focus(pane); }
            self.focused_pane = None;
        }
        let space = self.model.space_of(&into).map(|space| &space.id);
        Ok(json!({ "space": space, "tab": into, "pane": front }))
    }

    /// Asks a person where a pane or a whole tab goes: the picker, which lists the tabs and spaces.
    pub(super) fn ask_where_to_move(&mut self, tab: bool, args: &Value, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |why: String| json!({ "error": why });
        if tab {
            let Some(tab) = Self::owned(args, "id").or_else(|| self.model.active_tab().map(|tab| tab.id.clone())) else { return error("no tab to move".into()) };
            if self.model.tab(&tab).is_none() { return error(format!("no tab {tab:?}")); }
            return self.ask_in_picker(json!({ "merge": tab }), window, cx);
        }
        let Some(pane) = Self::owned(args, "pane").or_else(|| self.model.focused_pane()) else { return error("no pane to move".into()) };
        if self.model.tab_of(&pane).is_none() { return error(format!("no pane {pane:?}")); }
        self.ask_in_picker(json!({ "move": pane }), window, cx)
    }

    pub(super) fn ask_in_picker(&mut self, props: Value, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |why: String| json!({ "error": why });
        let Some(picker) = self.view_mod("picker") else { return error("the picker is not there: say where with to".into()) };
        let mut spec = self.overlay_defaults("picker", picker);
        (spec["mod"], spec["props"]) = ("picker".into(), props);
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
        let sure = self.sure_address(&terminal);
        self.alerts_soon.insert(sure.clone(), (number, alert));
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(ALERT_WAIT).await;
            let _ = this.update_in(cx, |this, window, cx| {
                // A newer one of this terminal took its place.
                if this.alerts_soon.get(&sure).is_none_or(|(n, _)| *n != number) { return; }
                this.alerts_soon.remove(&sure);
                let Some(terminal) = this.named_address(&sure) else { return };
                let word = this.model.agents.get(&terminal).and_then(|a| a.word.clone());
                let looking = this.window_active && !this.is_peeking() && this.visible_addresses().contains(&terminal);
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
        let mut alerted = std::mem::take(&mut self.alerted);
        alerted.retain(|a| self.named_address(a).is_some_and(|a| self.live.contains_key(&a) && matches!(self.model.status(&a), Some("blocked" | "done"))));
        self.alerted = alerted;
        let shown = self.shown_agent().filter(|_| self.shows_agent()).or_else(|| self.model.address_of(&self.model.focused_pane()?));
        // One that is in front already waits for an answer, not for this.
        let Some((sure, terminal)) = self.alerted.iter().rev().filter_map(|a| Some((a.clone(), self.named_address(a)?))).find(|(_, a)| Some(a) != shown.as_ref()) else {
            if !person { self.fail("no agent needs you"); }
            return;
        };
        let about = |action: &Value| action["args"]["terminal"] == sure.as_str();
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
