// Terminals layout's draggable top bar: space picker, tabs, and window controls.

import { View, div, svg, image } from "gpui-kit";
import { h_flex } from "gpui-base";
import { spaces, panes, machines, machineLabel, run, theme, home, layout, openOverlay, settings, window as win } from "apollo";

const C = {
  tray: "#1d1f22",
  // The shown tab stands out; a hovered one only hints, so the two never look alike.
  tab: "#34373c",
  tabEdge: "#4a4d53",
  hover: "#ffffff07",
  edge: "#383b40",
  chip: "#252628",
  text: "#e8e9eb",
  dim: "#8b8f95",
};

function folder(cwd) {
  if (!cwd) return "";
  const h = home();
  return cwd === h ? "~" : cwd.startsWith(h + "/") ? "~" + cwd.slice(h.length) : cwd;
}

// The pane a tab's tab speaks for: the focused one, else its agent, else the first.
function lead(all, id) {
  const mine = all.filter((p) => p.tab === id);
  return mine.find((p) => p.focused) ?? mine.find((p) => p.program?.agent) ?? mine[0];
}

// The other machines that something in a tab runs on, as its panes show it now: the tab has one sign for them, crossed out while one is away.
const isAway = (machine) => machines().some((m) => m.name === machine && !m.connected);
const machinesIn = (id, all) => [...new Set(all.filter((p) => p.tab === id).map((p) => p.shown || p.terminal || p.pane || "").filter((of) => of.includes("/")).map((of) => of.split("/")[0]))];

// The program's tile from the app's table: its color, its glyph (or logo) on it.
function tile(t, p) {
  const g = p?.program;
  const dot = p?.status && p.status !== "idle" ? t[p.status] : null;
  return div()
    .relative()
    .flex_none()
    .w(26)
    .h(26)
    .rounded(7)
    .border_1()
    .border_color("#ffffff14")
    .bg(g?.tile ?? C.chip)
    .flex()
    .items_center()
    .justify_center()
    .when(Boolean(g?.icon), (el) =>
      el.child(g.tint ? svg(g.icon).size(15).text_color(g.color ?? C.text) : image(g.icon).w(15).h(15)),
    )
    .when(Boolean(dot), (el) =>
      el.child(div().absolute().top(-4).right(-4).w(11).h(11).rounded_full().border_2().border_color(C.tray).bg(dot)),
    );
}

// A control in the draggable bar: the press is its own, not the window's
// (a right press there would open the system's window menu).
function own(el) {
  return el.on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_mouse_down("right", (_e, cx) => cx.stop_propagation());
}

function windowButton(id, icon, command) {
  return own(
    div()
      .id(id)
      .flex_none()
      .w(24)
      .h(24)
      .rounded_full()
      .flex()
      .items_center()
      .justify_center()
      .bg(C.chip)
      .text_color(C.dim)
      .cursor_pointer()
      .hover((s) => s.bg(C.edge).text_color(C.text))
      .on_click(() => run(command))
      .child(svg(`mods/terminals-bar/${icon}.svg`).size(14)),
  );
}

function iconButton(id, icon, onClick) {
  return own(div())
    .id(id)
    .flex_none()
    .p(7)
    .rounded(8)
    .text_color(C.dim)
    .cursor_pointer()
    .hover((s) => s.bg(C.chip).text_color(C.text))
    .on_click(onClick)
    .child(svg(`mods/terminals-bar/${icon}.svg`).size(17));
}

export default class TerminalsBar extends View {
  // A tab can be dragged over the panes. Resting on another one meanwhile brings that to the front.
  press(id) {
    this.pressed = id;
    run("tab.drag", { id });
  }

  let_go() {
    this.pressed = null;
    this.resting?.cancel();
    this.resting = null;
  }

  rest(id, on, cx) {
    this.resting?.cancel();
    this.resting = on && this.pressed && this.pressed !== id ? cx.timer.after(300, () => { this.resting = null; if (this.pressed) run("tab.drag", { id: this.pressed, to: id }); }) : null;
  }

  // The app drags a pane. It only has to hear which tab the pointer is over, or that it is beside them.
  over(id, on) {
    if (panes().some(p => p.dragged)) run("pane.drag", on ? { over: id } : { over: id, leave: true });
  }

  // From the + to the free part, and back, it stays beside the tabs.
  free(part, on) {
    // The end of a hover can be left out, after a key for one. So each start is told, and nothing is kept for the next drag.
    this.beside ??= new Set();
    if (!panes().some(p => p.dragged)) { this.beside.clear(); return; }
    if (on) this.beside.add(part); else this.beside.delete(part);
    if (on || !this.beside.size) this.over("new", on);
  }

  render() {
    const t = theme();
    const space = spaces().find((p) => p.active);
    if (!space) return div();
    const all = panes(), dragged = all.some((p) => p.dragged), mark = (s) => s.bg(`${t.accent}2e`);
    if (!dragged) this.beside?.clear();
    const w = win() ?? {};

    const tab = (c) => {
      const p = lead(all, c.id);
      const where = folder(p?.cwd);
      const far = machinesIn(c.id, all), lost = far.some(isAway);
      return own(h_flex())
        .id(`tm-${c.id}`)
        .flex_shrink(1)
        .w(260)
        .min_w(0)
        .h_full()
        .pl(5)
        .pr(12)
        .gap(9)
        .items_center()
        .rounded(13)
        .border_1()
        .cursor_pointer()
        .text_size("normal")
        .when(c.active, (el) => el.bg(C.tab).border_color(C.tabEdge))
        .when(!c.active, (el) => el.border_color("#00000000"))
        .when(!c.active || dragged, (el) => el.hover((s) => dragged ? mark(s) : s.bg(C.hover)))
        .on_click(() => run("tab.select", { id: c.id }))
        .on_mouse_down("left", () => this.press(c.id))
        .on_hover((on, cx) => { this.rest(c.id, on, cx); this.over(c.id, on); })
        .on_mouse_down("right", () =>
          openOverlay({ mod: "menu", kind: "popup", width: 200, props: { tab: "tab", target: { id: c.id, space: c.part.id } } }),
        )
        .when(far.length > 0, (el) => el.child(div().id(`tm-far-${c.id}`).flex_none().when(!dragged, (el) => el.tooltip(far.map((m) => `${machineLabel(m)}${isAway(m) ? " (away)" : ""}`).join(", ")))
          .child(svg(`mods/workspace-chrome/${lost ? "server-off" : "server"}.svg`).size(14).text_color(lost ? t.blocked : C.dim))))
        .child(tile(t, p))
        .child(
          h_flex()
            .min_w(0)
            .gap(6)
            .truncate()
            .child(div().flex_none().text_color(c.active ? C.text : "#c4c6ca").child(c.title))
            .when(Boolean(where), (el) => el.child(div().truncate().text_color(C.dim).child(where))),
        );
    };

    return h_flex()
      .size_full()
      .gap(8)
      .items_center()
      .on_window_mouse_move((e) => { if (e.pressed_button !== "left") this.let_go(); })
      .on_mouse_up("left", () => this.let_go())
      // macOS: the window buttons sit here (the layout's traffic_lights), as wide at every zoom.
      .when(w.platform === "macos" && w.titlebar === "none" && !w.fullscreen, (el) => el.pl(Math.max(72, ((layout()?.traffic_lights?.[0] ?? 16) + 64) / settings().zoom - 6)))
      .child(
        own(h_flex())
          .id("tm-space")
          .flex_none()
          .h(30)
          .pl(10)
          .pr(12)
          .gap(8)
          .items_center()
          .rounded_full()
          .bg(C.chip)
          .cursor_pointer()
          .text_size("normal")
          .text_color(C.dim)
          .hover((s) => s.text_color(C.text))
          .on_click(() => openOverlay({ mod: "picker", kind: "popup", at: "top", offset: 40, width: 640, height: 0.8 }))
          .child(svg("mods/terminals-bar/stack.svg").size(15))
          .child(div().max_w(160).truncate().text_color(C.text).child(space.name)),
      )
      .child(
        h_flex()
          .flex_shrink(1)
          .min_w(0)
          .h(36)
          .p(3)
          .gap(3)
          .rounded(16)
          .bg(C.tray)
          // A space on several machines has a part on each, with the same mark.
          .children((space.group ? spaces().filter((s) => s.group === space.group) : [space]).flatMap((part) => part.tabs.map((c) => tab({ ...c, part, active: c.active && part.id === space.id })))),
      )
      .child(div().id("tm-free").flex_1().h_full().on_hover((on) => this.free("free", on)).when(dragged, (el) => el.hover(mark)))
      .child(iconButton("tm-keys", "command", () => run("app.palette")))
      .child(iconButton("tm-new", "plus", () => run("tab.new", { space: space.id })).on_hover((on) => this.free("new", on)))
      .when(Boolean(w.buttons), (el) =>
        el.child(
          h_flex()
            .flex_none()
            .pl(6)
            .pr(4)
            .gap(8)
            .child(windowButton("tm-min", "win-min", "window.minimize"))
            .child(windowButton("tm-max", w.maximized ? "win-restore" : "win-max", "window.maximize"))
            .child(windowButton("tm-close", "win-close", "window.close")),
        ),
      );
  }
}
