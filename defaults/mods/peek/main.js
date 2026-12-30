// The bar on top of a peeked agent (an overlay the agents list opens for a
// sub-agent, or a terminal address link): who it is and how it's doing, ↗ to
// go to its pane (or, without one, keep it as a tab: `terminal.keep`), ✕ to close.
// Props: { terminal, overlay }.

import { View, div, image, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { agents, terminals, panes, spaces, run, theme, props, closeOverlay } from "apollo";

const SPIN = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
// The icon from the app's program table: a one-color glyph or a picture.
function icon(p, size, color) {
  if (!p?.icon) return null;
  return p.tint ? svg(p.icon).size(size).flex_none().text_color(color) : image(p.icon).w(size).h(size).flex_none();
}
const WORDS = { working: "working", blocked: "needs you", done: "finished", idle: "idle" };

export default class Peek extends View {
  init(_props, cx) {
  }

  term() {
    return terminals().find((t) => t.address === props()?.terminal);
  }

  status() {
    const addr = props()?.terminal;
    return agents().find((a) => a.pane && a.address === addr)?.status ?? this.term()?.status ?? null;
  }

  button(t, id, label, onClick) {
    return div()
      .id(id)
      .px(8)
      .py(2)
      .rounded(5)
      .text_color(t.muted)
      .cursor_pointer()
      .hover((s) => s.bg(t.hover).text_color(t.foreground))
      .on_click(onClick)
      .child(label);
  }

  render() {
    const t = theme();
    const { terminal, overlay } = props() ?? {};
    const k = this.term();
    const st = this.status();
    const pic = icon(k?.program, 14, t.foreground);
    const parent = k?.parent ? terminals().find((p) => p.address === k.parent) : null;
    const pane = panes().find((p) => p.terminal === terminal), home = Boolean(pane);
    const given = (k) => k?.agent_name || panes().find((p) => p.terminal === k?.address)?.name;
    // What an agent says it is at work on, without its status glyph, as its card shows it.
    const doing = (k) => k.program?.agent && k.title !== k.address ? (k.title ?? "").replace(/^[^\p{L}\p{N}\p{Ps}\p{Pi}]+/u, "").trim() : "";
    // A pane stays on its terminal's machine: without a space there, nothing can keep it. One in the
    // background gets a new space.
    const listed = agents().find((a) => a.address === terminal), background = Boolean(listed?.background);
    // Its card calls it by what its pane and its tab were called, or by what it is at work on.
    const was = background && !listed.starter ? listed.pane_name || (listed.tab_name !== k?.program?.name && listed.tab_name) || doing(k) : "";
    const machine = terminal?.includes("/") ? terminal.split("/")[0] : null, room = home || background || spaces().some((s) => (s.machine ?? null) === machine);
    // One that another agent started: "↳ tests · working · from claude".
    const child = !home && Boolean(listed?.starter), dot = () => div().flex_none().text_color(t.dim).child("·");
    const glyph = st === "working" ? SPIN[0] : st === "idle" ? "○" : st ? "●" : "·";
    return h_flex()
      .size_full()
      .px(12)
      .gap(8)
      .items_center()
      .bg(t.surface)
      .border_b(1)
      .border_color(t.border)
      .text_size("small")
      .when(!child, (el) => el.child(div().w(12).flex_none().text_color(t[st] ?? t.dim).when(st === "working", (el) => el.frames(SPIN, 90)).child(glyph)))
      .when(child, (el) => el.child(svg("mods/workspace-chrome/corner-down-right.svg").size(12).flex_none().text_color(t.dim)))
      .when(Boolean(pic), (el) => el.child(pic))
      .child(div().truncate().font_semibold().text_color(t.foreground).child(given(k) || was || (!st && pane?.default_name) || k?.name || k?.template || k?.program?.name || terminal || ""))
      .when(child, (el) => el.child(dot()))
      .when(Boolean(st), (el) => el.child(div().flex_none().text_color(t[st] ?? t.dim).child(WORDS[st] ?? st)))
      .when(child && Boolean(parent), (el) => el.child(dot()))
      .when(Boolean(parent), (el) => el.child(div().truncate().text_color(t.dim).child(`from ${given(parent) || parent.name || doing(parent) || parent.program?.name || parent.address}`)))
      .child(div().flex_1())
      .when(room, (el) =>
        el.child(
          this.button(t, "keep", home ? "↗ go to" : "↗ keep", () => {
            run(home ? "pane.focus" : "terminal.keep", { terminal });
            closeOverlay(overlay);
          }),
        ),
      )
      .child(this.button(t, "close", "✕", () => closeOverlay(overlay)));
  }
}
