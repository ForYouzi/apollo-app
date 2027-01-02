//! The other machines, as commands: a key, the palette, a right-click and a script do the same.
//!
//! apollo-core knows a machine by a name in small letters. The shared value `machines.names` keeps
//! a name as it was typed.
use super::*;

pub(crate) const NAMES: &str = "machines.names";
const DIAL: Duration = Duration::from_secs(70);
/// The core copies for an hour at most, and goes on with it when nobody waits.
const COPY: Duration = Duration::from_secs(3700);

fn names() -> serde_json::Map<String, Value> {
    match mods::shared(NAMES) {
        Some(Value::Object(map)) => map,
        _ => Default::default(),
    }
}

/// What a person calls a machine: the name as they typed it.
pub(crate) fn label(name: &str) -> String {
    names().get(name).and_then(Value::as_str).unwrap_or(name).to_owned()
}

/// A typed name as apollo-core takes it: small letters, and - for a space.
pub(crate) fn plain(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase()
}

/// Keeps how a name was typed, where it says more than apollo-core's own. Empty forgets it.
fn set_label(name: &str, typed: &str) {
    let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut map = names();
    let changed = if typed.is_empty() || typed == name { map.remove(name).is_some() } else { map.insert(name.to_owned(), json!(typed)) != Some(json!(typed)) };
    if changed { mods::set_shared(NAMES.into(), Value::Object(map)); }
}

/// The machines a person disconnected, of a listing: the core keeps them, and does not dial them.
pub(super) fn disconnected<'a>(machines: impl Iterator<Item = &'a Value>) -> std::collections::BTreeMap<String, Value> {
    machines.filter(|m| m["state"] == "disconnected").filter_map(|m| Some((m["name"].as_str()?.to_owned(), m.clone()))).collect()
}

/// One line when a machine of a listing comes, goes or can't be used.
pub(super) fn tell<'a>(machines: impl Iterator<Item = &'a Value>) {
    for machine in machines {
        let (Some(name), Some(state)) = (machine["name"].as_str(), machine["state"].as_str().filter(|s| *s != "connecting")) else { continue };
        let now = format!("machine {name}: {state}");
        if logs::began(&now) {
            logs::ended(&format!("machine {name}"));
            logs::began(&now);
            logs::info!("{}: {}", logs::machine(name), logs::word(state));
        }
    }
}

/// Spaces keep their colors when their machine gets another name: `now` gives it.
pub(super) fn recolor<'a>(now: impl Fn(&str) -> Option<&'a str>) {
    let Some(Value::Object(colors)) = mods::shared("space.colors") else { return };
    let renamed: serde_json::Map<_, _> = colors.iter().map(|(id, color)| {
        let to = id.split_once('/').and_then(|(machine, rest)| Some(format!("{}/{rest}", now(machine)?)));
        (to.unwrap_or_else(|| id.clone()), color.clone())
    }).collect();
    if renamed != colors { mods::set_shared("space.colors".into(), Value::Object(renamed)); }
}

pub(super) struct Failure { pub(super) kind: String, pub(super) message: String }

pub(super) fn call(core: &Core, method: &str, params: Value) -> Result<Value, Failure> {
    core.call_timeout(method, params, DIAL).map_err(|e| Failure {
        kind: crate::apc::error_kind(&e).unwrap_or_default().to_owned(),
        message: format!("{e:#}"),
    })
}

/// Copies this computer's apollo-core there. The machine's record says how far it is.
fn update(core: &Core, name: &str) -> Result<Value, Failure> {
    core.call_timeout("machine.update", json!({ "machine": name }), COPY).map_err(|e| Failure {
        kind: String::new(),
        message: e.downcast_ref::<crate::apc::RpcError>().and_then(|e| e.0["message"].as_str()).map_or_else(|| format!("{e:#}"), str::to_owned),
    })
}

/// Dials a machine, also one that was disconnected. Not connected is a failure, of the kind `state` says.
fn connect(core: &Core, name: &str) -> Result<Value, Failure> {
    let view = call(core, "machine.connect", json!({ "machine": name }))?;
    if view["state"] == "connected" { return Ok(view); }
    let state = view["state"].as_str().unwrap_or("unreachable");
    Err(Failure { kind: state.into(), message: view["why"].as_str().map_or_else(|| format!("{name} is {}", state.replace('_', " ")), str::to_owned) })
}

/// Whether the setup dialog can get further than the core did: it asks what ssh asks, and installs.
fn can_set_up(failure: &Failure) -> bool {
    matches!(failure.kind.as_str(), "needs_update" | "needs_login") || ["Host key verification failed", "apc is not installed on "].iter().any(|why| failure.message.contains(why))
}

impl AppWindow {
    /// The machine a command is about, as apollo-core calls it.
    fn machine_arg(&self, args: &Value) -> Result<String, String> {
        let known: std::collections::BTreeSet<String> = self.documents.keys().filter(|name| !name.is_empty()).cloned().chain(self.machines_off.keys().cloned()).collect();
        if !args["machine"].is_null() && !args["machine"].is_string() { return Err("machine is a name, in quotes".into()); }
        if let Some(asked) = Self::arg(args, "machine").filter(|m| !m.trim().is_empty()) {
            // A notice keeps its id.
            if let Some(name) = self.machine_names.get(asked).filter(|name| known.contains(*name)) { return Ok(name.clone()); }
            return known.get(asked).or_else(|| known.get(&plain(asked))).cloned().ok_or_else(|| format!("no machine {asked:?}; known: {}", known.iter().cloned().collect::<Vec<_>>().join(", ")));
        }
        if let Some(shown) = self.model.active_space().and_then(|s| s.machine.clone()).filter(|m| known.contains(m)) { return Ok(shown); }
        let mut known = known.into_iter();
        match (known.next(), known.next()) {
            (Some(only), None) => Ok(only),
            (None, _) => Err("there is no other machine: add one with machine.add".into()),
            (Some(a), Some(b)) => Err(format!("which machine? Pass machine: {}", [a, b].into_iter().chain(known).collect::<Vec<_>>().join(", "))),
        }
    }

    fn machine_dialog(&mut self, props: Value, window: &mut Window, cx: &mut Context<Self>) -> Value {
        self.open_overlay(mods::new_overlay_id(), json!({ "mod": "machine-add", "kind": "dialog", "width": 620, "modal": true, "props": props }), window, cx);
        json!({ "ok": true })
    }

    pub(super) fn machine_command(&mut self, name: &str, args: &Value, person: bool, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        if name == "machine.add" {
            let target = Self::owned(args, "target").filter(|t| !t.trim().is_empty());
            if person { return self.machine_dialog(json!({ "tab": "ssh", "address": target }), window, cx); }
            let Some(target) = target else { return json!({ "error": "machine.add needs target: how ssh reaches it, such as user@host" }) };
            self.machine_job(name, target.clone(), reply, move |core| call(core, "machine.add", json!({ "target": target })), |_, _, _, _| None, window, cx);
            return json!({ "ok": true });
        }
        let machine = match self.machine_arg(args) {
            Ok(machine) => machine,
            Err(error) => return json!({ "error": error }),
        };
        let off = self.machines_off.get(&machine).cloned();
        let target = machine.clone();
        match name {
            "machine.connect" => {
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |core| connect(core, &machine) }, move |this, result, window, cx| {
                    let Err(failure) = result else { return None };
                    if !person { return None; }
                    match (failure.kind.as_str(), off) {
                        (_, Some(how)) if how["via"] == true || how["network"] == true => None,
                        (_, Some(how)) if can_set_up(failure) => Some(this.machine_dialog(json!({ "tab": "ssh", "connect": { "name": target, "target": how["target"] } }), window, cx)),
                        ("needs_login", _) => Some(this.machine_dialog(json!({ "login": target }), window, cx)),
                        // What it takes to connect: a core this one can talk to.
                        ("needs_update", _) => Some(this.machine_command("machine.update", &json!({ "machine": target }), true, &mut None, window, cx)),
                        _ => None,
                    }
                }, window, cx);
            }
            "machine.disconnect" => {
                if off.is_some() { return json!({ "ok": true }); }
                self.machine_job(name, machine, reply, move |core| call(core, "machine.disconnect", json!({ "machine": target })), |_, _, _, _| None, window, cx);
            }
            "machine.rename" => {
                let Some(typed) = Self::owned(args, "name") else {
                    if !person { return json!({ "error": "machine.rename needs name" }); }
                    return self.machine_dialog(json!({ "rename": machine, "target": off.map(|how| how["target"].clone()) }), window, cx);
                };
                let new = plain(&typed);
                if new.is_empty() { return json!({ "error": "machine.rename needs name" }); }
                if new != machine && (self.documents.contains_key(&new) || self.machines_off.contains_key(&new)) { return json!({ "error": format!("another machine is already called {new}") }); }
                if new == machine {
                    set_label(&machine, &typed);
                } else {
                    let params = json!({ "machine": machine, "new_name": new });
                    self.machine_job(name, machine, reply, move |core| call(core, "machine.rename", params), move |_, result, _, _| {
                        if result.is_ok() { set_label(&target, ""); set_label(&new, &typed); }
                        None
                    }, window, cx);
                }
                self.publish(cx);
            }
            "machine.update" => {
                if off.is_some() { return json!({ "error": format!("{} is disconnected", label(&machine)) }); }
                if person { self.layout_notice("Updating apollo-core", &format!("On {}. Its terminals keep running.", label(&machine)), window, cx); }
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |core| update(core, &machine) }, move |this, result, window, cx| {
                    if let Ok(answer) = result && person {
                        let version = answer["version"].as_str().map(|v| format!("{v} on ")).unwrap_or_default();
                        this.layout_notice("Updated apollo-core", &format!("{version}{}. Its terminals kept running.", label(&target)), window, cx);
                    }
                    None
                }, window, cx);
            }
            "machine.remove" => {
                if args["confirmed"] != true {
                    if !person { return json!({ "error": "machine.remove forgets how to reach it: pass confirmed: true" }); }
                    // A member of the person's network is let in by an invite alone.
                    let detail = if mods::machine_record(&machine)["network"] == true { "This device will need a new invite to rejoin." } else { "Its terminals keep running there. Add it again to see them." };
                    self.confirm(&format!("Remove {}?", label(&machine)), detail, "machine.remove", json!({ "machine": self.sure(&machine), "confirmed": true }), window, cx);
                    return json!({ "ok": true });
                }
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |core| call(core, "machine.rm", json!({ "machine": machine })) }, move |_, result, _, _| {
                    if result.is_ok() { set_label(&target, ""); }
                    None
                }, window, cx);
            }
            _ => return json!({ "error": format!("unknown command {name:?}") }),
        }
        json!({ "ok": true })
    }

    /// Presses an agent's stop key, and says whether the core could.
    pub(super) fn agent_interrupt(&mut self, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) -> Value {
        let Some(terminal) = self.agent_arg(args, window, cx).filter(|t| self.live.contains_key(t)) else { return json!({ "error": "no agent to interrupt" }) };
        // Core only guesses the key where nobody says it.
        let key = self.agent_kind(&terminal).map(|_| "esc");
        self.machine_job("agent.interrupt", terminal.clone(), reply, move |core| call(core, "terminal.interrupt", json!({ "terminal": terminal, "key": key, "timeout": 1 })), |_, _, _, _| None, window, cx);
        json!({ "ok": true })
    }

    pub(super) fn start_waiting(&mut self, terminal: String, params: Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, window: &mut Window, cx: &mut Context<Self>) {
        self.machine_job("terminal.start_again", terminal, reply, move |core| call(core, "terminal.recover", params), |_, _, _, _| None, window, cx);
    }

    /// Does `work` off the UI thread, then `then` in the window. What went wrong is the answer to a
    /// script, and a notice for the person, unless `then` takes care of it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn machine_job(
        &mut self, name: &str, machine: String, reply: &mut Option<std::sync::mpsc::Sender<Value>>,
        work: impl FnOnce(&Core) -> Result<Value, Failure> + Send + 'static,
        then: impl FnOnce(&mut Self, &Result<Value, Failure>, &mut Window, &mut Context<Self>) -> Option<Value> + 'static,
        window: &mut Window, cx: &mut Context<Self>,
    ) {
        let (core, name, reply) = (self.core.clone(), name.to_owned(), reply.take());
        let job = cx.background_executor().spawn(async move { work(&core) });
        cx.spawn_in(window, async move |this, cx| {
            let result = job.await;
            let answer = this.update_in(cx, |this, window, cx| {
                let handled = then(this, &result, window, cx);
                match result {
                    _ if handled.is_some() => handled.unwrap(),
                    Ok(value) => {
                        if name == "machine.update" { logs::info!("apollo-core on {} is updated", logs::machine(&machine)); }
                        value
                    }
                    Err(failure) => {
                        // What a new one is reached with was typed.
                        let on = match name.as_str() { "machine.add" => "a new machine".into(), "agent.interrupt" | "terminal.clear" | "terminal.history" | "terminal.start_again" => logs::terminal(&machine), _ => logs::machine(&machine) };
                        logs::error!("{name} failed for {on}: {}", if failure.kind.is_empty() { "no reason given" } else { logs::word(&failure.kind) });
                        if reply.is_none() && !this.draining {
                            let what = match name.as_str() {
                                "machine.connect" => "connect to", "machine.disconnect" => "disconnect", "machine.rename" => "rename",
                                "machine.update" => "update apollo-core on", "machine.remove" => "remove", "agent.interrupt" => "interrupt", "terminal.start_again" => "start",
                                "terminal.clear" => "empty", "terminal.history" => "open the history of", _ => "add",
                            };
                            this.error_notice(&format!("Couldn't {what} {}", label(&machine)), &failure.message, window, cx);
                        }
                        json!({ "error": failure.message })
                    }
                }
            }).unwrap_or_else(|_| json!({ "error": "the window closed" }));
            if let Some(reply) = reply { let _ = reply.send(answer); }
        }).detach();
    }
}
