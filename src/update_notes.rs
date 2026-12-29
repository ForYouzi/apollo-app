//! Whether this launch is the first of a new version, for the quiet Updated pill.
//! What changed is on the GitHub Releases page.
use serde::{Deserialize, Serialize};
use std::sync::Mutex;

#[derive(Default, Deserialize, Serialize)]
struct Record {
    last_run: Option<String>,
    /// Apollo's, which shares the file: written back as it was.
    #[serde(default)]
    presented: Vec<String>,
}

impl Record {
    /// Records `running`; true when it is newer than what ran before.
    fn launch(&mut self, running: &str, first_install: bool) -> bool {
        let previous = self.last_run.replace(running.into());
        !first_install && previous.is_none_or(|v| crate::update::newer(running, &v))
    }
}

static CHANGED: Mutex<Option<bool>> = Mutex::new(None);

/// Called once the live window has connected and synchronized successfully.
pub fn started(first_install: bool) {
    if cfg!(test) { return; }
    let mut changed = CHANGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if changed.is_some() { return; }
    let file = crate::mods::app_dir().join("update-notes.json");
    let mut record: Record = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
    *changed = Some(record.launch(env!("CARGO_PKG_VERSION"), first_install));
    let saved = serde_json::to_vec_pretty(&record).map_err(std::io::Error::other).and_then(|bytes| {
        std::fs::create_dir_all(crate::mods::app_dir())?;
        let temp = file.with_extension("json.new");
        std::fs::write(&temp, bytes)?;
        std::fs::rename(temp, file)
    });
    if let Err(e) = saved { tracing::warn!("update notes state: {e}"); }
}

pub fn changed() -> bool {
    CHANGED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).unwrap_or(false)
}

#[cfg(test)]
mod tests {
    use super::Record;

    #[test]
    fn only_a_newer_version_counts_as_an_update() {
        for (before, running, first_install, changed) in [
            (Some("1.5.0"), "1.8.0", false, true), (None, "1.8.0", false, true), (None, "1.8.0", true, false),
            (Some("1.8.0"), "1.8.0", false, false), (Some("1.8.0"), "1.5.0", false, false),
        ] {
            let mut record = Record { last_run: before.map(Into::into), presented: vec!["1.4.0".into()] };
            assert_eq!(record.launch(running, first_install), changed, "{before:?} -> {running}");
            assert_eq!((record.last_run.as_deref(), record.presented.as_slice()), (Some(running), &["1.4.0".to_owned()][..]));
        }
    }
}
