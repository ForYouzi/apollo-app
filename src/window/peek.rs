//! The field under the screen of a peek: what a person writes there goes to the agent as one message.
//! Tab gives the keys to the program, for a question it asks, and back to the field.
use super::*;
use gpui_base::input::{Enter, IndentInline, InputEvent, Textarea, TextareaState};

/// What is written to an agent. It stays while the peek is closed.
pub(super) struct PeekField {
    input: Entity<TextareaState>,
    /// On their way, one after the other: core waits until the program can take the next one. Each with
    /// the process that was in front when it was written.
    sending: VecDeque<(String, u64)>,
    _typed: Subscription,
}

impl AppWindow {
    /// The block of the terminal over the tab.
    fn peek_block(&self) -> Option<&Node> {
        self.overlays.iter().find(|o| o.id == PEEK)?.layout.as_ref()?.terminals().into_iter().next()
    }

    /// Over the tab, an agent without a pane has a field. A terminal that is looked at has none.
    fn peek_field(&self) -> Option<(&str, &PeekField)> {
        let agent = self.peek_block()?.terminal().filter(|a| self.model.pane_of(a).is_none() && self.model.status(a).is_some())?;
        Some((agent, self.peek_fields.get(agent)?))
    }

    /// The terminal over the tab, whose field may have the keyboard.
    pub(super) fn peek_term(&self) -> Option<&Term> {
        self.peek_field()?;
        self.terms.get(&self.peek_block()?.id)
    }

    /// Makes the field of the peek that just opened, and gives it the keyboard.
    pub(super) fn open_peek_field(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        let live = &self.live;
        self.peek_fields.retain(|a, _| live.contains_key(a));
        if !self.peek_fields.contains_key(agent) {
            let input = cx.new(|cx| TextareaState::new(window, cx).auto_grow(1, 5).submit_on_enter(true));
            // The hint goes with the first letter.
            let typed = cx.subscribe(&input, |_, _, event: &InputEvent, cx| if let InputEvent::Change = event { cx.notify(); });
            self.peek_fields.insert(agent.to_owned(), PeekField { input, sending: VecDeque::new(), _typed: typed });
        }
        self.peek_keys = false;
        if let Some(term) = self.peek_term() { term.view.read(cx).written_beside(); }
        self.focus_peek(window, cx);
    }

    /// The part of the peek that had the keyboard last gets it. False: no peek with a field is open.
    pub(super) fn focus_peek(&self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some((_, field)) = self.peek_field() else { return false };
        match self.peek_term().filter(|_| self.peek_keys) {
            Some(term) => term.focus.focus(window, cx),
            None => field.input.clone().update(cx, |input, cx| input.focus(window, cx)),
        }
        true
    }

    /// Whether the field of the open peek has the keyboard.
    pub(super) fn peek_written(&self, window: &Window, cx: &App) -> bool {
        self.peek_field().is_some_and(|(_, field)| field.input.focus_handle(cx).is_focused(window))
    }

    /// Notes which part of the peek has the keyboard; while a menu has it, it stays as it was. Answers
    /// with the block of its terminal while the field has it.
    pub(super) fn note_peek_keys(&mut self, window: &Window, cx: &App) -> Option<String> {
        self.peek_field()?;
        let written = self.peek_written(window, cx);
        if written { self.peek_keys = false; }
        else if self.peek_term().is_some_and(|t| t.focus.is_focused(window)) { self.peek_keys = true; }
        self.peek_block().filter(|_| written).map(|n| n.id.clone())
    }

    fn turn_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.peek_keys = !self.peek_keys;
        self.focus_peek(window, cx);
        cx.stop_propagation();
        cx.notify();
    }

    /// Enter in the field. A question is answered with keys, so an agent that asks one gets nothing.
    pub(super) fn send_from_peek(&mut self, agent: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.model.status(agent) == Some("blocked") { return; }
        // Until core says which process is in front, nobody knows who would get it.
        let Some(front) = self.live.get(agent).and_then(|r| r["foreground"]["pid"].as_u64()) else { return };
        let Some(field) = self.peek_fields.get_mut(agent) else { return };
        let text = field.input.read(cx).value().trim_end().to_owned();
        if text.is_empty() { return; }
        field.input.update(cx, |input, cx| input.set_value("", window, cx));
        field.sending.push_back((text, front));
        if field.sending.len() > 1 { return; }
        // Its machine can be called something else by then.
        let input = field.input.clone();
        let called = move |this: &Self| this.peek_fields.iter().find(|(_, field)| field.input == input).map(|(agent, _)| agent.clone());
        cx.spawn_in(window, async move |this, cx| {
            while let Ok(Some((core, to, (text, front)))) = this.update(cx, |this, _| {
                let agent = called(this)?;
                Some((this.core.clone(), this.sure_address(&agent), this.peek_fields[&agent].sending.front()?.clone()))
            }) {
                // While it waited for the one before it, that agent may have ended and another program begun.
                let sent = cx.background_executor().spawn(async move { core.call("terminal.send", json!({ "terminal": to, "text": text, "if_front": front })) }).await;
                let _ = this.update_in(cx, |this, window, cx| {
                    let Some(agent) = called(this) else { return };
                    match sent {
                        Ok(_) => { this.peek_fields.get_mut(&agent).unwrap().sending.pop_front(); }
                        Err(error) => this.not_sent(&agent, &error, window, cx),
                    }
                });
            }
        }).detach();
    }

    /// What didn't go out is in the field again, before what was written since.
    fn not_sent(&mut self, agent: &str, error: &anyhow::Error, window: &mut Window, cx: &mut Context<Self>) {
        logs::error!("cannot send what was written to {}: {}", logs::terminal(agent), logs::why(error.as_ref()));
        let Some(field) = self.peek_fields.get_mut(agent) else { return };
        let since = field.input.read(cx).value().to_string();
        let text = field.sending.drain(..).map(|(text, _)| text).chain(Some(since).filter(|text| !text.is_empty())).collect::<Vec<_>>().join("\n");
        field.input.update(cx, |input, cx| input.set_value(text, window, cx));
        // It began to ask something meanwhile: the peek says that.
        if crate::apc::error_kind(error) != Some("blocked") {
            // Without a clear no from core it may have gone out all the same.
            let unsure = if crate::apc::error_kind(error).is_none() { ". It may have been sent all the same" } else { "" };
            self.error_notice("Couldn't send the message", &format!("{error:#}{unsure}"), window, cx);
        }
    }

    /// What the agents lists call it.
    fn peek_name(&self, agent: &str) -> String {
        let said = |key: &str| self.live.get(agent)?[key].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
        said("agent_name").or_else(|| self.was_called(agent)).or_else(|| said("name")).or_else(|| said("template"))
            .or_else(|| self.program(agent)["name"].as_str().map(str::to_owned)).unwrap_or_else(|| agent.to_owned())
    }

    /// The peek with its field: `screen` is its bar and its terminal. Whoever has the keys, the field
    /// is the same but for its bar, its cursor and the color of its border.
    pub(super) fn with_peek_field(&self, screen: AnyElement, cx: &mut Context<Self>) -> AnyElement {
        let Some((agent, field)) = self.peek_field() else { return screen };
        let z = settings::z;
        let (keys, asks, empty) = (self.peek_keys, self.model.status(agent) == Some("blocked"), field.input.read(cx).value().is_empty());
        let hint = if asks { "Tab to answer with keys".to_owned() } else { format!("Message to {}", self.peek_name(agent)) };
        let line = if keys { "Tab: back to the text" } else if asks && !empty { "Tab to answer with keys" } else { "Enter sends · Shift+Enter: new line · Tab: keys to the program" };
        let (input, to) = (field.input.clone(), agent.to_owned());
        let write = div()
            .debug_selector(|| "peek-field".into())
            .relative().w_full().min_h(z(36.0)).pl(z(17.0)).pr(z(10.0)).py(z(7.0))
            .rounded(z(9.0)).border_1().border_color(c(if keys { "input" } else { "accent" })).bg(c("background"))
            .text_size(settings::Text::Normal.size()).text_color(c("foreground")).cursor_text()
            .when(!keys, |d| d.child(div().absolute().left(z(6.0)).top(z(9.0)).bottom(z(9.0)).w(z(3.0)).rounded(z(2.0)).bg(c("accent"))))
            .child(div().relative().w_full().child(Textarea::new(&field.input))
                .when(empty, |d| d.child(div().absolute().left_0().right_0().top_0().truncate().text_color(c("dim")).child(hint))));
        let foot = div()
            .flex_none().w_full().flex().flex_col().gap(z(6.0)).px(z(10.0)).pt(z(10.0)).pb(z(8.0))
            .bg(c("surface")).border_t_1().border_color(c("border"))
            // Esc closes the peek, as every box with a field.
            .key_context("Overlay")
            .capture_action(cx.listener(|this, _: &IndentInline, window, cx| this.turn_peek(window, cx)))
            .capture_action(cx.listener(move |this, enter: &Enter, window, cx| if !enter.shift {
                this.send_from_peek(&to, window, cx);
                cx.stop_propagation();
            }))
            // More keys for a new line, as in agents: Shift+Enter is the field's own.
            .capture_key_down(cx.listener(move |_, ev: &KeyDownEvent, window, cx| {
                let k = &ev.keystroke;
                let only = |held: bool| held && k.modifiers.number_of_modifiers() == 1;
                if (k.key == "enter" && only(k.modifiers.alt)) || (k.key == "j" && only(k.modifiers.control)) {
                    input.update(cx, |input, cx| input.insert("\n", window, cx));
                    cx.stop_propagation();
                }
            }))
            .on_mouse_down(MouseButton::Left, cx.listener(|this, _, window, cx| { this.peek_keys = false; this.focus_peek(window, cx); }))
            .child(write)
            .child(div().w_full().h(z(17.0)).flex().items_center().gap(z(10.0)).pl(z(18.0)).pr(z(10.0)).text_size(settings::Text::Small.size()).text_color(c("dim"))
                .child(div().flex_1().min_w_0().truncate().child(line)).when(!keys, |d| d.child(div().flex_none().child("Esc closes"))));
        div().size_full().flex().flex_col()
            // Tab never reaches the program: it goes back to the field.
            .capture_key_down(cx.listener(|this, ev: &KeyDownEvent, window, cx| {
                if this.peek_keys && ev.keystroke.key == "tab" && !ev.keystroke.modifiers.modified() { this.turn_peek(window, cx); }
            }))
            .child(div().relative().flex_1().min_h_0().w_full().flex().child(screen)
                .when(keys, |d| d.child(div().absolute().top(z(PEEK_BAR)).left_0().right_0().bottom_0().border_1().border_color(c("accent")))))
            .child(foot)
            .into_any_element()
    }

    #[cfg(test)]
    pub(super) fn peek_text(&self, agent: &str, cx: &App) -> String { self.peek_fields[agent].input.read(cx).value().to_string() }

    #[cfg(test)]
    pub(super) fn set_peek_text(&self, agent: &str, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.peek_fields[agent].input.update(cx, |input, cx| input.set_value(text.to_owned(), window, cx));
    }
}
