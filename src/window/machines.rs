//! The other machines, as commands: a key, the palette, a right-click and a script do the same.
//!
//! apollo-core knows a machine by a name in small letters, and can only add or forget one. Two
//! shared values add what people expect: `machines.names` keeps a name as it was typed, and
//! `machines.off` keeps how to reach a machine that was disconnected.
use super::*;

pub(crate) const NAMES: &str = "machines.names";
const OFF: &str = "machines.off";
const DIAL: Duration = Duration::from_secs(70);
const COPY: Duration = Duration::from_secs(600);

fn entries(key: &str) -> serde_json::Map<String, Value> {
    match mods::shared(key) {
        Some(Value::Object(map)) => map,
        _ => Default::default(),
    }
}

fn set_entry(key: &str, name: &str, value: Option<Value>) {
    let mut map = entries(key);
    let changed = match value {
        Some(value) => map.insert(name.to_owned(), value.clone()) != Some(value),
        None => map.remove(name).is_some(),
    };
    if changed { mods::set_shared(key.into(), Value::Object(map)); }
}

/// What a person calls a machine: the name as they typed it.
pub(crate) fn label(name: &str) -> String {
    entries(NAMES).get(name).and_then(Value::as_str).unwrap_or(name).to_owned()
}

/// A typed name as apollo-core takes it: small letters, and - for a space.
pub(crate) fn plain(typed: &str) -> String {
    typed.split_whitespace().collect::<Vec<_>>().join("-").to_lowercase()
}

/// Keeps how a name was typed, where it says more than apollo-core's own.
fn set_label(name: &str, typed: &str) {
    let typed = typed.split_whitespace().collect::<Vec<_>>().join(" ");
    set_entry(NAMES, name, (typed != name).then(|| json!(typed)));
}

/// Why apollo-core would refuse a name, or None. It says so itself, except while a machine is disconnected.
fn refused(name: &str) -> Option<&'static str> {
    let known = name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b"-_.".contains(&b));
    let bytes = name.as_bytes();
    let id = bytes.len() > 1 && bytes[0] == b't' && bytes[1].is_ascii_digit();
    (!known || id || !(1..=32).contains(&bytes.len()) || !bytes[0].is_ascii_alphanumeric())
        .then_some("use up to 32 letters, digits, spaces, - _ or . and start with a letter or digit; names like t7 are for terminals")
}

/// Disconnected machines, as `machines()` lists them, but for those `listed` has.
pub(super) fn disconnected(listed: impl Fn(&str) -> bool) -> impl Iterator<Item = Value> {
    entries(OFF).into_iter().filter(move |(name, _)| !listed(name)).map(|(name, how)| json!({
        "name": name, "layout": "unavailable", "connected": false, "since": how["since"], "off": true,
    }))
}

/// A machine that is listed again, by whatever way, is no longer disconnected. True when one was.
pub(super) fn returned(leaving: &mut HashMap<String, Instant>, listed: impl Fn(&str) -> bool) -> bool {
    // Listings that were on their way are in within seconds. A later one that still has it is right.
    leaving.retain(|name, left| listed(name) && left.elapsed() < Duration::from_secs(5));
    let back: Vec<_> = entries(OFF).into_iter().map(|(name, _)| name).filter(|name| listed(name) && !leaving.contains_key(name)).collect();
    for name in &back { set_entry(OFF, name, None); }
    !back.is_empty()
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

struct Failure { kind: String, message: String }

fn call(core: &Core, method: &str, params: Value) -> Result<Value, Failure> {
    core.call_timeout(method, params, DIAL).map_err(|e| Failure {
        kind: crate::apc::error_kind(&e).unwrap_or_default().to_owned(),
        message: format!("{e:#}"),
    })
}

/// Copies this computer's apollo-core there. Only the program can: the core has no call for it.
fn update(name: &str) -> Result<Value, Failure> {
    let failed = |message: String| Failure { kind: String::new(), message };
    let args = ["machine", "update", "--json", "--", name].map(str::to_owned);
    let (code, out, err) = mods::run_blocking("apc", &args, None, COPY).map_err(failed)?;
    let answer: Value = [&out, &err].into_iter().find_map(|text| serde_json::from_str(text.trim()).ok()).unwrap_or_default();
    if code == 0 { return Ok(answer); }
    Err(failed(answer.pointer("/error/message").and_then(Value::as_str).map_or_else(|| err.trim().to_owned(), str::to_owned)))
}

/// Finds a machine and forgets it. What it answers says how to reach it again.
fn disconnect(core: &Core, name: &str) -> Result<Value, Failure> {
    let list = call(core, "machine.list", json!({}))?;
    let machine = list["machines"].as_array().into_iter().flatten().find(|m| m["name"] == name).cloned()
        .ok_or_else(|| Failure { kind: "machine_unknown".into(), message: format!("no machine {name:?}") })?;
    call(core, "machine.rm", json!({ "machine": name }))?;
    Ok(json!({ "target": machine["target"], "via": machine["via"], "session": machine["session"], "since": model::now_ms() }))
}

/// Whether the setup dialog can get further than the core did: it asks what ssh asks, and installs.
fn can_set_up(failure: &Failure) -> bool {
    matches!(failure.kind.as_str(), "apc_missing" | "incompatible" | "needs_login") || failure.message.contains("Host key verification failed")
}

impl AppWindow {
    /// The agent a command is about: the one it names, else the focused terminal.
    pub(super) fn agent_arg(&self, args: &Value, window: &Window, cx: &App) -> Option<String> {
        Self::owned(args, "terminal").or_else(|| self.focused_terminal(window, cx).map(|t| t.address.clone())).or_else(|| self.model.address_of(&self.model.focused_pane()?))
    }

    /// Where an agent's name is kept, and what it is now: its tab's while it is alone in a named
    /// one, as the agents list reads it, else its pane's.
    pub(super) fn agent_name(&self, terminal: &str) -> Option<(&'static str, String, String)> {
        let pane = self.model.pane_of(terminal)?;
        let tab = self.model.tab_of(&pane)?;
        let agents = model::addresses(&tab.root).iter().filter(|a| self.model.status(a).is_some()).count();
        let title = tab.root.find(&pane)?.title.clone().unwrap_or_default();
        if agents < 2 && !tab.name.is_empty() { return Some(("tab.rename", tab.id.clone(), tab.name.clone())); }
        Some(("pane.rename", pane, title))
    }

    /// The machine a command is about, as apollo-core calls it.
    fn machine_arg(&self, args: &Value) -> Result<String, String> {
        let known: std::collections::BTreeSet<String> = self.documents.keys().filter(|name| !name.is_empty()).cloned().chain(entries(OFF).into_iter().map(|(name, _)| name)).collect();
        if !args["machine"].is_null() && !args["machine"].is_string() { return Err("machine is a name, in quotes".into()); }
        if let Some(asked) = Self::arg(args, "machine").filter(|m| !m.trim().is_empty()) {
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
        let off = entries(OFF).get(&machine).cloned();
        let target = machine.clone();
        match name {
            "machine.connect" => {
                if let Some(how) = off {
                    let mut params = json!({ "name": machine, "session": how["session"] });
                    params[if how["via"] == true { "via" } else { "target" }] = how["target"].clone();
                    self.machine_job(name, machine, reply, move |core| call(core, "machine.add", params), move |this, result, window, cx| {
                        match result {
                            Ok(_) => { set_entry(OFF, &target, None); this.publish(cx); }
                            Err(failure) if person && can_set_up(failure) && how["via"] != true => {
                                return Some(this.machine_dialog(json!({ "tab": "ssh", "connect": { "name": target, "target": how["target"], "session": how["session"] } }), window, cx));
                            }
                            Err(_) => {}
                        }
                        None
                    }, window, cx);
                } else {
                    self.machine_job(name, machine, reply, move |core| {
                        let view = call(core, "machine.connect", json!({ "machine": target }))?;
                        if view["state"] == "connected" { return Ok(view); }
                        let state = view["state"].as_str().unwrap_or("unreachable");
                        Err(Failure { kind: state.into(), message: view["why"].as_str().map_or_else(|| format!("{target} is {}", state.replace('_', " ")), str::to_owned) })
                    }, {
                        let machine = self.machine_arg(args).unwrap_or_default();
                        move |this, result, window, cx| match result {
                            Err(failure) if person && failure.kind == "needs_login" => Some(this.machine_dialog(json!({ "login": machine }), window, cx)),
                            // What it takes to connect: a core this one can talk to.
                            Err(failure) if person && failure.kind == "needs_update" => Some(this.machine_command("machine.update", &json!({ "machine": machine }), true, &mut None, window, cx)),
                            _ => None,
                        }
                    }, window, cx);
                }
            }
            "machine.disconnect" => {
                if off.is_some() { return json!({ "ok": true }); }
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |core| disconnect(core, &machine) }, move |this, result, _, cx| {
                    if let Ok(how) = result {
                        this.machines_leaving.insert(target.clone(), Instant::now());
                        set_entry(OFF, &target, Some(how.clone()));
                        this.publish(cx);
                    }
                    None
                }, window, cx);
            }
            "machine.rename" => {
                let Some(typed) = Self::owned(args, "name") else {
                    if !person { return json!({ "error": "machine.rename needs name" }); }
                    return self.machine_dialog(json!({ "rename": machine, "target": off.map(|how| how["target"].clone()) }), window, cx);
                };
                let new = plain(&typed);
                if new.is_empty() { return json!({ "error": "machine.rename needs name" }); }
                // apollo-core does not know the disconnected ones, and would give their names away.
                if new != machine && (self.documents.contains_key(&new) || entries(OFF).contains_key(&new)) { return json!({ "error": format!("another machine is already called {new}") }); }
                if new == machine {
                    set_label(&machine, &typed);
                } else if let Some(how) = off {
                    if let Some(why) = refused(&new) { return json!({ "error": why }); }
                    // What was open there, and its spaces' colors, are kept under its name.
                    self.initial_view = self.initial_view.as_ref().map(|view| view.renamed(&machine, &new));
                    recolor(|name| (name == machine).then_some(new.as_str()));
                    set_entry(OFF, &machine, None);
                    set_entry(OFF, &new, Some(how));
                    set_entry(NAMES, &machine, None);
                    set_label(&new, &typed);
                } else {
                    let params = json!({ "machine": machine, "new_name": new });
                    self.machine_job(name, machine, reply, move |core| call(core, "machine.rename", params), move |_, result, _, _| {
                        if result.is_ok() { set_entry(NAMES, &target, None); set_label(&new, &typed); }
                        None
                    }, window, cx);
                }
                self.publish(cx);
            }
            "machine.update" => {
                if off.is_some() { return json!({ "error": format!("{} is disconnected", label(&machine)) }); }
                if person { self.layout_notice("Updating apollo-core", &format!("On {}. Its terminals keep running.", label(&machine)), window, cx); }
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |_| update(&machine) }, move |this, result, window, cx| {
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
                    self.confirm(&format!("Remove {}?", label(&machine)), "Its terminals keep running there. Add it again to see them.", "machine.remove", json!({ "machine": machine, "confirmed": true }), window, cx);
                    return json!({ "ok": true });
                }
                if off.is_some() {
                    set_entry(OFF, &machine, None);
                    set_entry(NAMES, &machine, None);
                    self.publish(cx);
                    return json!({ "ok": true });
                }
                self.machine_job(name, machine, reply, { let machine = target.clone(); move |core| call(core, "machine.rm", json!({ "machine": machine })) }, move |_, result, _, _| {
                    if result.is_ok() { set_entry(NAMES, &target, None); }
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
        self.machine_job("agent.interrupt", terminal.clone(), reply, move |core| call(core, "terminal.interrupt", json!({ "terminal": terminal, "timeout": 1 })), |_, _, _, _| None, window, cx);
        json!({ "ok": true })
    }

    /// Does `work` off the UI thread, then `then` in the window. What went wrong is the answer to a
    /// script, and a notice for the person, unless `then` takes care of it.
    #[allow(clippy::too_many_arguments)]
    fn machine_job(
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
                    Ok(value) => value,
                    Err(failure) => {
                        tracing::warn!("{name} {machine}: {}", failure.message);
                        if reply.is_none() && !this.draining {
                            let what = match name.as_str() {
                                "machine.connect" => "connect to", "machine.disconnect" => "disconnect", "machine.rename" => "rename",
                                "machine.update" => "update apollo-core on", "machine.remove" => "remove", "agent.interrupt" => "interrupt", _ => "add",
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
