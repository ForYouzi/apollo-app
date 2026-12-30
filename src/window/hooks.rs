//! Hooks of mods (src/hooks.rs): that they run as the mods ask for them, and what happened in this
//! window, for the space, tab and pane that the person goes to and for worktrees. What a write of the
//! layout is for them is told with that write (mirror_sync.rs).
use super::*;
use crate::hooks::{self, Asked};
use apollo_hooks::Event;

/// How long it is left alone after it was put right, and after that failed.
const RESTS: [Duration; 2] = [Duration::from_secs(5), Duration::from_secs(60)];

pub(super) struct ModHooks {
    asked: Asked,
    /// Somebody puts it right now, or did a moment ago.
    busy: bool,
    /// This core was told once what the mods ask for, also when that is nothing: from then on a session
    /// has begun, and hooks for its start don't run for a mod that is added later.
    pub(super) told: bool,
    /// The space, tab and pane in front, on the core of this computer.
    front: [Option<String>; 3],
}

impl ModHooks {
    pub(super) fn new() -> ModHooks { ModHooks { asked: hooks::asked(&mods::app_dir()), busy: false, told: false, front: Default::default() } }

    /// Which mod has hooks that can't be read, and why.
    pub(super) fn wrong(&self) -> impl Iterator<Item = String> { self.asked.wrong.iter().map(|(name, why)| format!("mod {name}: {why}")) }
}

impl AppWindow {
    pub(super) fn read_hooks(&mut self, cx: &mut Context<Self>) {
        let asked = hooks::asked(&mods::app_dir());
        for (name, _) in asked.wrong.iter().filter(|(name, why)| self.hooks.asked.wrong.get(*name) != Some(*why)) { logs::error!("the hooks of the mod {} cannot be read: `apollo-app status` says why", logs::word(name)); }
        self.hooks.asked = asked;
        self.tend_hooks(cx);
    }

    /// With every listing of the terminals: the one that runs the hooks is among them.
    pub(super) fn tend_hooks(&mut self, cx: &mut Context<Self>) {
        if !self.listed_once || self.draining { return; }
        let set = hooks::is_set(&self.core, self.live.values(), &self.hooks.asked.table);
        if (set && self.hooks.told) || std::mem::replace(&mut self.hooks.busy, true) { return; }
        let core = self.core.clone();
        cx.spawn(async move |this, cx| {
            let asked = core.clone();
            let done = cx.background_executor().spawn(async move { hooks::set(&asked, &mods::app_dir()) }).await;
            let _ = this.update(cx, |this, _| {
                this.hooks.told |= done.is_ok() && Arc::ptr_eq(&this.core, &core);
                // Nobody misses hooks that no mod has.
                if let Err(why) = &done && !this.hooks.asked.table.is_empty() { logs::error!("hooks of mods do not run: {}", logs::word(why)); }
            });
            cx.background_executor().timer(RESTS[usize::from(done.is_err())]).await;
            let _ = this.update(cx, |this, cx| {
                this.hooks.busy = false;
                this.tend_hooks(cx);
            });
        }).detach();
    }

    /// Something that is no change of the layout, or came with one that is written.
    pub(super) fn tell_hooks(&self, events: Vec<Event>) {
        if !hooks::is_on() || events.is_empty() { return; }
        let core = self.core.clone();
        std::thread::spawn(move || hooks::tell(&core, &events));
    }

    /// The person went to another space, tab or pane.
    pub(super) fn tell_front(&mut self) {
        let space = self.model.active_space().filter(|space| space.machine.is_none());
        let tab = space.and_then(|space| space.active_tab());
        let front = [space.map(|s| s.id.clone()), tab.map(|t| t.id.clone()), tab.and_then(|t| t.focused_pane())];
        if front == self.hooks.front { return; }
        let before = std::mem::replace(&mut self.hooks.front, front);
        // What was in front when the window opened is nothing new.
        if before[0].is_none() { return; }
        let [space, tab, pane] = &self.hooks.front;
        let Some(space) = space else { return };
        let names = [("workspace_focused", "workspace_id"), ("tab_focused", "tab_id"), ("pane_focused", "pane_id")];
        let events = names.iter().zip([Some(space), tab.as_ref(), pane.as_ref()]).zip(&before).filter_map(|(((event, key), now), before)| {
            let now = now.filter(|now| Some(*now) != before.as_ref())?;
            Some(hooks::event(event, json!({ "workspace_id": space, *key: now })))
        }).collect();
        self.tell_hooks(events);
    }

    /// `what`: created, opened or removed. `about`: what the command answers.
    pub(super) fn tell_worktree(&self, what: &str, machine: Option<&str>, about: &Value, more: Value) {
        if machine.is_some() || !hooks::is_on() { return; }
        let path = about["path"].as_str().unwrap_or_default();
        let name = about["branch"].as_str().or_else(|| path.rsplit(['/', '\\']).next());
        let mut data = json!({ "worktree": { "path": path, "branch": about["branch"], "is_detached": about["branch"].is_null(), "label": name } });
        if let Some(space) = about["space"].as_str() {
            data["workspace"] = self.documents.get("").map_or_else(|| json!({ "workspace_id": space }), |slot| hooks::workspace(slot.shared.layout(), space));
            data["worktree"]["open_workspace_id"] = space.into();
        }
        for (key, value) in more.as_object().into_iter().flatten() { data[key] = value.clone(); }
        self.tell_hooks(vec![hooks::event(&format!("worktree_{what}"), data)]);
    }

    /// `hooks.list` and `hooks.runs`.
    pub(super) fn hooks_job(&mut self, name: &str, args: &Value, reply: &mut Option<std::sync::mpsc::Sender<Value>>, cx: &mut Context<Self>) -> Value {
        let (core, reply, runs) = (self.core.clone(), reply.take(), name == "hooks.runs");
        let (plugin, limit) = (Self::owned(args, "id"), args["limit"].as_u64().unwrap_or(50).clamp(1, 200) as usize);
        cx.background_executor().spawn(async move {
            let answer = if runs { hooks::runs(&core, plugin.as_deref(), limit) } else { hooks::list(&core) };
            if let Some(reply) = reply { let _ = reply.send(answer.unwrap_or_else(|why| json!({ "error": why }))); }
        }).detach();
        json!({ "ok": true })
    }
}
