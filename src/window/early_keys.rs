//! Keys for a pane that is not there yet: while the window opens, and while a space, tab or split that
//! the person asked for starts. They wait, shortcuts too, and go in order to the pane that gets the
//! focus, never into the program that was in front before. What the pane does not take before its
//! first picture waits there (terminal.rs).
use super::*;
use crate::typing::{LONGEST, Typing, ends_line};
use gpui::{Keystroke, KeystrokeEvent};
use std::{collections::VecDeque, time::Instant};

#[derive(Default)]
pub(super) struct EarlyKeys {
    keys: VecDeque<Keystroke>,
    /// When the last of them came.
    last: Option<Instant>,
    /// Drops the rest of a line that began in `keys` and was dropped there.
    rest: Typing,
    /// Spaces, tabs and splits on their way that take the focus.
    starts: usize,
    /// One of `keys` goes now.
    goes: bool,
    /// It takes too long: keys do what they always do.
    given_up: bool,
}

impl AppWindow {
    fn pane_is_coming(&self) -> bool {
        self.early.starts > 0 || !self.core.gone() && self.documents.get("").is_none_or(|slot| !slot.known && !slot.available && slot.error.is_none())
    }

    /// Takes a key that is for a pane on its way.
    pub(super) fn key_waits(&mut self, event: &KeystrokeEvent, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let coming = self.pane_is_coming();
        if !coming { self.early.given_up = false; }
        let early = &self.early;
        let waits = !early.given_up && (coming || !early.keys.is_empty());
        if early.goes || !waits && !early.rest.is_dropping() { return false; }
        // A dialog, a page or a field has the keyboard.
        let elsewhere = window.focused(cx).is_some_and(|focus| focus != self.focus && !self.terms.values().any(|t| t.focus == focus));
        let key = &event.keystroke;
        if elsewhere || key.is_modifier_key() { return false; }
        // Escape ends a drag, and that is for no pane.
        if key.key == "escape" && self.pane_dragged() { return false; }
        // What it does is not for a pane: quit, the window, a dialog.
        if commands_of(event, None, cx).0.first().is_some_and(|name| name.as_deref().is_none_or(is_of_the_app)) { return false; }
        let now = cx.background_executor().now();
        if !waits {
            // A shortcut is no part of the line, except what types.
            let (commands, more) = commands_of(event, Some("Terminal"), cx);
            let types = |name: &String| name.starts_with("send:") || matches!(name.as_str(), "terminal.paste" | "terminal.paste_image");
            if more || commands.iter().flatten().next().is_some_and(|name| !types(name)) { return false; }
            return !self.early.rest.passes(bytes_of(key), true, now);
        }
        self.early.keys.push_back(key.clone());
        self.early.last = Some(now);
        if self.early.keys.len() == 1 {
            cx.spawn_in(window, async move |this, cx| {
                cx.background_executor().timer(LONGEST).await;
                let _ = this.update_in(cx, |this, window, cx| if this.pane_is_coming() { this.early.given_up = true; this.drop_early("that took too long", window, cx); });
            }).detach();
        }
        true
    }

    fn drop_early(&mut self, why: &str, window: &mut Window, cx: &mut Context<Self>) {
        let (keys, last) = (std::mem::take(&mut self.early.keys), self.early.last.take());
        let (Some(key), Some(last)) = (keys.back(), last) else { return };
        // The end of a line alone would run as half a command in the pane in front.
        self.early.rest.drop_line(last, ends_line(bytes_of(key)));
        logs::error!("what was typed before its pane was there is dropped: {why}");
        self.error_notice("What you typed was not sent", "It was for a pane that was not there yet. Type it again.", window, cx);
    }

    pub(super) fn start_begins(&mut self) {
        self.early.starts += 1;
        // What is typed from now on is for that one.
        self.early.rest = Typing::default();
    }

    /// `focused`: its pane has the focus now.
    pub(super) fn start_ended(&mut self, focused: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.early.starts -= 1;
        if self.early.starts > 0 { return; }
        if focused { self.type_early(window, cx); } else { self.drop_early("it did not start, or the person went elsewhere", window, cx); }
    }

    /// Each as if it came now: it can be a shortcut that starts the next pane.
    pub(super) fn type_early(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.early.keys.is_empty() { return; }
        let this = cx.weak_entity();
        window.defer(cx, move |window, cx| {
            while let Ok(Some(key)) = this.update(cx, |this, _| {
                let key = if this.pane_is_coming() { None } else { this.early.keys.pop_front() };
                this.early.goes = key.is_some();
                key
            }) {
                window.dispatch_keystroke(key, cx);
            }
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
