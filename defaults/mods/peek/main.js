// The bar on top of the card with a peeked agent (an overlay the agents list opens for a
// sub-agent, or a terminal address link): who it is, how it's doing and for how long, ↗ to
// go to its pane (or, without one, keep it as a tab: `terminal.keep`), ✕ to close. Its
// program has the keyboard, Esc too, so the bar says which key closes it.
// Props: { terminal, overlay }.

import { View, div, image, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { agents, terminals, panes, spaces, run, theme, props, closeOverlay, directKey, window } from "apollo";

const SPIN = ["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"];
// The icon from the app's program table: a one-color glyph or a picture.
function icon(p, size, color) {
  if (!p?.icon) return null;
  return p.tint ? svg(p.icon).size(size).flex_none().text_color(color) : image(p.icon).w(size).h(size).flex_none();
}
const HELD = { ctrl: "⌃", alt: "⌥", shift: "⇧", cmd: "⌘", super: "⌘" }, BESIDE = { cmd: "Super+", super: "Super+", ctrl: "Ctrl+", alt: "Alt+", shift: "Shift+" };
// "cmd-w" as the system writes it.
function spelled(key, mac) {
  const parts = key?.split("-") ?? [], last = parts.pop() ?? "", order = Object.keys(HELD);
  return parts.sort((a, b) => order.indexOf(a) - order.indexOf(b)).map((part) => (mac ? HELD : BESIDE)[part] ?? `${part}-`).join("") + last.toUpperCase();
}
function age(since) {
  const minutes = Math.floor((Date.now() - since) / 60000), hours = Math.floor(minutes / 60);
  return minutes < 1 ? "<1m" : minutes < 60 ? `${minutes}m` : hours < 24 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}
const WORDS = { working: "working", blocked: "needs you", done: "finished", idle: "idle" };

export default class Peek extends View {
  init(_props, cx) {
    // How long it has been doing it.
    cx.timer.every(20000, (cx) => cx.notify());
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
      .flex_none()
      .px(8)
      .py(2)
      .rounded(6)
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
    const home = panes().some((p) => p.terminal === terminal);
    // A pane stays on its terminal's machine: without a space there, nothing can keep it. One in the
    // background gets a new space.
    const listed = agents().find((a) => a.address === terminal), background = Boolean(listed?.background);
    const machine = terminal?.includes("/") ? terminal.split("/")[0] : null, on = (address) => address?.includes("/") ? address.split("/")[0] : null;
    // One that an agent on another machine started gets a part of that one's space there, when there is none yet.
    const room = home || background || listed?.starter_closed || (k?.parent && on(k.parent) !== machine) || spaces().some((s) => (s.machine ?? null) === machine);
    // One that another agent started: "↳ tests · working · from claude".
    const child = !home && Boolean(listed?.starter), dot = () => div().flex_none().text_color(t.dim).child("·");
    const glyph = st === "working" ? SPIN[0] : st === "idle" ? "○" : st ? "●" : "·";
    const key = spelled(directKey("tab.close") ?? directKey("pane.close"), window()?.platform === "macos");
    return h_flex()
      .size_full()
      .pl(12)
      .pr(6)
      .gap(8)
      .items_center()
      .bg(t.surface)
      .border_b(1)
      .border_color(t.border)
      .text_size("small")
      .when(!child, (el) => el.child(div().w(12).flex_none().text_color(t[st] ?? t.dim).when(st === "working", (el) => el.frames(SPIN, 90)).child(glyph)))
      .when(child, (el) => el.child(svg("mods/workspace-chrome/corner-down-right.svg").size(12).flex_none().text_color(t.dim)))
      .when(Boolean(pic), (el) => el.child(pic))
      .child(div().truncate().font_semibold().text_color(t.foreground).child(k?.names.short ?? terminal ?? ""))
      .when(Boolean(listed?.starter_closed), (el) => el.child(dot()).child(div().flex_none().text_color(t.dim).child("its starter is closed")).child(dot()))
      .when(child, (el) => el.child(dot()))
      .when(Boolean(st), (el) => el.child(div().flex_none().text_color(t[st] ?? t.dim).child(WORDS[st] ?? st)))
      .when(Boolean(st && listed?.since), (el) => el.child(div().flex_none().text_color(t.dim).child(age(listed?.since))))
      .when(child && Boolean(parent), (el) => el.child(dot()))
      .when(Boolean(parent), (el) => el.child(div().truncate().text_color(t.dim).child(`from ${parent?.names.short}`)))
      .child(div().flex_1())
      .when(room, (el) =>
        el.child(
          this.button(t, "keep", home ? "↗ Go to its pane" : "↗ Keep as a tab", () => {
            run(home ? "pane.focus" : "terminal.keep", { terminal });
            closeOverlay(overlay);
          }),
        ),
      )
      .child(this.button(t, "close", key ? `✕  ${key}` : "✕", () => closeOverlay(overlay)).bg(t.hover).text_color(t.foreground));
  }
}
