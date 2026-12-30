// A text prompt. Enter saves, Esc cancels.
import { View, div } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { run, props, closeOverlay, theme, terminals } from "apollo";

const TAKEN = "Agent name already in use";
// Another agent on the same machine has this name.
const isTaken = (command, name) => {
  if (command?.name !== "agent.rename" || !name) return false;
  const own = command.args?.terminal ?? "", machine = (address) => address.split("/").slice(0, -1).join("/");
  return terminals().some((k) => k.agent_name === name && k.address !== own && machine(k.address) === machine(own));
};

export default class Prompt extends View {
  init(_props, cx) {
    this.text = props()?.value ?? "";
    this.input = InputState.new({ value: this.text });
    if (this.text) this.input.set_selected_range({ start: 0, end: this.text.length });
    this.input.on("change", (_e, cx) => {
      const text = this.input.value();
      if (text !== this.text) this.taken = false;
      this.text = text;
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => this.submit(cx));
    this.inputFocused = true;
    this.input.on("focus", (_e, cx) => { this.inputFocused = true; cx.notify(); });
    this.input.on("blur", (_e, cx) => { this.inputFocused = false; cx.notify(); });
    this.input.focus();
    cx.timer.after(600, () => this.input.focus());
    this.handle = cx.focus_handle();
  }

  submit(cx) {
    const p = props();
    if (isTaken(p.command, this.text.trim())) { this.taken = true; this.input.focus(); cx.notify(); return; }
    closeOverlay(p.overlay);
    run(p.command.name, { ...(p.command.args ?? {}), [p.arg ?? "name"]: this.text });
  }

  key(e, cx) {
    if (e.key === "escape") { closeOverlay(props().overlay); cx.stop_propagation(); }
  }

  render() {
    const t = theme();
    const p = props() ?? {};
    const label = (text) => div().pt(16).pb(7).text_size("small").text_color(t.dim).child(text);
    const button = (id, text, primary, action) => h_flex().id(id).h(32).px(14).items_center().rounded(8)
      .border_1().border_color(primary ? t.solid : t.input).bg(primary ? t.solid : t.raised)
      .text_color(primary ? t.solid_foreground : t.foreground).text_size("normal").font_medium().cursor_pointer()
      .hover(s => s.opacity(0.88)).on_click(action).child(text);
    return v_flex().id("prompt").track_focus(this.handle).on_key_down((e, cx) => this.key(e, cx))
      .w_full().min_h(0).p(18).bg(t.popover).text_color(t.foreground)
      .child(h_flex().items_center().child(div().flex_1().text_size("big").font_semibold().child((p.title ?? "").replace(/^./, (c) => c.toUpperCase())))
        .child(div().text_size("small").text_color(t.dim).child("Esc")))
      .child(label(p.label ?? "Name"))
      .child(Input.new(this.input).h(36).px(10).rounded(9).border_1().border_color(this.taken ? t.blocked : this.inputFocused ? t.accent : t.input).bg(t.background).text_size("normal").text_color(t.foreground))
      .when(Boolean(this.taken || p.hint), el => el.child(div().pt(6).text_size("small").text_color(this.taken ? t.blocked : t.dim).child(this.taken ? TAKEN : p.hint)))
      .child(h_flex().pt(20).gap(8).justify_end()
        .child(button("pm-cancel", "Cancel", false, () => closeOverlay(p.overlay)))
        .child(button("pm-save", p.save ?? "Save", true, (_e, cx) => this.submit(cx))));
  }
}
