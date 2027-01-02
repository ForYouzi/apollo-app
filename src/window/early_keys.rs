//! Keys for a pane that is not there yet: while the window opens, and while a space, tab or split that
//! the person asked for starts. They wait, shortcuts too, each for the start that it was typed for, and go
//! in order to its terminal once that has the keyboard, never into another program. What the pane does not
//! take before its first picture waits there (terminal.rs). What is dropped is said once, and the rest of
//! its line goes nowhere either, whatever has the keyboard by then.
use super::*;
use crate::typing::{LONGEST, Typing, ends_line};
use gpui::{Keystroke, KeystrokeEvent};
use std::{collections::VecDeque, time::Instant};

#[derive(Default)]
pub(super) struct EarlyKeys {
    /// The starts on their way that take the focus, the newest last.
    starts: Vec<Start>,
    /// One of the keys goes now.
    goes: bool,
    /// Drops the rest of a line that was dropped, by the time of each key.
    rest: Typing,
}

/// What is on its way, and what was typed for it.
struct Start {
    /// `OPENS`: the window itself.
    op: String,
    keys: VecDeque<Keystroke>,
    /// When the last of them came.
    last: Option<Instant>,
    /// Its pane is there, and the keys go to it.
    comes: bool,
    /// It takes too long: keys do what they always do.
    given_up: bool,
    /// Where the person was when it began. Who goes elsewhere types there: only the newest choice gets keys.
    from: u64,
}

const OPENS: &str = "";

impl Start { fn new(op: &str, from: u64) -> Self { Self { op: op.to_owned(), keys: VecDeque::new(), last: None, comes: false, given_up: false, from } } }

impl AppWindow {
    fn window_opens(&self) -> bool { !self.core.gone() && self.documents.get("").is_none_or(|slot| !slot.known && !slot.available && slot.error.is_none()) }

    /// Takes a key that is for a pane on its way, or for nobody.
    pub(super) fn key_waits(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let key = &event.keystroke;
        if self.early.goes || key.is_modifier_key() { return false; }
        let now = cx.background_executor().now();
        // A shortcut is no part of a line, except what types.
        let (commands, more) = commands_of(event, Some("Terminal"), cx);
        let command = commands.into_iter().flatten().next();
        let types = !more && command.as_ref().is_none_or(|name| name.starts_with("send:") || matches!(name.as_str(), "terminal.paste" | "terminal.paste_image"));
        // While something is dragged, a key means neither what is in front nor what is on its way. Escape only ends it.
        if self.pane_dragged() {
            if key.key == "escape" { return false; }
            self.key_ends_drag(window, cx);
            self.line_dropped(now, ends_line(bytes_of(key)));
            return true;
        }
        // A dialog, a page or a field has the keyboard.
        if window.focused(cx).is_some_and(|focus| focus != self.focus && !self.terms.values().any(|t| t.focus == focus)) { return false; }
        // What it does is not for a pane: quit, the window, a dialog.
        if commands_of(event, None, cx).0.first().is_some_and(|name| name.as_deref().is_none_or(is_of_the_app)) { return false; }
        if self.early.starts.is_empty() && self.window_opens() { self.early.starts.push(Start::new(OPENS, 0)); }
        // The rest of a line that was dropped is for nobody, also not for what starts.
        if types && self.early.rest.dropping().is_some() && !self.early.rest.passes(bytes_of(key), true, now) { return true; }
        let at = self.navigation_revision;
        let Some(start) = self.early.starts.last_mut().filter(|start| !start.given_up && (start.op == OPENS || start.from == at)) else {
            // To another pane, where a line begins.
            if command.is_some_and(|name| goes_to_pane(name.split(':').next().unwrap_or_default(), &Value::Null)) { self.line_begins(); }
            if !types { return false; }
            let passes = self.early.rest.passes(bytes_of(key), true, now);
            // The same for text that comes without keys, which only the terminal sees.
            if passes && let Some(t) = self.terms.values().find(|t| t.focus.is_focused(window)) { t.view.update(cx, |view, _| view.line_begins()); }
            return !passes;
        };
        start.keys.push_back(key.clone());
        start.last = Some(now);
        if start.keys.len() == 1 { let op = start.op.clone(); self.give_up_later(op, window, cx); }
        true
    }

    fn give_up_later(&mut self, op: String, window: &mut Window, cx: &mut Context<Self>) {
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(LONGEST).await;
            let _ = this.update_in(cx, |this, window, cx| {
                let Some(start) = this.early.starts.iter_mut().find(|start| start.op == op && !start.comes) else { return };
                start.given_up = true;
                let (keys, last) = (std::mem::take(&mut start.keys), start.last.take());
                this.drop_keys(&keys, last, "that took too long", window, cx);
            });
        }).detach();
    }

    fn drop_keys(&mut self, keys: &VecDeque<Keystroke>, last: Option<Instant>, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some((key, last)) = keys.back().zip(last) else { return };
        // The end of a line alone would run as half a command in the pane in front.
        self.line_dropped(last, ends_line(bytes_of(key)));
        logs::error!("what was typed before its pane was there is dropped: {why}");
        self.error_notice("What you typed was not sent", "It was for a pane that was not there yet. Type it again.", window, cx);
    }

    /// A line that was typed up to now is dropped: the rest of it goes nowhere.
    pub(super) fn line_dropped(&mut self, last: Instant, is_over: bool) { self.early.rest.drop_line(last, is_over); }

    /// The person chose where to type: a line begins there.
    pub(super) fn line_begins(&mut self) { self.early.rest = Typing::default(); }

    /// `op`: what this start is called.
    pub(super) fn start_begins(&mut self, op: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.track_launch_view();
        let mut start = Start::new(op, self.navigation_revision);
        // One before it gets no more keys, also when this one is over first.
        for older in &mut self.early.starts { older.given_up = true; }
        // One of the keys that go now asked for it: what came after that is for this one.
        if self.early.goes && let Some(goes) = self.early.starts.iter_mut().find(|start| start.comes) {
            (start.keys, start.last) = (std::mem::take(&mut goes.keys), goes.last);
            if !start.keys.is_empty() { self.give_up_later(op.to_owned(), window, cx); }
        }
        self.early.starts.push(start);
        self.line_begins();
    }

    /// `terminal`: it is there, and what was typed for it goes to it if it has the keyboard.
    pub(super) fn start_ended(&mut self, op: &str, terminal: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(at) = self.early.starts.iter().position(|start| start.op == op) else { return };
        let has_keyboard = terminal.is_some_and(|terminal| self.terms.values().any(|t| t.address == terminal && t.view.read(cx).owns_keyboard_focus(window, cx)));
        if has_keyboard { return self.play(op, window, cx); }
        let start = self.early.starts.remove(at);
        // A line that was typed before a newer choice is over.
        let rest = (at < self.early.starts.len()).then(|| std::mem::take(&mut self.early.rest));
        self.drop_keys(&start.keys, start.last, "it did not start, or the person went elsewhere", window, cx);
        if let Some(rest) = rest { self.early.rest = rest; }
    }

    /// The window has its spaces.
    pub(super) fn window_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) { self.play(OPENS, window, cx); }

    /// Each as if it came now: it can be a shortcut that starts the next pane.
    fn play(&mut self, op: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(start) = self.early.starts.iter_mut().find(|start| start.op == op) else { return };
        start.comes = true;
        let (this, op) = (cx.weak_entity(), op.to_owned());
        window.defer(cx, move |window, cx| {
            while let Ok(Some(key)) = this.update(cx, |this, _| {
                let key = this.early.starts.iter_mut().find(|start| start.op == op).and_then(|start| start.keys.pop_front());
                this.early.goes = key.is_some();
                key
            }) {
                window.dispatch_keystroke(key, cx);
            }
            let _ = this.update(cx, |this, _| this.early.starts.retain(|start| start.op != op));
        });
    }
}

/// As far as a line goes by it: whether it ends there, or is cleared.
fn bytes_of(key: &Keystroke) -> &'static [u8] {
    match (key.key.as_str(), key.modifiers) {
        ("enter", _) => b"\r",
        ("c", gpui::Modifiers { control: true, alt: false, shift: false, platform: false, .. }) => b"\x03",
        _ => b"x",
    }
}

/// The commands that this key has, and whether it can begin a longer one. `inside`: as if that had the keyboard.
/// None: something that isn't ours, in a field or a dialog.
pub(super) fn commands_of(event: &KeystrokeEvent, inside: Option<&str>, cx: &App) -> (Vec<Option<String>>, bool) {
    let mut context = event.context_stack.clone();
    context.extend(inside.and_then(|name| gpui::KeyContext::parse(name).ok()));
    let (bindings, more) = cx.key_bindings().borrow().bindings_for_input(std::slice::from_ref(&event.keystroke), &context);
    (bindings.iter().map(|binding| {
        let action = binding.action().as_any();
        action.downcast_ref::<ShellAction>().map(|a| a.id().to_owned())
            .or_else(|| Some(action.downcast_ref::<crate::keys::CommandBinding>()?.command().ok()?.0))
            // macOS has actions of its own for some, such as quit.
            .or_else(|| Some(format!("app.{}", binding.action().name().strip_prefix("apollo::")?)))
    }).collect(), more)
}

pub(super) fn is_of_the_app(command: &str) -> bool { ["app.", "window.", "overlay."].iter().any(|of| command.starts_with(of)) }
