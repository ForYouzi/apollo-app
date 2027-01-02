import { View, div, svg, image } from "gpui-kit";
import { h_flex, ScrollHandle } from "gpui-base";
import { spaces, panes, machines, machineLabel, run, openOverlay, theme, window, shared, layout, settings } from "apollo";

function find(node, id) {
  if (node?.id === id) return node;
  for (const child of node?.children ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
  return null;
}

// The page that takes the terminals' place: the stack with the tab's block and Changes in it.
function findPage(node) {
  const children = node?.children ?? [], page = children.find(c => c.content?.mod === "changes"), tab = children.find(c => c.content?.tab);
  if (node?.type === "stack" && page && tab) return { stack: node.id, page: page.id, tab: tab.id, on: node.active === page.id };
  for (const child of children) {
    const found = findPage(child);
    if (found) return found;
  }
  return null;
}

// A space on several machines has a part on each, with the same mark. Its tabs are those of all of them.
const partsOf = space => space?.group ? spaces().filter(s => s.group === space.group) : space ? [space] : [];
const tabsOf = space => partsOf(space).flatMap(part => part.tabs.map(tab => ({ ...tab, part, active: tab.active && part.id === space.id })));

// The other machines that something in a tab runs on, as its panes show it now: the tab has one sign for them, crossed out while one is away.
const isAway = (machine) => machines().some((m) => m.name === machine && !m.connected);
const machinesIn = (id, all) => [...new Set(all.filter((p) => p.tab === id).map((p) => p.shown || p.terminal || p.pane || "").filter((of) => of.includes("/")).map((of) => of.split("/")[0]))];

export default class Tabs extends View {
  init() {
    this.pressed = null;
    this.scroll = ScrollHandle.new();
    try { this.panels = JSON.parse(localStorage.getItem("panels") ?? "{}"); } catch { this.panels = {}; }
    if (!this.panels || typeof this.panels !== "object" || Array.isArray(this.panels)) this.panels = {};
    this.swipe = { acc: 0, steps: 0, at: 0, last: 0 };
  }

  // The button is up, or Escape ended it.
  let_go() {
    this.pressed = null;
    this.resting?.cancel();
    this.resting = null;
  }

  // Resting on a tab while another one is dragged brings it to the front, so that the other can go into it.
  rest(id, on, cx) {
    this.resting?.cancel();
    this.resting = null;
    if (on && this.pressed !== null && this.pressed !== id)
      this.resting = cx.timer.after(300, () => { this.resting = null; if (this.pressed !== null) run("tab.drag", { id: this.pressed, to: id }); });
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

  // One tab per wheel notch. A touchpad or smooth-scrolling mouse sends many
  // small events per gesture: a short swipe or one smoothed notch (about
  // 25 px) switches one tab, a longer swipe keeps going a tab per 60 px, at
  // most one every 100 ms so each shows.
  wheel(e) {
    if (e.delta_lines) {
      if (e.delta_lines.y) run(e.delta_lines.y > 0 ? "tab.prev" : "tab.next");
      return;
    }
    const s = this.swipe, now = Date.now();
    // Phases often arrive only as moves (a macOS touchpad included): a pause
    // or a turn starts a new gesture.
    if (e.touch_phase === "started" || now - s.at > 250 || e.delta.y * s.acc < 0) Object.assign(s, { acc: 0, steps: 0 });
    s.at = now;
    s.acc += e.delta.y;
    const need = s.steps ? 60 : 20;
    if (Math.abs(s.acc) < need || now - s.last < 100) return;
    s.acc -= Math.sign(s.acc) * need;
    s.steps++;
    s.last = now;
    run(e.delta.y > 0 ? "tab.prev" : "tab.next");
  }

  // The side panel is remembered per space: switching shows that space's choice
  // (closed if it never had one), and opening or closing it records it.
  syncPanel(space, panel, body, enabled) {
    if (!space || !panel) return;
    const now = panel.hidden ? null : body?.active ?? null;
    if (space.id !== this.space) {
      const first = this.space === undefined;
      this.space = space.id; this.pending = null;
      if (!(first && !(space.id in this.panels))) {
        const stored = this.panels[space.id] ?? null, want = enabled.includes(stored) ? stored : null;
        if (want !== now) {
          this.pending = { want, until: Date.now() + 1000 };
          if (want) { run("layout.select", { stack: "panel-body", child: want }); run("layout.show", { id: "panel" }); }
          else run("layout.hide", { id: "panel" });
          return;
        }
      }
    }
    // Until the restore lands (or something else won), the old state isn't a choice.
    if (this.pending) {
      if (this.pending.want !== now && Date.now() < this.pending.until) return;
      this.pending = null;
    }
    if (this.panels[space.id] === now) return;
    this.panels[space.id] = now;
    localStorage.setItem("panels", JSON.stringify(this.panels));
  }

  render() {
    const t = theme();
    const space = spaces().find(p => p.active);
    const shown = tabsOf(space);
    const active = shown.findIndex(tab => tab.active);
    const selected = shown[active]?.id;
    if (selected !== this.selected || active !== this.selectedIndex) {
      this.selected = selected;
      this.selectedIndex = active;
      if (active >= 0) this.scroll.scroll_to_item(active);
    }
    const dragged = panes().some(p => p.dragged);
    if (!dragged) this.beside?.clear();
    const stop = (_e, cx) => cx.stop_propagation();
    const button = (id, label, action) => div().id(id).size(26).flex_none().flex().items_center().justify_center().rounded(6).text_color(t.dim).hover(s => s.bg(t.hover).text_color(t.foreground))
      .on_mouse_down("left", stop).on_click(action).child(label);
    const item = (c, i) => {
      const lead = panes().find(p => p.tab === c.id && p.program?.agent) ?? panes().find(p => p.tab === c.id);
      const program = lead?.program;
      const name = c.title;
      const far = machinesIn(c.id, panes()), lost = far.some(isAway);
      return h_flex().id(`tab-${c.id}`).h(29).px(10).gap(7).rounded(7).items_center().flex_none().text_size("normal")
        // A rename or status dot on this or an earlier tab can push the active one out.
        .when(i <= active, el => el.on_size_change((_size, cx) => { this.scroll.scroll_to_item(active); cx.notify(); }))
        .border(1).border_color(c.active ? t.border : t.chrome).bg(c.active ? t.raised : t.chrome).text_color(c.active ? t.foreground : t.muted)
        .hover(s => s.bg(dragged ? `${t.accent}2e` : t.hover))
        .on_mouse_down("left", (e, cx) => { cx.stop_propagation(); if (e.click_count === 2) { this.let_go(); run("tab.rename", { id: c.id }); return; } this.pressed = c.id; run("tab.drag", { id: c.id }); })
        .on_hover((on, cx) => { this.rest(c.id, on, cx); this.over(c.id, on); })
        .on_mouse_up("left", () => {
          const from = this.pressed; this.let_go();
          if (from !== null && from !== c.id && shown.some(tab => tab.id === from)) { if (c.part.tabs.some(x => x.id === from)) run("tab.move", { id: from, index: c.part.tabs.findIndex(x => x.id === c.id) + 1 }); }
          else run("tab.select", { id: c.id });
        })
        .on_mouse_down("right", (_e, cx) => { cx.stop_propagation(); openOverlay({ mod: "menu", kind: "popup", width: 200, props: { tab: "tab", target: { id: c.id, space: c.part.id } } }); })
        .when(far.length > 0, el => el.child(div().id(`tab-far-${c.id}`).flex_none().when(!dragged, el => el.tooltip(far.map(m => `${machineLabel(m)}${isAway(m) ? " (away)" : ""}`).join(", ")))
          .child(svg(`mods/workspace-chrome/${lost ? "server-off" : "server"}.svg`).size(13).text_color(lost ? t.blocked : t.dim))))
        .when(Boolean(program?.icon), el => el.child(program.tint ? svg(program.icon).size(14).text_color(t.muted) : image(program.icon).size(14)))
        .child(div().max_w(170).truncate().child(c.zoomed ? `${name} Z` : name))
        .when(c.status === "working", el => el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)))
        .when(c.status === "blocked" || c.status === "done", el => el.child(div().size(6).rounded(3).bg(t[c.status])))
        .when(c.active, el => el.child(div().id(`close-${c.id}`).text_color(t.dim).on_mouse_down("left", stop).on_click((_e, cx) => { cx.stop_propagation(); run("tab.close", { id: c.id }); }).child(svg("mods/pane/close.svg").size(12))));
    };
    const root = layout(), sidebar = find(root, "sidebar"), w = window();
    // Old saved rails and a dragged-narrow sidebar can be smaller than the window buttons.
    const lightsPadding = w?.platform === "macos" && w.titlebar === "none" && !w.fullscreen && root?.traffic_lights
      ? Math.max(10, (root.traffic_lights[0] + 64) / settings().zoom - (sidebar?.hidden ? 0 : sidebar?.size?.px ?? 0))
      : 10;
    const panel = find(root, "panel"), body = find(root, "panel-body");
    const enabled = shared("workspace.panels") ?? ["files", "changes"];
    const inBody = new Set((body?.children ?? []).map(c => c.id)), page = findPage(root);
    // Changes was a panel once; as a page it is not remembered here.
    if (space && this.panels[space.id] === "changes" && !inBody.has("changes")) this.panels[space.id] = null;
    this.syncPanel(space, panel, body, enabled.filter(id => inBody.has(id)));
    const panelButton = (id, label, icon) => {
      const paged = id === "changes" && page, on = paged ? page.on : panel && !panel.hidden && body?.active === id;
      return h_flex().id(`panel-${id}`).h(26).px(8).gap(5).flex_none().items_center().rounded(6)
        .text_size("small").bg(on ? t.selected : t.chrome).text_color(on ? t.foreground : t.muted)
        .hover(s => s.bg(t.hover)).on_mouse_down("left", stop)
        .on_click(() => {
          if (paged) { run("layout.select", { stack: page.stack, child: on ? page.tab : page.page }); if (!on) run("changes.open"); }
          else if (on) run("layout.hide", { id: "panel" });
          else { run("layout.select", { stack: "panel-body", child: id }); run("layout.show", { id: "panel" }); }
        }).child(svg(icon).size(14)).child(label);
    };
    return h_flex().size_full().min_w(0).px(10).pl(lightsPadding).gap(3).items_center().bg(t.chrome).border_b(1).border_color(t.border)
      .on_window_mouse_move(e => { if (e.pressed_button !== "left") this.let_go(); })
      .on_mouse_up("left", () => this.let_go())
      .on_scroll_wheel(e => this.wheel(e))
      .child(h_flex().id("tab-scroll").flex_1().min_w(0).h_full().items_center().gap(3).overflow_x_scrollbar().track_scroll(this.scroll)
        .on_size_change((_size, cx) => { if (active >= 0) { this.scroll.scroll_to_item(active); cx.notify(); } })
        .children(shown.map(item))
        .child(div().id("tab-free").flex_1().h_full().on_hover(on => this.free("free", on)).when(dragged, el => el.hover(s => s.bg(`${t.accent}2e`)))))
      .child(button("tab-new", "+", () => openOverlay({ mod: "new-menu", kind: "popup", width: 250, height: 512 })).on_hover(on => this.free("new", on)))
      .when(enabled.includes("files"), el => el.child(panelButton("files", "Files", "mods/files/file.svg")))
      .when(enabled.includes("changes"), el => el.child(panelButton("changes", "Changes", "mods/changes/changes.svg")))
      .when(w?.buttons, el => el.child(button("minimize", w.platform === "windows" ? svg("mods/tabs/win-min.svg").size(16) : "−", () => run("window.minimize")))
        .child(button("maximize", w.platform === "windows" ? svg(`mods/tabs/${w.maximized ? "win-restore" : "win-max"}.svg`).size(16) : "□", () => run("window.maximize")))
        .child(button("close-window", w.platform === "windows" ? svg("mods/tabs/win-close.svg").size(16) : svg("mods/pane/close.svg").size(13), () => run("window.close"))));
  }
}
