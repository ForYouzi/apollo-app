//! `shell.run`: a line of the person's own, which a key in keys.json can run: over the tab, in a tab
//! or a split of its own, or in the background. It runs on the machine of the shown space, in the
//! shell that person uses there, and knows by the names Apollo TUI gives what was in front.
use super::*;
use crate::{mirror::local, remote_shell};
use base64::Engine;

/// The overlay with such a line's terminal, one at a time.
pub(super) const POPUP: &str = "shell-popup";

/// The core ends a program without a terminal after this long, at most.
const BACKGROUND: Duration = Duration::from_secs(3600);

/// What a launch needs to know of a line: on a machine without sh it goes to PowerShell.
#[derive(Clone)]
pub(super) struct Line {
    pub(super) text: String,
    pub(super) env: Value,
}

/// The one over the tab.
#[derive(Default)]
pub(super) enum Popup {
    #[default]
    None,
    /// Its terminal and folder come from here.
    Starting(async_channel::Receiver<Result<(String, String), String>>),
    /// Its address, with the id of its machine (`sure_address`): another one can get the name.
    Shows(String),
}

pub(super) fn powershell(program: String, line: &str) -> Vec<String> {
    vec![program, "-NoLogo".into(), "-Command".into(), line.into()]
}

impl Line {
    /// What to start for it on a machine, and its variables. `no_sh`: that one has none, as it turned out.
    pub(super) fn starts(&self, on: Option<&str>, background: bool, no_sh: bool) -> (Vec<String>, Value) {
        let mut env = self.env.clone();
        if no_sh { return (powershell("powershell.exe".into(), &self.text), env); }
        if on.is_none() && cfg!(windows) && crate::wsl::active().is_none() { return (powershell(shell(), &self.text), env); }
        env[remote_shell::LINE] = self.text.as_str().into();
        (if background { remote_shell::background() } else { remote_shell::line() }, env)
    }
}

/// What a line in the background left, when it did not end well.
fn failure(result: &Value) -> Option<String> {
    let text = |key: &str| base64::engine::general_purpose::STANDARD.decode(result[key].as_str().unwrap_or_default()).map(|b| String::from_utf8_lossy(&b).into_owned()).unwrap_or_default();
    let why = match (result["code"].as_i64(), result["signal"].as_i64()) {
        _ if result["timed_out"] == true => "It ran for an hour and was ended".into(),
        (Some(0), _) => return None,
        (Some(code), _) => format!("Exit code {code}"),
        (None, Some(signal)) => format!("Ended by signal {signal}"),
        (None, None) => "It ended without an exit code".into(),
    };
    let tail = [text("stderr"), text("stdout")].iter().map(|text| last_lines(remote_shell::written(text))).find(|tail| !tail.is_empty());
    Some(tail.map_or(why.clone(), |tail| format!("{why}\n{tail}")))
}

impl AppWindow {
    /// What was in front, for a program on `machine`: the ids as its own core and layout have them.
    pub(super) fn told(&self, folder: &str, machine: Option<&str>) -> Value {
        let pane = self.model.focused_pane();
        // One that is seen in a tab of another machine has its own place on its machine.
        let (space, tab, home) = match pane.as_deref() {
            Some(seen) if self.is_shown_from_elsewhere(seen) => {
                let home = self.at_home(seen);
                let (space, tab) = self.place_at(&home).unzip();
                (space, tab, Some(home))
            }
            seen => (seen.and_then(|p| self.model.space_of(p)).or_else(|| self.model.active_space()).map(|s| s.id.clone()), seen.and_then(|p| self.model.tab_of(p)).map(|t| t.id.clone()), pane.clone()),
        };
        let mut env = json!({});
        for (name, id) in [("APOLLO_ACTIVE_WORKSPACE_ID", space), ("APOLLO_ACTIVE_TAB_ID", tab), ("APOLLO_ACTIVE_TERMINAL_ID", pane.as_deref().and_then(|p| self.terminal_in(p))), ("APOLLO_ACTIVE_PANE_ID", home)] {
            // An id of another machine would name something else there.
            if let Some(id) = id.filter(|id| super::shared::on(id) == machine) { env[name] = local(&id, machine).into(); }
        }
        if !folder.is_empty() { env["APOLLO_ACTIVE_PANE_CWD"] = folder.into(); }
        // The shell the app uses here, also when the core was started without one.
        if machine.is_none() && (cfg!(not(windows)) || crate::wsl::active().is_some()) { env["SHELL"] = shell().into(); }
        env
    }

    pub(super) fn shell_run(&mut self, args: &Value, person: bool, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let error = |message: String| json!({ "error": message });
        for key in ["line", "place", "folder", "name"] {
            if args.get(key).is_some_and(|v| !v.is_null() && !v.is_string()) { return error(format!("shell.run {key} is text")); }
        }
        for key in ["width", "height"] {
            if args.get(key).is_some_and(|v| !v.is_null() && v.as_f64().is_none_or(|v| v <= 0.0)) { return error(format!("shell.run {key} is a number above 0")); }
        }
        let line = Self::owned(args, "line").unwrap_or_default();
        let name = Self::owned(args, "name").filter(|n| !n.trim().is_empty());
        let given = Self::owned(args, "folder").filter(|f| !f.is_empty());
        let place = Self::arg(args, "place").unwrap_or("popup");
        // A split starts where the pane it splits is, the others where a new tab would.
        let launch = match place {
            "popup" | "background" => None,
            "tab" => {
                let program = line.split_whitespace().next().unwrap_or_default().rsplit('/').next().unwrap_or_default().to_owned();
                Some(self.prepare_tab(None, name.as_deref().unwrap_or(&program), given.clone(), None, None, true, window))
            }
            "right" => Some(self.prepare_split(None, Axis::Row, 0.5, None, given.clone(), true, window)),
            "down" => Some(self.prepare_split(None, Axis::Column, 0.5, None, given.clone(), true, window)),
            _ => return error(format!("shell.run place is \"popup\", \"tab\", \"right\", \"down\" or \"background\", not {place:?}")),
        };
        if let Some(launch) = launch {
            let mut launch = match launch {
                Ok(launch) => launch,
                Err(why) => return error(why),
            };
            if let Err(why) = self.require_document(launch.machine.as_deref()) { return error(why); }
            if let LaunchTarget::Tab { automatic, .. } = &mut launch.target { *automatic = name.is_none(); }
            let line = Line { env: self.told(&launch.cwd, launch.machine.as_deref()), text: line };
            launch.argv = Some(line.starts(launch.machine.as_deref(), false, false).0);
            launch.line = Some(line);
            self.start_launch(launch, "shell.run", reply.take(), window, cx);
            return json!({ "ok": true });
        }
        let space = self.model.active_space().map(|s| s.id.clone());
        // Over a program of another machine, it runs there.
        let front = self.model.focused_pane().and_then(|pane| self.model.address_of(&pane));
        let machine = front.as_deref().map_or_else(|| space.as_deref().and_then(|s| self.machine_of(s)), |address| super::shared::on(address).map(str::to_owned));
        let follow = given.is_none();
        let folder = given.or_else(|| front.and_then(|address| self.cwds.get(&address).cloned())).unwrap_or_else(|| space.as_deref().map_or_else(home, |s| self.folder_for(s)));
        let env = self.told(&folder, machine.as_deref());
        if place == "background" {
            self.run_in_background(name.unwrap_or_else(|| line.clone()), Line { text: line, env }, folder, follow, machine, window, cx);
            return json!({ "ok": true });
        }
        if !matches!(self.popup, Popup::None) {
            // A key held down asks again and again.
            return if person { json!({ "ok": true }) } else { error("shell.run has a popup open already: close it first".into()) };
        }
        self.run_in_popup(args, Line { text: line, env }, folder, follow, machine, reply.take(), window, cx);
        json!({ "ok": true })
    }

    /// Over the tab, as `terminal.peek` shows one. It ends when it is closed, unless it was kept as a tab.
    #[allow(clippy::too_many_arguments)]
    fn run_in_popup(&mut self, args: &Value, line: Line, folder: String, follow: bool, machine: Option<String>, reply: Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) {
        let share = |key: &str| args.get(key).and_then(Value::as_f64).unwrap_or(0.8);
        let (width, height) = (share("width"), share("height"));
        let zoom = settings::zoom();
        let span = |v: f64, full: Pixels| if v <= 1.0 { full * v as f32 } else { settings::z(v as f32) };
        let view = window.viewport_size();
        let inside = size(span(width, view.width).min(view.width) - px(2.0), span(height, view.height) - px(PEEK_BAR * zoom + 2.0));
        let grid = crate::terminal::grid_size(inside, crate::terminal::cell_size(window));
        let (core, display) = (self.core.clone(), crate::terminal::initial_display(window));
        // Nobody brings back what was only over the tab, and no other window lists it: its label says so,
        // and whose it is. When this window dies, the next one ends it.
        let op = self.model.fresh_id("op");
        let labels = json!({ "apollo.by": "app", "apollo.op": op, (crate::mirror_sync::POPUP): json!(self.writer()).to_string() });
        let (tx, rx) = async_channel::bounded(1);
        self.popup = Popup::Starting(rx.clone());
        let for_person = reply.is_none();
        if for_person { self.start_begins(&op, window, cx); }
        let (called, machine) = (machine.clone().unwrap_or_default(), machine.map(|machine| self.sure(&machine)));
        // A thread of its own: a window that closes waits for it.
        std::thread::spawn(move || {
            let on = machine.as_deref();
            let _ = tx.send_blocking(run_following_folder(folder, follow, on, |cwd| {
                let run = |no_sh, cwd| {
                    let (argv, env) = line.starts(on, false, no_sh);
                    core.run_with(argv, cwd, labels.clone(), on, Some(grid), display.clone(), json!({ "env": env, "keep": false }))
                };
                match run(false, cwd.clone()) {
                    Err(e) if on.is_some() && crate::apc::error_data(&e, "cause") == Some("no_program") => run(true, cwd),
                    result => result,
                }
            }).map(|(address, cwd)| (crate::mirror::qualify(address.rsplit('/').next().unwrap_or_default(), on), cwd)).map_err(|e| {
                logs::error!("cannot start a person's command on {}: {}", logs::machine(on.unwrap_or_default()), logs::why(e.as_ref()));
                format!("{e:#}")
            }));
        });
        cx.spawn_in(window, async move |this, cx| {
            // None: the window closed meanwhile, and ended it.
            let Ok(result) = rx.recv().await else { return };
            let answer = this.update_in(cx, |this, window, cx| { let answer = match result {
                Ok((address, cwd)) => {
                    let shown = this.named_address(&address);
                    this.popup = Popup::Shows(address);
                    let Some(address) = shown else {
                        this.popup_closed(cx);
                        return json!({ "error": no_machine(&called) });
                    };
                    this.born.borrow_mut().insert(address.clone(), Instant::now());
                    if !cwd.is_empty() { this.cwds.insert(address.clone(), cwd); }
                    let mut spec = peek_spec(&address);
                    // A click beside it must not end what was typed there.
                    (spec["width"], spec["height"], spec["modal"]) = (width.into(), height.into(), true.into());
                    this.open_overlay(POPUP.into(), spec, window, cx);
                    json!({ "terminal": address })
                }
                Err(e) => {
                    this.popup = Popup::None;
                    if reply.is_none() && !this.draining { this.command_error("shell.run", &e, window, cx); }
                    json!({ "error": e })
                }
            };
            if for_person { this.start_ended(&op, answer["terminal"].as_str(), window, cx); }
            answer });
            if let (Some(reply), Ok(answer)) = (reply, answer) { let _ = reply.send(answer); }
        }).detach();
    }

    /// Whether the machine of its program is no longer one of the app's.
    pub(super) fn popup_is_gone(&self) -> bool { matches!(&self.popup, Popup::Shows(address) if self.named_address(address).is_none()) }

    fn has_place(&self, sure: &str) -> bool { self.named_address(sure).is_some_and(|address| self.model.pane_of(&address).is_some()) }

    /// Its overlay is gone: the program ends too, unless it has a pane now.
    pub(super) fn popup_closed(&mut self, cx: &mut Context<Self>) {
        if let Popup::Shows(address) = std::mem::take(&mut self.popup)
            && !self.has_place(&address)
        {
            self.kill(vec![self.named_address(&address).unwrap_or(address)], cx);
        }
    }

    /// Before the window ends: nobody would see it again.
    pub(super) fn end_popup(&mut self) {
        let address = match std::mem::take(&mut self.popup) {
            Popup::None => None,
            Popup::Shows(address) => Some(address),
            // What is about to start would run on unseen. If that takes longer, the next window ends it.
            Popup::Starting(started) => {
                let end = Instant::now() + Duration::from_secs(5);
                loop {
                    match started.try_recv() {
                        Err(async_channel::TryRecvError::Empty) if Instant::now() < end => std::thread::sleep(Duration::from_millis(10)),
                        result => break result.ok().and_then(Result::ok).map(|(address, _)| address),
                    }
                }
            }
        };
        if let Some(address) = address
            && !self.has_place(&address)
            && let Err(e) = self.core.call_timeout("terminal.kill", json!({ "terminal": address }), Duration::from_secs(2))
        {
            logs::debug!("cannot tell whether {} ended: {}", logs::terminal(&address), logs::why(e.as_ref()));
        }
    }

    /// Without a terminal. Only one that fails says so, once.
    #[allow(clippy::too_many_arguments)]
    fn run_in_background(&mut self, title: String, line: Line, folder: String, follow: bool, machine: Option<String>, window: &mut Window, cx: &mut Context<Self>) {
        let core = self.core.clone();
        let (tx, rx) = async_channel::bounded(1);
        // A thread of its own: it waits as long as the program runs.
        std::thread::spawn(move || {
            let on = machine.as_deref();
            let mut result = Value::Null;
            let started = run_following_folder(folder, follow, on, |cwd| {
                let mut run = |no_sh| {
                    let (argv, env) = line.starts(on, true, no_sh);
                    let params = json!({ "argv": argv, "cwd": cwd, "env": env, "on": on, "timeout": BACKGROUND.as_secs() });
                    result = core.call_timeout("machine.exec", params, BACKGROUND + Duration::from_secs(60))?;
                    Ok(String::new())
                };
                match run(false) {
                    Err(e) if on.is_some() && crate::apc::error_data(&e, "cause") == Some("no_program") => run(true),
                    result => result,
                }
            });
            let _ = tx.send_blocking(match started {
                Ok(_) => failure(&result),
                Err(e) => Some(format!("{e:#}")),
            });
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Some(why)) = rx.recv().await else { return };
            logs::error!("a person's command in the background did not end well");
            let _ = this.update_in(cx, |this, window, cx| if !this.draining {
                let short: String = title.chars().take(60).collect();
                this.error_notice(&format!("{short} failed"), &why, window, cx);
            });
        }).detach();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[::std::prelude::v1::test]
    fn a_failed_line_says_its_code_and_what_it_wrote_last() {
        let coded = |text: &str| base64::engine::general_purpose::STANDARD.encode(text);
        let result = |code: Value, out: &str, err: &str| json!({ "code": code, "stdout": coded(out), "stderr": coded(err), "timed_out": false });
        assert_eq!(failure(&result(json!(0), "", "a warning")), None);
        assert_eq!(failure(&result(json!(2), "log", "1\n2\n\n3\n4\n5\n6\n")).as_deref(), Some("Exit code 2\n2\n3\n4\n5\n6"));
        assert_eq!(failure(&result(json!(1), "only here", " \n")).as_deref(), Some("Exit code 1\nonly here"));
        let mut signal = result(Value::Null, "", "");
        signal["signal"] = json!(15);
        assert_eq!(failure(&signal).as_deref(), Some("Ended by signal 15"));
    }
}
