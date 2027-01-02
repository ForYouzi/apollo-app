//! Tells the other windows, Apollo TUI's too, that this one is open and which terminals it shows: a
//! client gives its own size only to those that nobody else looks at. Of all windows one rings when
//! an agent needs the person.
//!
//! Each window has an ephemeral document `apollo.window.<id>`, renewed while it is open: in the core
//! here with every terminal it shows, and in the core of each machine it shows a terminal of or knows an
//! agent on, where the windows of other computers find it. A core takes those only from clients of its own, so that
//! one goes over a line of its own.
use super::*;

use std::sync::atomic::AtomicBool;

const RENEWED: Duration = Duration::from_secs(20);
const LASTS_MS: u64 = 60_000;
/// For so long an alert waits for the line over which the windows decide who rings. Then it rings anyway:
/// better twice than never.
const NO_LINE: Duration = Duration::from_secs(30);
/// The windows that lost a core come back one after the other: who is there first waits so long for the
/// documents of the others.
const SETTLES: Duration = Duration::from_secs(2);

#[derive(Default)]
pub(super) struct Presence {
    id: Option<String>,
    used_ms: u64,
    /// By machine; "" is this one.
    places: HashMap<String, Place>,
    /// The window closes: only its goodbye is still written.
    over: Arc<AtomicBool>,
}

/// The document of this window in one core.
#[derive(Default)]
struct Place {
    /// The line to another machine.
    line: Option<Arc<Core>>,
    /// How far its clock is ahead of the one here.
    ahead_ms: i64,
    failures: u32,
    again: Option<Instant>,
    version: u64,
    /// What was written, or is being written.
    told: Option<(Vec<String>, bool, bool, Vec<String>)>,
    at: Option<Instant>,
    /// Since when this core has the document.
    since: Option<Instant>,
    busy: bool,
}

fn name(id: &str) -> String { format!("apollo.window.{id}") }

/// The version it has now. Only this window writes it, but a core that restarted has forgotten it. Once
/// it is `over`, nothing comes after the goodbye.
fn write(core: &Core, id: &str, version: u64, value: &Value, timeout: Duration, over: &AtomicBool) -> anyhow::Result<u64> {
    let set = |version: u64| {
        if over.load(std::sync::atomic::Ordering::SeqCst) { anyhow::bail!("the window is closed"); }
        core.call_timeout("doc.set", json!({ "name": name(id), "ephemeral": true, "version": version, "value": value }), timeout)
    };
    let answer = match set(version) {
        Err(e) if crate::apc::error_kind(&e) == Some("conflict") => {
            let now = core.call_timeout("doc.get", json!({ "name": name(id) }), timeout)?;
            set(now["version"].as_u64().unwrap_or_default())?
        }
        answer => answer?,
    };
    Ok(answer["version"].as_u64().unwrap_or_default())
}

/// The documents of the other windows, by their names. A core that doesn't answer knows of none.
fn others(core: &Core, own: &str) -> Vec<(String, Value)> {
    let short = Duration::from_secs(2);
    let list = core.call_timeout("doc.list", json!({ "prefix": name("") }), short).unwrap_or_default();
    list["docs"].as_array().into_iter().flatten().filter_map(|doc| doc["name"].as_str()).filter(|name| *name != own)
        .filter_map(|name| Some((name.to_owned(), core.call_timeout("doc.get", json!({ "name": name }), short).ok()?["value"].clone()))).collect()
}

/// Whether the window that has this focus, was used then and has this document rings for an agent of this
/// kind: the one in use does, else the one that was used last, else the last by name, as Apollo TUI has it.
/// One that does nothing for it leaves it to the others.
fn rings(mine: (bool, u64, &str), others: &[(String, Value)], now_ms: u64, kind: Option<&str>) -> bool {
    let is_off = |w: &Value| w["rings"] == false || w["off_for"].as_array().into_iter().flatten().filter_map(Value::as_str).any(|off| kind.is_some_and(|kind| off.eq_ignore_ascii_case(kind)));
    !others.iter().filter(|(_, w)| !is_off(w) && w["expires_ms"].as_u64().is_some_and(|end| end > now_ms))
        .any(|(name, w)| (w["focused"] == true, w["used_ms"].as_u64().unwrap_or_default(), name.as_str()) > mine)
}

fn there(ms: u64, ahead_ms: i64) -> u64 { ms.saturating_add_signed(ahead_ms) }

impl AppWindow {
    /// Writes what this window shows, at once when that changed, else now and then.
    pub(super) fn tell_presence(&mut self, window: &Window, cx: &mut Context<Self>) {
        // A tab that a drag only passes is not what the person works in.
        if self.is_peeking() { return; }
        // A stand-in without an id is no core.
        if self.draining || !self.core.hello["core"]["id"].is_string() { return; }
        let mut shows = if window.is_visible() { self.visible_addresses() } else { Vec::new() };
        shows.sort();
        shows.dedup();
        if self.window_active { self.presence.used_ms = model::now_ms(); }
        // It can be the one that rings for an agent there, also for one that it doesn't show now.
        let agents = self.live.keys().filter(|a| self.model.status(a).is_some());
        let machines: BTreeSet<String> = shows.iter().chain(agents).filter_map(|a| shared::on(a)).chain([""]).map(str::to_owned).collect();
        // One that isn't shown any more hears that, and its line ends when nothing was new for a while.
        self.presence.places.retain(|machine, place| machines.contains(machine) || place.busy || place.at.is_some_and(|at| at.elapsed() < RENEWED));
        for machine in &machines { self.presence.places.entry(machine.clone()).or_default(); }
        for machine in self.presence.places.keys().cloned().collect::<Vec<_>>() {
            let shows = if machine.is_empty() { shows.clone() } else {
                shows.iter().filter(|a| shared::on(a) == Some(&machine)).map(|a| crate::mirror::local(a, Some(&machine)).to_owned()).collect()
            };
            let wanted = machines.contains(&machine);
            self.tell_place(machine, shows, wanted, cx);
        }
    }

    fn tell_place(&mut self, machine: String, shows: Vec<String>, wanted: bool, cx: &mut Context<Self>) {
        let id = self.presence.id.get_or_insert_with(|| self.model.fresh_id("app")).clone();
        let (loud, off_for) = self.alerts();
        let (now, used_ms, over) = ((shows, self.window_active, loud, off_for), self.presence.used_ms, self.presence.over.clone());
        let reachable = self.documents.get(&machine).is_some_and(|slot| slot.connected);
        let Some(place) = self.presence.places.get_mut(&machine) else { return };
        if place.line.as_ref().is_some_and(|line| line.gone()) {
            place.lost();
        }
        if place.busy || place.told.as_ref() == Some(&now) && place.at.is_some_and(|at| at.elapsed() < RENEWED) { return; }
        let core = if machine.is_empty() { self.core.clone() } else if let Some(line) = &place.line { line.clone() } else {
            if !wanted || !reachable || place.again.is_some_and(|again| Instant::now() < again) { return; }
            place.busy = true;
            return self.open_line(machine, cx);
        };
        let ms = |ms| there(ms, place.ahead_ms);
        let value = json!({ "shows": now.0, "focused": now.1, "rings": now.2, "off_for": now.3, "used_ms": ms(used_ms), "expires_ms": ms(model::now_ms() + LASTS_MS) });
        (place.told, place.at, place.busy) = (Some(now), Some(Instant::now()), true);
        let version = place.version;
        cx.spawn(async move |this, cx| {
            let written = cx.background_executor().spawn(async move { write(&core, &id, version, &value, Duration::from_secs(5), &over) }).await;
            let now = cx.background_executor().now();
            let _ = this.update(cx, |this, _| {
                let Some(place) = this.presence.places.get_mut(&machine) else { return };
                place.busy = false;
                match written {
                    Ok(version) => {
                        (place.version, place.failures) = (version, 0);
                        place.since.get_or_insert(now);
                    }
                    // The next look writes it again, to another machine over a new line.
                    Err(e) => {
                        place.lost();
                        logs::debug!("other windows of {} do not hear of this one: {}", logs::machine(&machine), logs::why(e.as_ref()));
                    }
                }
            });
        }).detach();
    }

    fn open_line(&mut self, machine: String, cx: &mut Context<Self>) {
        cx.spawn(async move |this, cx| {
            let to = machine.clone();
            let line = cx.background_executor().spawn(async move { Core::connect_on(&to) }).await;
            let _ = this.update(cx, |this, _| {
                let Some(place) = this.presence.places.get_mut(&machine) else { return };
                place.busy = false;
                match line {
                    Ok(line) => {
                        place.ahead_ms = line.hello["now_ms"].as_u64().map_or(0, |now| now as i64 - model::now_ms() as i64);
                        (place.line, place.version) = (Some(line), 0);
                    }
                    Err(e) => {
                        logs::debug!("no line of its own to {}: {}", logs::machine(&machine), logs::why(e.as_ref()));
                        place.pause();
                    }
                }
                // What it shows is written with the next look.
            });
        }).detach();
    }

    /// Whether an alert of this window can be heard or seen outside it, and the kinds of agents for
    /// which none can.
    fn alerts(&self) -> (bool, Vec<String>) {
        let (sounds, seen) = (&settings::get().sounds, self.person.notifications == settings::NotificationDelivery::System);
        (seen || sounds.on_for(None), if seen { Vec::new() } else { sounds.off_for.clone() })
    }

    /// Does it unless another window, which can be Apollo TUI's, rings for the same alert of this agent. The
    /// clients of the core that has the agent decide that: others don't hear of it. While there is no line
    /// to it, or a new one, the alert waits, and is dropped when the agent is no longer what it was about.
    pub(super) fn if_it_rings(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>, ring: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if !self.core.hello["core"]["id"].is_string() { return ring(self, window, cx); }
        let (agent, about) = (agent.to_owned(), self.model.status(agent).map(str::to_owned));
        cx.spawn_in(window, async move |this, cx| {
            let mut waited = Duration::ZERO;
            let (core, ahead_ms, kind, own) = loop {
                let now = cx.background_executor().now();
                let asks = this.update(cx, |this, _| {
                    let machine = shared::on(&agent);
                    let place = this.presence.places.get(machine.unwrap_or("")).filter(|place| place.since.is_some_and(|since| now.duration_since(since) >= SETTLES))?;
                    let core = if machine.is_none() { this.core.clone() } else { place.line.clone().filter(|line| !line.gone())? };
                    let ahead_ms = place.ahead_ms;
                    Some((core, ahead_ms, this.agent_kind(&agent), name(this.presence.id.as_deref()?)))
                });
                match asks {
                    Err(_) => return,
                    Ok(Some(asks)) => break asks,
                    Ok(None) if waited >= NO_LINE => { let _ = this.update_in(cx, ring); return; }
                    Ok(None) => {}
                }
                let step = Duration::from_millis(250);
                cx.background_executor().timer(step).await;
                waited += step;
                if !this.update(cx, |this, _| this.model.status(&agent) == about.as_deref()).unwrap_or_default() { return; }
            };
            let (others, own) = cx.background_executor().spawn(async move { (others(&core, &own), own) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let mine = (this.window_active, there(this.presence.used_ms, ahead_ms), own.as_str());
                if rings(mine, &others, there(model::now_ms(), ahead_ms), kind.as_deref()) { ring(this, window, cx); }
            });
        }).detach();
    }

    /// The core here is another one now, which knows no window yet.
    pub(super) fn presence_again(&mut self) { if let Some(place) = self.presence.places.get_mut("") { place.lost(); } }

    /// The window closes: the others need not wait until its documents are too old.
    pub(super) fn end_presence(&mut self) {
        let Some(id) = self.presence.id.take() else { return };
        self.presence.over.store(true, std::sync::atomic::Ordering::SeqCst);
        for (machine, place) in std::mem::take(&mut self.presence.places) {
            let Some(core) = (if machine.is_empty() { Some(self.core.clone()) } else { place.line }) else { continue };
            let _ = write(&core, &id, place.version, &Value::Null, Duration::from_secs(1), &AtomicBool::new(false));
        }
    }
}

#[cfg(test)]
impl Presence {
    /// This window as `id`, which knows a machine, with a line to it or without.
    pub(super) fn set_up(&mut self, id: &str, machine: &str, line: Option<Arc<Core>>, since: Instant) {
        self.id = Some(id.into());
        self.places.insert(machine.into(), Place { since: line.is_some().then_some(since), line, at: Some(Instant::now()), again: Some(Instant::now() + Duration::from_secs(60)), ..Place::default() });
    }
}

impl Place {
    /// It hears nothing: the next look tells it again. Its line may be dead without a word.
    fn lost(&mut self) {
        (self.told, self.since) = (None, None);
        if self.line.take().is_some() { self.pause(); }
    }

    fn pause(&mut self) {
        self.again = Some(Instant::now() + reconnect_wait(Some(""), self.failures).0);
        self.failures += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{AtomicBool, Duration, Place, rings, write};
    use serde_json::{Value, json};

    #[test]
    fn one_window_rings() {
        let window = |focused: bool, used: u64, more: Value| {
            let mut w = json!({ "shows": [], "focused": focused, "used_ms": used, "expires_ms": 100 });
            w.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            w
        };
        let named = |others: &[Value]| others.iter().map(|w| ("apollo.window.b".to_owned(), w.clone())).collect::<Vec<_>>();
        let rings = |mine: (bool, u64), others: &[Value], now_ms, kind| rings((mine.0, mine.1, "apollo.window.a"), &named(others), now_ms, kind);
        let on = |mine, others: &[Value]| rings(mine, others, 50, Some("codex"));
        assert!(on((false, 0), &[]));
        assert!(!on((false, 9), &[window(true, 1, json!({}))]), "the one in use");
        assert!(on((true, 1), &[window(false, 9, json!({}))]));
        assert!(!on((false, 1), &[window(false, 2, json!({}))]), "the one used last");
        assert!(on((false, 2), &[window(false, 1, json!({}))]));
        assert!(!on((false, 2), &[window(false, 2, json!({}))]), "else the last by name, in every window");
        assert!(super::rings((false, 2, "apollo.window.c"), &named(&[window(false, 2, json!({}))]), 50, None));
        assert!(on((false, 1), &[window(true, 9, json!({ "rings": false }))]), "its alerts are off");
        let off = window(true, 9, json!({ "rings": true, "off_for": ["Codex"] }));
        assert!(on((false, 1), std::slice::from_ref(&off)), "it does nothing for this kind");
        assert!(!rings((false, 1), std::slice::from_ref(&off), 50, Some("claude")) && !rings((false, 1), &[off], 50, None));
        assert!(on((false, 1), &[window(true, 9, json!({ "expires_ms": 50 })), json!(null)]), "it is gone");
    }

    #[test]
    fn a_line_that_failed_is_opened_again_later() {
        let mut place = Place { line: Some(crate::apc::offline()), told: Some(Default::default()), ..Place::default() };
        place.lost();
        assert!(place.line.is_none() && place.told.is_none() && place.again.is_some() && place.failures == 1);
        // The core here has its own way back.
        let mut here = Place { told: Some(Default::default()), ..Place::default() };
        here.lost();
        assert!(here.told.is_none() && here.again.is_none());
    }

    /// The window closes while its document is written: core says no to that, and then has the goodbye.
    #[test]
    fn nothing_is_written_after_the_goodbye() {
        let over = std::sync::Arc::new(AtomicBool::new(false));
        let (closes, writes) = (over.clone(), std::sync::Arc::new(std::sync::Mutex::new(Vec::new())));
        let kept = writes.clone();
        let core = crate::apc::with_test_rpc(move |request| Some(if request["method"] == "doc.set" {
            kept.lock().unwrap().push(request["params"]["value"].clone());
            closes.store(true, std::sync::atomic::Ordering::SeqCst);
            Err(json!({ "message": "", "data": { "kind": "conflict" } }))
        } else { Ok(json!({ "version": 4, "value": null })) }));
        assert!(write(&core, "a", 3, &json!({ "shows": [] }), Duration::from_secs(5), &over).is_err());
        assert_eq!(*writes.lock().unwrap(), [json!({ "shows": [] })], "not a second time");
    }
}
