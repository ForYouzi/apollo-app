// The name of a machine added here. Only this computer uses it: nothing changes on the machine.
import { div, svg } from "gpui-kit";
import { h_flex, v_flex, Input, InputState } from "gpui-base";
import { hc, machineLabel, machines, run, setShared, shared } from "herdr";
import { iconButton, quietButton, ringed } from "./box.js";

// herdr-core takes small letters and no spaces. Apollo keeps the name as it was typed, and shows that.
export const cleanName = (text) => text.trim().toLowerCase().replace(/\s+/g, "-");
const RULES = "Use up to 32 letters, digits, spaces, - _ or . and start with a letter or digit. Names like t7 are for terminals.";
const typedName = (text) => text.trim().replace(/\s+/g, " ");

export class RenameMachine {
  // `target`: how ssh reaches it, shown under the name. `done` closes the dialog.
  constructor(name, target, done) {
    const text = machineLabel(name);
    Object.assign(this, { name, target, done, text, was: text, problem: null, saving: false, typing: true });
    this.input = InputState.new({ value: text });
    this.input.set_selected_range({ start: 0, end: text.length });
    this.input.on("change", (_e, cx) => { this.text = this.input.value(); this.problem = null; cx.notify(); });
    this.input.on("submit", (_e, cx) => this.save(cx));
    for (const event of ["focus", "blur"]) this.input.on(event, (_e, cx) => { this.typing = event === "focus"; cx.notify(); });
    this.input.focus();
  }

  get ready() { return !this.saving && Boolean(cleanName(this.text)); }

  save(cx) {
    if (!this.ready) return;
    const name = cleanName(this.text), typed = typedName(this.text);
    if (typed === this.was) return this.done(cx);
    // herdr-core does not know the disconnected ones, and would give their names away.
    if (name !== this.name && machines().some((m) => m.name === name)) return this.refuse(`Another machine is already called ${name}.`, cx);
    // Only how it reads changes, or it is disconnected: herdr-core has nothing to say.
    const off = machines().some((m) => m.name === this.name && m.off);
    if (off && (!/^[a-z0-9][a-z0-9._-]{0,31}$/.test(name) || /^t\d/.test(name))) return this.refuse(RULES, cx);
    if (off || name === this.name) {
      run("machine.rename", { machine: this.name, name: typed });
      return this.done(cx);
    }
    this.saving = true;
    cx.notify();
    cx.spawn(async (cx) => {
      const r = await hc(["machine", "rename", "--json", "--", this.name, name]).catch((e) => ({ code: 1, stderr: String(e?.message ?? e) }));
      this.saving = false;
      if (r.code === 0) {
        const { [this.name]: _, ...others } = shared("machines.names") ?? {};
        setShared("machines.names", typed === name ? others : { ...others, [name]: typed });
        return this.done(cx);
      }
      let error;
      try { error = JSON.parse(r.stdout || r.stderr).error; } catch {}
      this.refuse(error?.kind === "name_taken" ? `Another machine is already called ${name}.`
        : error?.message?.startsWith("bad name") ? RULES
        : error?.message || (r.stderr || r.stdout || "").trim() || "herdr-core didn't answer.", cx);
    });
  }

  refuse(problem, cx) {
    this.problem = problem;
    this.input.focus();
    cx.notify();
  }

  render(t) {
    const name = cleanName(this.text), off = !this.ready;
    const [bg, fg, border] = off ? [t.canvas, t.dim, t.border] : [t.accent, t.accent_foreground, t.accent];
    return v_flex().w_full().min_h(0).gap(12)
      .child(h_flex().flex_none().gap(6).items_center()
        .child(div().flex_1().min_w(0).truncate().text_size(20).font_semibold().child(`Rename ${this.was}`))
        .child(iconButton(t, "ma-esc", "x", "Close Rename", (_e, cx) => this.done(cx))))
      .child(v_flex().w_full().rounded(11).border_1().border_color(t.border).bg(t.card).overflow_hidden()
        .child(h_flex().w_full().h(40).px(14).gap(9).items_center().border_b(1).border_color(t.border)
          .child(svg("mods/workspace-chrome/server.svg").size(15).flex_none().text_color(t.muted))
          .child(div().flex_1().min_w(0).truncate().font_family("JetBrains Mono").text_size(12).text_color(t.dim).child(this.target ?? this.name)))
        .child(v_flex().w_full().px(14).pt(14).pb(14).gap(6)
          .child(div().text_size(12).line_height("17px").text_color(t.dim).child("Name in Apollo"))
          .child(h_flex().w_full().h(36).px(12).items_center().rounded(8).bg(t.canvas).border(1.5).border_color(this.problem ? t.danger : this.typing ? t.accent : t.dim)
            .child(Input.new(this.input).id("ma-name").flex_1().min_w(0).text_size(13).text_color(t.foreground)))
          .child(div().text_size(12).line_height("17px").text_color(this.problem ? t.danger : t.dim).child(this.problem
            ?? (name && name !== this.text.trim() ? `Commands use ${name}.` : "Its terminals keep running. Commands use the new name from then on.")))
          .child(h_flex().w_full().pt(8).justify_end().gap(8).items_center()
            .child(quietButton(t, "ma-cancel", "Cancel", t.card, (_e, cx) => this.done(cx)))
            .child(ringed(t, "ma-save", t.card, (_e, cx) => this.save(cx)).disabled(off)
              .child(h_flex().h(26).px(14).items_center().rounded(7).border_1().border_color(border).bg(bg).text_color(fg)
                .text_size(12).font_medium().whitespace_nowrap().child(this.saving ? "Saving…" : "Save"))))));
  }
}
