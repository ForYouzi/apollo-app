// The box of the machine being set up, drawn like its box in the sidebar: what happened last in
// its header, one question or one choice at a time below.
import { div, svg } from "gpui-kit";
import { h_flex, v_flex, Button, Input, InputState, Scrollbar, ScrollHandle } from "gpui-base";
import { closeOverlay, exec, machineLabel, openOverlay, run } from "herdr";
import { hostOf, shortened } from "./questions.js";

const I = (name) => `mods/workspace-chrome/${name}.svg`;
const MONO = "JetBrains Mono";
const TITLES = {
  password: (x) => [`${x} wants your password`, "Sign in"], code: (x) => [`${x} wants a code`, "Sign in"],
  passphrase: () => ["Unlock your SSH key", "Unlock"], pin: () => ["Enter your security key's PIN", "Continue"],
};

// A control with a focus ring that keeps a gap, so it shows on any color. `on`: what is under it.
export function ringed(t, id, on, action) {
  return Button.new(id).flex_none().m(-3).p(1).rounded(11).border(2).border_color(on + "00").cursor_pointer()
    .focus((s) => s.border_color(t.foreground)).on_click(action);
}

export function quietButton(t, id, label, on, action) {
  return ringed(t, id, on, action).child(h_flex().h(26).px(10).items_center().rounded(7).border_1().border_color(t.input).bg(t.control)
    .text_size(12).font_medium().text_color(t.foreground).whitespace_nowrap().hover((s) => s.bg(t.controlHover)).child(label));
}

export function iconButton(t, id, icon, label, action) {
  return ringed(t, id, t.canvas, action).accessibility_label(label).child(div().size(28).rounded(7).flex().items_center().justify_center()
    .text_color(t.dim).hover((s) => s.bg(t.controlHover).text_color(t.foreground)).child(svg(I(icon)).size(15)));
}

// What each step says and offers. `focus`: where the keyboard starts; `to`: what a button does.
export function words(step, x, version, name = x) {
  const puts = `This puts ${version ? `version ${version}` : "this computer's version"} in your home folder on ${x}. No administrator rights needed.`;
  const button = (label, to, primary = false) => ({ label, to, primary });
  switch (step.at) {
    case "missing": return { done: "Connected", title: step.outdated ? `herdr-core on ${x} is too old` : `herdr-core isn't on ${x} yet`,
      body: (step.outdated ? "Apollo can't talk to that version. " : "Apollo needs it there to run your terminals and agents. ") + puts,
      buttons: [button("Not now", "back"), button(step.outdated ? "Update and add" : "Install and add", "install", true)], focus: "install" };
    case "installing": return { done: "Connected", busy: true, title: `Installing herdr-core on ${x}…`, clock: true, terminal: step.slow,
      body: `This can take a few minutes. You can close this window: ${x} shows up in the sidebar when it is done.`, buttons: [button("Close", "close")] };
    case "asking": {
      const { kind, text, algorithm, fingerprint } = step.question;
      if (kind === "trust") return { terminal: true, whole: true, title: `First time connecting to ${name}`,
        body: `Compare this ${algorithm} fingerprint with the one from the person or service that runs it. If they differ, cancel.`,
        facts: fingerprint, copy: true, buttons: [button("Cancel", "back"), button("Trust and connect", "answer", true)] };
      const asker = kind === "password" || kind === "code" ? `${x} asks:` : "SSH on this computer asks:";
      if (kind === "touch") return { terminal: true, busy: true, title: "Touch your security key", asker, asks: text, buttons: [button("Cancel", "back")] };
      const [title, go] = TITLES[kind](x);
      return { terminal: true, title, asker, asks: text, field: true, buttons: [button("Cancel", "back"), button(go, "answer", true)], focus: "field" };
    }
    case "unknown": return { title: `${x} needs an answer in the terminal`, body: "Apollo doesn't know this question, so it won't answer for you.",
      facts: step.text, buttons: [button("Cancel", "back"), { ...button("Answer in the terminal", "terminal", true), icon: "terminal" }], focus: "terminal" };
    case "by-hand": return { busy: true, terminal: true, title: `Signing in to ${x} in the terminal…`, body: "Answer there. This goes on by itself when you are done.", buttons: [button("Cancel", "back")] };
    case "failed": return { done: step.during === "install" ? "Connected" : null, icon: "x", title: step.title, body: step.hint, facts: step.said ?? step.command, copy: Boolean(step.command),
      // A changed identity must not be clicked away: nothing is yellow, and the keyboard is on Back.
      buttons: step.changed ? [button("Try again", "again"), button("Back", "back")] : [button("Back", "back"), button("Try again", "again", true)], focus: step.changed ? "back" : "again" };
    case "ready": return { done: step.installed ? "Installed" : step.login ? "Signed in" : null, on: true, icon: "circle-check", title: `${x} is ready`, body: "It is in the sidebar now, with its own spaces.",
      buttons: [button(step.login ? "Done" : "Add another", step.login ? "close" : "back"), button("Open a space there", "space", true)], focus: "space" };
    case "signing": return { busy: true, terminal: true, title: `Signing in to ${x}…`, buttons: [button("Cancel", "back")] };
    default: return { busy: true, title: `Connecting to ${x}…`, body: "This can take up to 20 seconds.", buttons: [button("Cancel", "back")] };
  }
}

export class SetupBox {
  // `owner`: the dialog. Its `leave` goes back to the list, its `dismiss` closes it.
  constructor(setup, owner, cx) {
    Object.assign(this, { setup, owner, typed: "", shown: false, handles: {} });
    this.scroll = ScrollHandle.new();
    for (const to of ["back", "answer", "install", "again", "space", "close", "terminal", "whole"]) this.handles[to] = cx.focus_handle();
    cx.spawn(async (cx) => {
      const r = await exec("hc", ["--version"]).catch(() => null);
      this.version = r?.stdout.match(/\d+\.\d+\.\d+\S*/)?.[0];
      cx.notify();
    });
  }

  // Every question gets its own field: undo must not bring an answer back.
  fresh() {
    this.field?.release();
    this.field = InputState.new();
    this.field.set_masked(true);
    this.field.on("change", (_e, cx) => { this.typed = this.field.value(); cx.notify(); });
    this.field.on("submit", (_e, cx) => this.act("answer", cx));
    for (const event of ["focus", "blur"]) this.field.on(event, (_e, cx) => { this.typing = event === "focus"; cx.notify(); });
  }

  get words() {
    const { step, target, login, again } = this.setup;
    const known = step.at === "ready" ? step.name : login ? target : again?.name;
    const name = known ? machineLabel(known) : hostOf(target);
    // A quick install needs no look behind it; one that takes long may.
    const slow = Date.now() - (this.setup.began ?? Date.now()) > 15000;
    return words({ ...step, login, slow }, shortened(name), this.version, name);
  }

  // The setup moved on: called with every new step, before it is drawn.
  // An old answer is gone, and the keyboard starts where the step says.
  arrived() {
    this.since = Date.now();
    this.typed = "";
    this.shown = false;
    if (this.setup.step.at === "by-hand") return; // The keyboard is in the terminal.
    const { focus } = this.words;
    if (focus === "field") {
      this.fresh();
      this.field.focus();
    } else (this.handles[focus] ?? this.handles.whole).focus();
  }

  // Right after a step came, a key or click meant for the one before does nothing. (Esc and × always work.)
  act(to, cx) {
    const { setup, owner } = this, { step } = setup;
    if (this.drawn !== step || Date.now() - this.since < 500) return;
    if (to === "back") owner.leave(cx);
    else if (to === "close") owner.dismiss(cx);
    else if (to === "space") { run("space.new", { machine: step.name }); owner.dismiss(cx); }
    else if (to === "terminal") cx.spawn(() => this.openTerminal());
    else if (to === "install" || (to === "again" && step.during === "install")) cx.spawn(() => setup.install());
    else if (to === "again") cx.spawn(() => setup.start());
    else if (to === "answer") {
      if (step.at !== "asking" || (this.words.field && !this.typed)) return;
      const answer = this.typed;
      this.field?.set_value("");
      this.typed = "";
      cx.spawn(() => setup.answer(answer));
    }
  }

  async openTerminal() {
    const terminal = await this.setup.takeOver();
    if (!terminal || this.closed) return;
    this.overlay = openOverlay({ kind: "dialog", modal: true, width: 0.7, height: 0.6, layout: { type: "column", children: [
      { type: "block", size: { px: 36 }, content: { mod: "machine-add", props: { part: "terminal", name: shortened(hostOf(this.setup.target)) } } },
      { type: "block", content: { terminal } },
    ] } });
  }

  close() {
    if (this.closed) return;
    this.closed = true;
    if (this.overlay) closeOverlay(this.overlay);
    this.field?.release();
    return this.setup.cancel();
  }

  button(t, { label, to, primary, icon }) {
    const off = to === "answer" && this.words.field && !this.typed;
    const [bg, fg, border] = off ? [t.canvas, t.dim, t.border] : primary ? [t.accent, t.accent_foreground, t.accent] : [t.control, t.foreground, t.input];
    return ringed(t, `ma-${to}`, t.card, (_e, cx) => this.act(to, cx)).track_focus(this.handles[to]).tab_index(0).disabled(Boolean(off))
      .child(h_flex().h(32).px(14).gap(7).items_center().justify_center().rounded(8).border_1().border_color(border).bg(bg).text_color(fg)
        .text_size(12.5).font_medium().whitespace_nowrap().when(!off, (el) => el.hover((s) => primary ? s.opacity(0.9) : s.bg(t.controlHover)))
        .when(Boolean(icon), (el) => el.child(svg(I(icon)).size(13).flex_none())).child(label));
  }

  link(t, id, icon, label, action) {
    return ringed(t, id, t.card, action).child(h_flex().h(26).px(6).gap(6).items_center().rounded(7).text_size(12).text_color(t.dim)
      .hover((s) => s.text_color(t.foreground)).when(Boolean(icon), (el) => el.child(svg(I(icon)).size(13).flex_none())).child(label));
  }

  // SSH's or the machine's own words: a fingerprint, a command, an error.
  facts(t, text, copy) {
    return h_flex().w_full().min_h(36).pl(12).pr(6).py(5).gap(8).items_center().rounded(8).bg(t.canvas).border_1().border_color(t.border)
      .child(v_flex().flex_1().min_w(0).children(text.split("\n").map((line) =>
        div().w_full().min_w(0).font_family(MONO).text_size(12).line_height("18px").text_color(t.foreground).child(line))))
      .when(Boolean(copy), (el) => el.child(quietButton(t, "ma-copy", this.copied === text ? "Copied" : "Copy", t.canvas,
        (_e, cx) => { cx.write_to_clipboard(text); this.copied = text; cx.notify(); })));
  }

  header(t, w) {
    const { target, login, again } = this.setup, known = login ? target : again?.name, name = known ? machineLabel(known) : hostOf(target);
    const from = this.owner.addressOf(target);
    return h_flex().flex_none().w_full().min_h(40).px(14).py(6).gap(9).items_center().border_b(1).border_color(t.border)
      .child(svg(I("server")).size(15).flex_none().text_color(t.muted))
      .child(h_flex().id("ma-name").flex_1().min_w(90).gap(8).items_center().tooltip(target)
        .child(div().min_w(0).text_size(13).line_height("18px").font_medium().when(!w.whole, (el) => el.whitespace_nowrap().overflow_hidden().text_ellipsis_middle()).child(name))
        .when(Boolean(from) && from !== name, (el) => el.child(div().flex_1().min_w(0).whitespace_nowrap().overflow_hidden().text_ellipsis_middle()
          .font_family(MONO).text_size(11.5).text_color(t.dim).child(from))))
      .when(Boolean(w.done), (el) => el.child(h_flex().flex_none().gap(4).items_center().text_size(12).text_color(t.muted)
        .child(svg(I("check")).size(12).text_color(t.ansi2)).child(w.done)))
      .when(Boolean(w.terminal && this.setup.terminal), (el) => el.child(this.link(t, "ma-show-terminal", "terminal", "Show terminal", (_e, cx) => cx.spawn(() => this.openTerminal()))))
      .when(Boolean(w.on), (el) => el.child(div().size(7).flex_none().rounded(4).bg(t.ansi2)));
  }

  answer(t) {
    const { again } = this.setup.step;
    const edge = again && !this.typed ? t.danger : this.typing ? t.accent : t.dim;
    return v_flex().w_full().gap(6).pb(14)
      .child(h_flex().w_full().h(36).pl(12).pr(4).gap(8).items_center().rounded(8).bg(t.canvas).border(1.5).border_color(edge)
        .child(Input.new(this.field).id("ma-field").flex_1().min_w(0).text_size(this.shown ? 13 : 15).text_color(t.foreground).when(this.shown, (el) => el.font_family(MONO)))
        .child(this.link(t, "ma-show", null, this.shown ? "Hide" : "Show", (_e, cx) => {
          this.shown = !this.shown;
          this.field.set_masked(!this.shown);
          this.field.focus();
          cx.notify();
        })))
      .child(again && !this.typed
        ? h_flex().gap(6).items_center().text_color(t.danger).child(svg(I("x")).size(13).flex_none()).child(div().text_size(12).line_height("17px").child("That didn't work. Try again."))
        : div().text_size(12).line_height("17px").text_color(t.dim).child("Goes only to SSH. Apollo doesn't keep it."));
  }

  // Where the text goes on, as a thumb that is easy to see: the shared scrollbar under it is faint.
  more(t) {
    const all = this.scroll.content_size().height, view = this.scroll.viewport_size().height;
    if (all <= view + 1) return null;
    return div().absolute().right(3).top(4 + this.scroll.offset().y * view / all).w(4).h(Math.max(24, (view - 8) * view / all)).rounded(2).bg(t.dim);
  }

  render(t, narrow) {
    this.drawn = this.setup.step;
    const w = this.words, more = this.more(t), seconds = Math.max(0, Math.floor((Date.now() - (this.setup.began ?? Date.now())) / 1000));
    const said = v_flex().w_full().gap(w.asks ? 6 : 10)
      .child(v_flex().w_full().gap(4)
        .child(h_flex().gap(8).items_start()
          .when(Boolean(w.busy), (el) => el.child(div().h(22).flex().items_center().child(svg(I("spinner")).size(14).flex_none().text_color(t.working).spin(900))))
          .when(Boolean(w.icon), (el) => el.child(div().h(22).flex().items_center().child(svg(I(w.icon)).size(15).flex_none().text_color(w.on ? t.ansi2 : t.danger))))
          .child(div().flex_1().min_w(0).text_size(15).line_height("22px").text_color(t.foreground).child(w.title))
          .when(Boolean(w.clock && this.setup.began), (el) => el.child(div().flex_none().font_family(MONO).text_size(12).line_height("22px").text_color(t.dim)
            .child(`${Math.floor(seconds / 60)}:${String(seconds % 60).padStart(2, "0")}`))))
        .when(Boolean(w.body), (el) => el.child(div().text_size(13).line_height("19px").text_color(t.muted).child(w.body))))
      .when(Boolean(w.facts), (el) => el.child(this.facts(t, w.facts, w.copy)))
      .when(Boolean(w.asks), (el) => el.child(v_flex().w_full().gap(4)
        .child(div().text_size(12).line_height("17px").text_color(t.dim).child(w.asker))
        .child(div().w_full().min_w(0).font_family(MONO).text_size(12.5).line_height("18px").text_color(t.foreground).child(w.asks))));
    return v_flex().id("ma-box").track_focus(this.handles.whole).w_full().min_h(0).rounded(11).border_1().border_color(t.border).bg(t.card).overflow_hidden()
      .child(this.header(t, w))
      .child(v_flex().relative().w_full().min_h(0).flex_shrink(1)
        .child(v_flex().id("ma-said").w_full().min_h(0).flex_shrink(1).overflow_y_scroll().track_scroll(this.scroll)
          .on_scroll_wheel((_e, cx) => cx.notify()).on_size_change((_size, cx) => cx.notify())
          // The steps of an install keep one height, so nothing jumps under the pointer.
          .child(v_flex().w_full().flex_none().px(14).pt(14).pb(6).when(!w.field, (el) => el.min_h(narrow ? 126 : 104)).child(said)))
        .child(Scrollbar.vertical("ma-said").absolute().inset_0())
        .when(Boolean(more), (el) => el.child(more)))
      .child(v_flex().flex_none().w_full().px(14).pt(w.field ? 1 : 10).pb(14)
        .when(Boolean(w.field), (el) => el.child(this.answer(t)))
        .child(h_flex().w_full().flex_wrap().justify_end().gap(8).items_center().children(w.buttons.map((b) => this.button(t, b)))));
  }
}
