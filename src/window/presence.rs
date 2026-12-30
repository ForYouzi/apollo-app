//! Tells the other windows on this computer, Apollo TUI's too, that this one is open and which
//! terminals it shows: a client gives its own size only to those that nobody else looks at. Each has
//! an ephemeral document `apollo.window.<id>` in the core here, renewed while the window is open.
//! Of all windows one rings when an agent needs the person.
use super::*;

const RENEWED: Duration = Duration::from_secs(20);
const LASTS_MS: u64 = 60_000;

#[derive(Default)]
pub(super) struct Presence {
    id: Option<String>,
    version: u64,
    /// What was written, or is being written.
    told: Option<(Vec<String>, bool)>,
    at: Option<Instant>,
    busy: bool,
    used_ms: u64,
}

fn name(id: &str) -> String { format!("apollo.window.{id}") }

/// The version it has now. Only this window writes it, but a core that restarted has forgotten it.
fn write(core: &Core, id: &str, version: u64, value: &Value, timeout: Duration) -> anyhow::Result<u64> {
    let set = |version: u64| core.call_timeout("doc.set", json!({ "name": name(id), "ephemeral": true, "version": version, "value": value }), timeout);
    let answer = match set(version) {
        Err(e) if crate::apc::error_kind(&e) == Some("conflict") => {
            let now = core.call_timeout("doc.get", json!({ "name": name(id) }), timeout)?;
            set(now["version"].as_u64().unwrap_or_default())?
        }
        answer => answer?,
    };
    Ok(answer["version"].as_u64().unwrap_or_default())
}

/// The documents of the other windows. A core that doesn't answer knows of none.
fn others(core: &Core, own: Option<&str>) -> Vec<Value> {
    let short = Duration::from_secs(2);
    let list = core.call_timeout("doc.list", json!({ "prefix": name("") }), short).unwrap_or_default();
    list["docs"].as_array().into_iter().flatten().filter_map(|doc| doc["name"].as_str()).filter(|name| Some(*name) != own)
        .filter_map(|name| Some(core.call_timeout("doc.get", json!({ "name": name }), short).ok()?["value"].clone())).collect()
}

/// Whether the window that has this focus and was used then rings: the one in use does, else the one
/// that was used last. One whose alerts are off leaves it to the others.
fn rings(mine: (bool, u64), others: &[Value], now_ms: u64) -> bool {
    !others.iter().filter(|w| w["rings"] != false && w["expires_ms"].as_u64().is_some_and(|end| end > now_ms))
        .any(|w| (w["focused"] == true, w["used_ms"].as_u64().unwrap_or_default()) > mine)
}

impl AppWindow {
    /// Writes what this window shows, at once when that changed, else now and then.
    pub(super) fn tell_presence(&mut self, window: &Window, cx: &mut Context<Self>) {
        // A stand-in without an id is no core.
        if self.draining || self.presence.busy || !self.core.hello["core"]["id"].is_string() { return; }
        let mut shows = if window.is_visible() { self.visible_addresses() } else { Vec::new() };
        shows.sort();
        shows.dedup();
        let now = (shows, self.window_active);
        if now.1 { self.presence.used_ms = model::now_ms(); }
        if self.presence.told.as_ref() == Some(&now) && self.presence.at.is_some_and(|at| at.elapsed() < RENEWED) { return; }
        let id = self.presence.id.get_or_insert_with(|| self.model.fresh_id("app")).clone();
        let value = json!({ "shows": now.0, "focused": now.1, "rings": self.is_loud(), "used_ms": self.presence.used_ms, "expires_ms": model::now_ms() + LASTS_MS });
        (self.presence.told, self.presence.at, self.presence.busy) = (Some(now), Some(Instant::now()), true);
        let (core, version) = (self.core.clone(), self.presence.version);
        cx.spawn(async move |this, cx| {
            let written = cx.background_executor().spawn(async move { write(&core, &id, version, &value, Duration::from_secs(5)) }).await;
            let _ = this.update(cx, |this, _| {
                this.presence.busy = false;
                match written {
                    Ok(version) => this.presence.version = version,
                    // The next look writes it again.
                    Err(e) => {
                        this.presence.told = None;
                        logs::debug!("other windows do not hear of this one: {}", logs::why(e.as_ref()));
                    }
                }
            });
        }).detach();
    }

    /// Whether an alert of this window can be heard or seen outside it.
    fn is_loud(&self) -> bool {
        settings::get().sounds.on_for(None) || self.person.notifications == settings::NotificationDelivery::System
    }

    /// Does it unless another window, which can be Apollo TUI's, rings for the same alert.
    pub(super) fn if_it_rings(&mut self, window: &mut Window, cx: &mut Context<Self>, ring: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static) {
        if !self.core.hello["core"]["id"].is_string() { return ring(self, window, cx); }
        let (core, own) = (self.core.clone(), self.presence.id.as_deref().map(name));
        cx.spawn_in(window, async move |this, cx| {
            let others = cx.background_executor().spawn(async move { others(&core, own.as_deref()) }).await;
            let _ = this.update_in(cx, |this, window, cx| {
                if rings((this.window_active, this.presence.used_ms), &others, model::now_ms()) { ring(this, window, cx); }
            });
        }).detach();
    }

    /// The window closes: the others need not wait until its document is too old.
    pub(super) fn end_presence(&mut self) {
        let Some(id) = self.presence.id.take() else { return };
        let _ = write(&self.core, &id, self.presence.version, &Value::Null, Duration::from_secs(1));
    }
}

#[cfg(test)]
mod tests {
    use super::rings;
    use serde_json::{Value, json};

    #[test]
    fn one_window_rings() {
        let window = |focused: bool, used: u64, more: Value| {
            let mut w = json!({ "shows": [], "focused": focused, "used_ms": used, "expires_ms": 100 });
            w.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            w
        };
        let on = |mine, others: &[Value]| rings(mine, others, 50);
        assert!(on((false, 0), &[]));
        assert!(!on((false, 9), &[window(true, 1, json!({}))]), "the one in use");
        assert!(on((true, 1), &[window(false, 9, json!({}))]));
        assert!(!on((false, 1), &[window(false, 2, json!({}))]), "the one used last");
        assert!(on((false, 2), &[window(false, 1, json!({}))]));
        assert!(on((false, 1), &[window(true, 9, json!({ "rings": false }))]), "its alerts are off");
        assert!(on((false, 1), &[window(true, 9, json!({ "expires_ms": 50 })), json!(null)]), "it is gone");
    }
}
