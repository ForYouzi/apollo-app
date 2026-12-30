//! Latest-state CAS flushing, with one request per machine and no operation queue.
use crate::{
    apc::{self, Core},
    mirror::Document,
};
use serde_json::json;
use std::{sync::mpsc, time::Duration};

#[derive(Default)]
pub struct Slot {
    pub document: Option<Document>,
    pub version: u64,
    pub available: bool,
    pub read_attempted: bool,
    pub connected: bool,
    /// When it connected or, while it is not, when that ended.
    pub connected_since: Option<u64>,
    pub pending: Option<mpsc::Receiver<Outcome>>,
    /// Which request `pending` answers: its machine can get another name meanwhile.
    pub request: u64,
    pub dirty: bool,
    pub blocked: bool,
    /// The core did not know it by its name: nothing is sent until a listing says what it is
    /// called, since another machine can have that name by then.
    pub unlisted: bool,
    pub error: Option<String>,
    pub notified_error: Option<String>,
    /// Its machine can't be reached: what to tell the person over its terminals.
    pub away: Option<String>,
}

/// What a machine in this state (`apc machine ls`) means for the terminals shown from it.
pub fn away(state: &str, why: Option<&str>, reason: Option<&str>) -> Option<String> {
    match state {
        "connected" => None,
        "connecting" => Some("Connecting to it.".into()),
        "needs_update" | "needs_login" => reason.map(str::to_owned),
        // It never comes back by itself: another core has that place now.
        _ if why.is_some_and(|why| why.starts_with("a different core answers there")) => Some("It was rebuilt or replaced. Connect to the new one in the sidebar.".into()),
        _ => Some("Trying again by itself. Agents there keep running if it is on.".into()),
    }
}

impl Slot {
    pub fn layout(&self) -> &'static str {
        if self.available { "ready" }
        else if self.connected && !self.read_attempted { "loading" }
        else { "unavailable" }
    }

    /// The layout as this window has it now. What a newer build put beside the spaces stays.
    pub fn projection(&self, model: &crate::model::Model, machine: &str) -> Document {
        let mut document = Document::capture(model, (!machine.is_empty()).then_some(machine));
        if let Some(read) = &self.document { document.rest = read.rest.clone(); }
        document
    }

    pub fn ready(&self) -> bool {
        self.connected && !self.unlisted && self.pending.is_none() && (!self.blocked || self.dirty)
    }

    pub fn connection(&mut self, connected: bool, since: Option<u64>, reason: Option<String>) {
        if connected && (!self.connected || self.connected_since != since) {
            self.blocked = false;
            self.dirty = true;
            self.available = false;
            self.read_attempted = false;
            self.error = None;
        } else if !connected {
            self.available = false;
            self.error = reason;
        }
        self.connected = connected;
        self.connected_since = since;
    }
}

pub struct Work {
    pub machine: String,
    pub version: u64,
    pub write: Option<Document>,
}

pub enum Outcome {
    Read(Document, u64),
    Written(Document, u64),
    Conflict(Document, u64),
    Undecodable(String),
    Blocked(String),
    Unavailable(String),
    /// The core knows no machine by that name (any more): nothing happened. The next listing
    /// says whether it is called something else now, or gone.
    Unknown,
}

fn rpc_error(error: anyhow::Error) -> Outcome {
    let reason = format!("{error:#}");
    match apc::error_kind(&error) {
        Some("needs_update" | "needs_login") => Outcome::Blocked(reason),
        Some("machine_unknown") => Outcome::Unknown,
        _ => Outcome::Unavailable(reason),
    }
}

fn read(core: &Core, machine: &str, timeout: Duration) -> Result<(Document, u64), Outcome> {
    let on = (!machine.is_empty()).then_some(machine);
    let result = core.call_timeout("doc.get", json!({"name":"apollo-app", "on":on}), timeout).map_err(rpc_error)?;
    let mut document: Document = if result["value"].is_null() {
        Document::default()
    } else {
        serde_json::from_value(result["value"].clone()).map_err(|e| Outcome::Undecodable(format!("Cannot read this machine's layout: {e}")))?
    };
    document.number_panes();
    let version = result["version"].as_u64().ok_or_else(|| Outcome::Undecodable("Layout document has no version".into()))?;
    Ok((document, version))
}

pub fn round(core: &Core, work: Work) -> (String, Outcome) {
    round_timeout(core, work, Duration::from_secs(10))
}

pub fn round_timeout(core: &Core, work: Work, timeout: Duration) -> (String, Outcome) {
    let on = (!work.machine.is_empty()).then_some(work.machine.as_str());
    let deadline = std::time::Instant::now() + timeout;
    let result = match work.write {
        Some(document) => match core.call_timeout("doc.set", json!({"name":"apollo-app", "on":on, "version":work.version, "value":document}), timeout) {
            Ok(v) => match v["version"].as_u64() {
                Some(version) => Outcome::Written(document, version),
                None => Outcome::Undecodable("Layout write returned no version".into()),
            },
            Err(e) if apc::error_kind(&e) == Some("conflict") => match read(core, &work.machine, deadline.saturating_duration_since(std::time::Instant::now())) {
                Ok((d, v)) => Outcome::Conflict(d, v),
                Err(e) => e,
            },
            Err(e) => rpc_error(e),
        },
        None => match read(core, &work.machine, timeout) {
            Ok((d, v)) => Outcome::Read(d, v),
            Err(e) => e,
        },
    };
    (work.machine, result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_newer_build_put_beside_the_spaces_stays() {
        let read: Document = serde_json::from_value(json!({"spaces": [], "notes": {"a": 1}})).unwrap();
        let mut slot = Slot { document: Some(read.clone()), ..Default::default() };
        assert_eq!(slot.projection(&Default::default(), ""), read, "nothing to write");
        let mut model = crate::model::Model::default();
        model.add_space("s", "work", "/work", crate::model::Tab::new("t", "", "p", "t1"));
        assert_eq!(serde_json::to_value(slot.projection(&model, "")).unwrap()["notes"], json!({"a": 1}));
        slot.document = None;
        assert!(serde_json::to_value(slot.projection(&model, "")).unwrap().get("notes").is_none());
    }

    #[test]
    fn a_machine_that_is_away_says_what_happens_next() {
        assert_eq!(away("connected", None, None), None);
        assert_eq!(away("connecting", None, Some("x")).as_deref(), Some("Connecting to it."));
        assert_eq!(away("needs_login", None, Some("devbox needs login")).as_deref(), Some("devbox needs login"));
        assert!(away("unreachable", Some("connect to devbox: timed out"), Some("x")).unwrap().starts_with("Trying again by itself."));
        assert!(away("unreachable", Some("a different core answers there (\"new\")"), Some("x")).unwrap().contains("rebuilt or replaced"));
    }

    #[test]
    fn layout_loading_ends_on_read_failure_and_restarts_on_reconnect() {
        let mut slot = Slot::default();
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(1), None);
        assert_eq!(slot.layout(), "loading");
        slot.read_attempted = true;
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(1), None);
        assert_eq!(slot.layout(), "unavailable");
        slot.available = true;
        assert_eq!(slot.layout(), "ready");
        slot.connection(false, Some(2), Some("offline".into()));
        assert_eq!(slot.layout(), "unavailable");
        slot.connection(true, Some(3), None);
        assert_eq!(slot.layout(), "loading");
    }

    #[test]
    fn blocked_reads_wait_for_an_event_or_reconnect() {
        let mut slot = Slot { blocked: true, connected: true, ..Default::default() };
        assert!(!slot.ready());
        slot.dirty = true;
        assert!(slot.ready());
        let (_tx, rx) = mpsc::channel();
        slot.pending = Some(rx);
        assert!(!slot.ready());
        slot.pending = None;
        slot.dirty = false;
        assert!(!slot.ready());
        slot.blocked = false;
        assert!(slot.ready());
    }

    #[test]
    fn offline_slots_do_not_read_even_when_dirty() {
        let mut slot = Slot::default();
        slot.connection(false, Some(1), Some("machine is connecting".into()));
        slot.dirty = true;
        assert!(!slot.ready());
        assert_eq!(slot.error.as_deref(), Some("machine is connecting"));
        slot.connection(true, Some(2), None);
        assert!(slot.ready());
        assert!(slot.error.is_none());
    }

    #[test]
    fn reconnect_rearms_blocked_slots_but_a_connected_poll_does_not() {
        let mut slot = Slot::default();
        slot.connection(true, Some(1), None);
        slot.blocked = true;
        slot.dirty = false;
        slot.connection(true, Some(1), None);
        assert!(!slot.ready());
        slot.connection(true, Some(2), None);
        assert!(slot.ready());
        assert!(!slot.blocked);
        slot.blocked = true;
        slot.dirty = false;
        slot.connection(false, Some(3), Some("needs_update".into()));
        assert!(!slot.ready());
        slot.connection(true, Some(4), None);
        assert!(slot.ready());
    }

    #[test]
    fn login_and_update_errors_keep_the_real_reason_and_hint() {
        for kind in ["needs_login", "needs_update"] {
            let error = anyhow::Error::new(apc::RpcError(json!({"message":"cannot use machine", "data":{"kind":kind,"hint":"run apc machine login"}})));
            let Outcome::Blocked(reason) = rpc_error(error) else { panic!("must not retry this error on a timer") };
            assert!(reason.contains("cannot use machine"));
            assert!(reason.contains("run apc machine login"));
        }
    }
}
