//! Hears at once when an agent without its hook opens a conversation (resume.rs), by the files it writes.
use crate::resume::File;
use notify::{RecursiveMode, Watcher};
use std::{collections::{BTreeMap, BTreeSet}, path::PathBuf, sync::{Arc, Mutex}};

pub(super) struct AgentFiles {
    watcher: Option<notify::RecommendedWatcher>,
    folders: BTreeMap<PathBuf, bool>,
    names: Arc<Mutex<BTreeSet<String>>>,
    news: async_channel::Sender<()>,
}

impl AgentFiles {
    /// `news` gets one word for all that changed since the last was taken.
    pub(super) fn new(news: async_channel::Sender<()>) -> Self {
        let names = Arc::new(Mutex::new(BTreeSet::new()));
        let wanted: Arc<Mutex<BTreeSet<String>>> = names.clone();
        let told = news.clone();
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            if matches!(event.kind, notify::EventKind::Access(_)) { return; }
            let wanted = wanted.lock().unwrap();
            let is_one = |path: &PathBuf| path.file_name().and_then(|name| name.to_str()).is_some_and(|name| wanted.contains(name));
            if event.need_rescan() || event.paths.iter().any(is_one) { let _ = told.try_send(()); }
        }).inspect_err(|e| crate::logs::error!("cannot watch what agents write: {e}")).ok();
        Self { watcher, folders: BTreeMap::new(), names, news }
    }

    /// Watches the folders of these, and of no others. For one that isn't there yet, the folder that it
    /// comes in. What was written before a watch began is news, too.
    pub(super) fn follow(&mut self, files: &BTreeSet<File>) {
        let mut names: BTreeSet<_> = files.iter().map(|file| file.name.clone()).collect();
        let mut wanted = BTreeMap::new();
        for file in files {
            let (mut folder, mut below) = (file.folder.as_path(), file.below);
            while !folder.is_dir() && let (Some(parent), Some(name)) = (folder.parent(), folder.file_name().and_then(|name| name.to_str())) {
                names.insert(name.to_owned());
                (folder, below) = (parent, false);
            }
            *wanted.entry(folder.to_owned()).or_default() |= below;
        }
        let known = std::mem::replace(&mut *self.names.lock().unwrap(), names.clone());
        let Some(watcher) = &mut self.watcher else { return };
        let before = self.folders.clone();
        self.folders.retain(|folder, below| {
            let stays = wanted.get(folder) == Some(below) && folder.is_dir();
            if !stays { let _ = watcher.unwatch(folder); }
            stays
        });
        for (folder, below) in wanted {
            if self.folders.contains_key(&folder) { continue; }
            if watcher.watch(&folder, if below { RecursiveMode::Recursive } else { RecursiveMode::NonRecursive }).is_ok() { self.folders.insert(folder, below); }
        }
        if !names.is_subset(&known) || self.folders.iter().any(|(folder, below)| before.get(folder) != Some(below)) { let _ = self.news.try_send(()); }
    }
}

#[cfg(test)]
#[test]
fn a_file_that_an_agent_writes_is_heard_and_others_are_not() {
    let root = crate::test_tmp().join(format!("apollo-agent-files-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let file = |folder: &str, below, name: &str| File { folder: root.join(folder), below, name: name.into() };
    let (tx, rx) = async_channel::bounded(1);
    let mut files = AgentFiles::new(tx);
    let hears = |rx: &async_channel::Receiver<()>| (0..200).any(|_| { std::thread::sleep(std::time::Duration::from_millis(50)); rx.try_recv().is_ok() });
    // Neither folder is there yet, and each says when it comes.
    std::fs::create_dir_all(&root).unwrap();
    let wanted = [file("claude/sessions", false, "7.json"), file("claude/projects", true, "a.jsonl")].into();
    files.follow(&wanted);
    assert_eq!(files.folders.keys().collect::<Vec<_>>(), [&root]);
    assert!(rx.try_recv().is_ok(), "it can have come just before that");
    for (folder, watched) in [("claude", 1), ("claude/sessions", 2), ("claude/projects/-code", 2)] {
        std::thread::sleep(std::time::Duration::from_millis(500));
        while rx.try_recv().is_ok() {}
        std::fs::create_dir_all(root.join(folder)).unwrap();
        assert!(hears(&rx), "{folder}");
        files.follow(&wanted);
        assert_eq!(files.folders.len(), watched, "{folder}");
    }
    while rx.try_recv().is_ok() {}
    files.follow(&wanted);
    assert!(rx.try_recv().is_err(), "nothing new is watched, so nothing can have been missed");
    for path in ["claude/sessions/7.json", "claude/projects/-code/a.jsonl"] {
        std::thread::sleep(std::time::Duration::from_millis(500));
        while rx.try_recv().is_ok() {}
        std::fs::write(root.join(path), "1").unwrap();
        assert!(hears(&rx), "{path}");
    }
    // Another agent in the same folders: its file can be there since it was looked at.
    while rx.try_recv().is_ok() {}
    files.follow(&[file("claude/sessions", false, "7.json"), file("claude/sessions", false, "9.json"), file("claude/projects", true, "a.jsonl")].into());
    assert!(rx.try_recv().is_ok());
    // It has a message: only the first file still counts.
    files.follow(&[file("claude/sessions", false, "7.json")].into());
    assert_eq!(files.folders.len(), 1);
    std::thread::sleep(std::time::Duration::from_millis(500));
    while rx.try_recv().is_ok() {}
    std::fs::write(root.join("claude/projects/-code/a.jsonl"), "2").unwrap();
    std::fs::write(root.join("claude/sessions/8.json"), "1").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1000));
    assert!(rx.try_recv().is_err());
    drop(files);
    std::fs::remove_dir_all(root).unwrap();
}
