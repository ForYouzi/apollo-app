import { View, div, svg, image, PathBuilder, Background } from "gpui-kit";
import { Button, h_flex, v_flex, ScrollHandle } from "gpui-base";
import { machineLabel, machines, spaces, panes, checking, apc, nextCommand, run, openOverlay, closeOverlay, props, theme, window, shared, layout, settings } from "apollo";
import { SIDEBAR, buttonFits, buttonLabel, findNode, isFolded, unfold, rememberWidth, snapped, resizeSidebar, sidebarMode, toggleSidebar, hideSidebar, showSidebar } from "./sidebar.js";


const TAB_HEIGHT = 28;

// Windows: whether the core, and so every terminal on this computer, runs as administrator.
// The integrity level's id is the same in every language.
function elevated(groups) {
  return (String(groups ?? "").match(/\bS-1-16-\d+\b/g) ?? []).some(id => id === "S-1-16-12288" || id === "S-1-16-16384");
}

function shownPanel(panel, body) {
  return panel && !panel.hidden ? body?.active ?? null : null;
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

function savedPanels() {
  try {
    const panels = JSON.parse(localStorage.getItem("panels") ?? "{}");
    if (panels && typeof panels === "object" && !Array.isArray(panels)) return panels;
  } catch {}
  return {};
}

// A space on several machines has a part on each, with the same mark. Its tabs are those of all of them.
const partsOf = space => space?.group ? spaces().filter(s => s.group === space.group) : space ? [space] : [];
const isAway = machine => Boolean(machine) && machines().some(m => m.name === machine && !m.connected);

// The sign for another machine has a color of its own: no space has it. The sidebar has the same.
const quiet = t => { const [a, b] = [t.ansi4, t.muted].map(color => /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(color)?.slice(1).map(part => parseInt(part, 16)));
  return a && b ? `#${a.map((part, i) => Math.round(part + (b[i] - part) / 3).toString(16).padStart(2, "0")).join("")}` : t.muted; };

// How a tab is when something in it is on a machine which is away: by the others in it.
const WORST = ["blocked", "done", "working", "idle"];
const hostOf = id => id?.includes("/") ? id.split("/")[0] : null;
const isLost = p => isAway(hostOf(p.terminal)); // Its status is that of its own terminal, whatever it shows now.
const statusOf = (tab, all) => WORST.find(status => all.some(p => p.tab === tab.id && p.status === status && !isLost(p))) ?? null;

// The other machines that something in a tab runs on, as its panes show it now. The header of each pane names its own.
const machinesIn = (tab, all) => [...new Set(all.filter(p => p.tab === tab.id).map(p => hostOf(p.shown || p.terminal || p.pane)).filter(Boolean))];

function tabsOf(space, all) {
  return partsOf(space).flatMap(part => part.tabs.map(tab => ({ ...tab, part, active: tab.active && part.id === space.id,
    status: isAway(part.machine) || all.some(p => p.tab === tab.id && isLost(p)) ? statusOf(tab, all) : tab.status })));
}

export default class Tabs extends View {
  init(_props, cx) {
    // Opened as the popup listing tabs scrolled out of view.
    if (props()?.hidden) {
      this.menu = { ids: props().hidden, at: 0, focus: cx.focus_handle(), scroll: ScrollHandle.new() };
      this.menu.focus.focus();
      return;
    }
    this.pressed = null;
    this.scroll = ScrollHandle.new();
    this.swipe = { acc: 0, steps: 0, at: 0, last: 0 };
    this.shown = [];
    this.widths = new Map();
    this.edges = { left: [], right: [] };
    if (checking()) return;
    if (window()?.platform === "windows") {
      const check = async cx => {
        const result = await apc(["exec", "--timeout", "5", "whoami", "/groups"]).catch(() => null);
        const admin = result?.code === 0 && elevated(result.stdout);
        if (admin !== Boolean(this.admin)) { this.admin = admin; cx.notify(); }
      };
      cx.spawn(check);
      cx.timer.every(60000, check);
    }
    cx.spawn(async () => {
      for (;;) {
        // "sheet-tabs.last": the space's last tab, for a key.
        const last = await nextCommand() === "last" && tabsOf(spaces().find(s => s.active), panes()).at(-1);
        if (last) run("tab.select", { id: last.id });
      }
    });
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

  // The scroll position only settles after layout: look once things have moved.
  measure(cx) {
    if (!this.shown.length || this.measuring) return;
    this.measuring = cx.timer.after(30, cx => {
      this.measuring = null;
      // Size observers schedule a fresh measurement when the strip gets space.
      const next = this.hidden(), key = e => `${e.left}|${e.right}`;
      if (key(next) !== key(this.edges)) { this.edges = next; cx.notify(); }
    });
  }

  // Tabs at least partly scrolled out of view on each side, nearest first.
  hidden() {
    const off = this.scroll.offset().x, view = this.scroll.viewport_size().width;
    const left = [], right = [];
    if (view <= 0) return { left, right };
    let x = 0;
    for (const { id } of this.shown) {
      const w = this.widths.get(id);
      if (w === undefined) return this.edges;
      if (x < off - 1) left.unshift(id);
      else if (x + w > off + view + 1) right.push(id);
      x += w;
    }
    return { left, right };
  }

  savePanel(space, value) {
    const panels = savedPanels();
    if (checking() || panels[space] === value) return;
    localStorage.setItem("panels", JSON.stringify({ ...panels, [space]: value }));
  }

  showPanel(value, cx) {
    const pending = { want: value };
    this.pending = pending;
    // The commands and a reset can both land before the next paint.
    cx.timer.after(1000, cx => {
      if (this.pending !== pending) return;
      this.pending = null;
      cx.notify();
    });
    if (value) {
      run("layout.select", { stack: "panel-body", child: value });
      run("layout.show", { id: "panel" });
    } else {
      run("layout.hide", { id: "panel" });
    }
  }

  choosePanel(space, value, cx) {
    if (space) this.savePanel(space.id, value);
    this.showPanel(value, cx);
  }

  // Once a drag of the sidebar's edge rests, its width is kept for unfolding.
  settleSidebar(width, cx) {
    if (width === this.sidebarWidth) return;
    this.sidebarWidth = width;
    this.settling?.cancel();
    this.settling = checking() ? null : cx.timer.after(350, () => {
      const to = snapped(width);
      if (to === null) rememberWidth(width);
      else resizeSidebar(to);
    });
  }

  syncSidebar(sidebar) {
    const previous = this.sidebarMode;
    const mode = this.sidebarMode = sidebarMode();
    if (!sidebar) return;

    if (mode === "hide" && isFolded()) {
      unfold();
      if (previous === "rail" && !sidebar.hidden) hideSidebar();
    } else if (mode === "rail" && previous === "hide" && sidebar.hidden) {
      showSidebar();
    }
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

  // The first space follows the saved layout clicks. Only a space switch
  // restores a panel from the tab row's own store.
  syncPanel(space, panel, body, enabled, cx) {
    if (!space || !panel) return;
    const now = shownPanel(panel, body);
    let stored = savedPanels()[space.id];
    // Changes was a panel once. It is a page now: its panel closes, and nothing opens it again.
    if (stored === "changes" && !enabled.includes(stored)) {
      this.savePanel(space.id, stored = null);
      if (this.space === undefined && now) { this.space = space.id; this.showPanel(null, cx); return; }
    }
    if (space.id !== this.space) {
      const switching = this.space !== undefined;
      this.space = space.id;
      this.pending = null;
      const want = enabled.includes(stored) ? stored : null;
      if (switching && want !== now) {
        this.showPanel(want, cx);
        return;
      }
    }
    if (this.pending && this.pending.want !== now) return;
    this.pending = null;
    // Keep choices for panels available in a different composition.
    if (now !== null || typeof stored !== "string" || enabled.includes(stored)) {
      this.savePanel(space.id, now);
    }
  }

  renderMenu(t) {
    const close = () => closeOverlay(props().overlay);
    const allPanes = panes();
    const tabs = tabsOf(spaces().find(s => s.active), allPanes).filter(tab => this.menu.ids.includes(tab.id));
    const pick = tab => { close(); run("tab.select", { id: tab.id }); };
    return v_flex().id("hidden-tabs").track_focus(this.menu.focus).w_full().min_h(0).p(5).bg(t.popover).text_size("normal")
      .when(tabs.length > 9, el => el.h(300).overflow_y_scrollbar().mode("hover").track_scroll(this.menu.scroll))
      .on_key_down((e, cx) => {
        if (e.key === "escape") close();
        else if ((e.key === "up" || e.key === "down") && tabs.length) {
          this.menu.at = (this.menu.at + (e.key === "down" ? 1 : tabs.length - 1)) % tabs.length;
          if (tabs.length > 9) this.menu.scroll.scroll_to_item(this.menu.at);
        }
        else if (e.key === "enter") { if (tabs[this.menu.at]) pick(tabs[this.menu.at]); }
        else return;
        cx.stop_propagation();
        cx.notify();
      })
      .children(tabs.map((tab, i) => {
        const lead = allPanes.find(p => p.tab === tab.id && p.program?.agent) ?? allPanes.find(p => p.tab === tab.id);
        const program = lead?.program;
        return h_flex().id(`hidden-tab-${tab.id}`).h(31).px(8).gap(9).rounded(7).items_center().flex_none()
          .text_color(t.foreground).when(i === this.menu.at, el => el.bg(t.selected)).hover(s => s.bg(t.hover)).cursor_pointer()
          .on_click(() => pick(tab))
          .child(div().size(14).flex_none().when(Boolean(program?.icon), el => el.child(program.tint ? svg(program.icon).size(14).text_color(t.muted) : image(program.icon).size(14))))
          .child(div().flex_1().min_w(0).truncate().child(tab.title))
          .when(tab.status === "working", el => el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900)))
          .when(tab.status === "blocked" || tab.status === "done", el => el.child(div().size(6).rounded(3).flex_none().bg(t[tab.status])));
      }));
  }

  render(cx) {
    const t = theme();
    if (this.menu) return this.renderMenu(t);
    const space = spaces().find(p => p.active);
    const allPanes = panes();
    const shown = tabsOf(space, allPanes);
    const active = shown.findIndex(tab => tab.active);
    const selected = shown[active]?.id;
    const root = layout(), sidebar = findNode(root, SIDEBAR.id), w = window();
    this.settleSidebar(sidebar?.size?.px, cx);
    this.syncSidebar(sidebar);
    // With the sidebar gone the sheet would touch the window's edge: give it the same margin as on the right.
    const leftMargin = findNode(root, "sheet-left-margin");
    if (leftMargin && Boolean(leftMargin.hidden) === Boolean(sidebar?.hidden))
      run(sidebar?.hidden ? "layout.show" : "layout.hide", { id: "sheet-left-margin" });
    // Old saved rails and a dragged-narrow sidebar can be smaller than the window buttons.
    const lightsPadding = w?.platform === "macos" && w.titlebar === "none" && !w.fullscreen && root?.traffic_lights
      ? Math.max(0, (root.traffic_lights[0] + 64) / settings().zoom - (sidebar?.hidden ? 0 : sidebar?.size?.px ?? 0))
      : 0;
    if (selected !== this.selected || active !== this.selectedIndex) {
      this.selected = selected;
      this.selectedIndex = active;
      if (active >= 0) this.scroll.scroll_to_item(active);
    }
    const enabled = shared("workspace.panels") ?? ["files", "changes"];
    const windows = w?.platform === "windows";
    const rowWidth = (this.rowWidth ?? Infinity) / settings().zoom;
    const captions = w?.buttons ? 3 * (windows ? 28 : 22) + 2 * 8 + 16 : 0;
    const toggle = Boolean(sidebar) && (sidebar.hidden || !buttonFits(root, sidebar.size?.px ?? Infinity, w, settings().zoom)), restore = toggle ? 28 : 0;
    const compact = rowWidth - Math.max(11, lightsPadding) - 12 - captions - restore - 28 < 90;
    const left = Math.max(compact ? 4 : 11, lightsPadding);
    const right = compact ? 4 : 12;
    const captionWidth = w?.buttons && compact ? 3 * 20 + 2 * 4 : captions;
    const tabRoom = rowWidth - left - right - restore - captionWidth - 28;
    // Keep room for the active tab before giving any of it to the panels.
    const text = settings().ui_text_normal ?? 1;
    const panelWidths = ((enabled.includes("files") ? 64 : 0) + (enabled.includes("changes") ? 86 : 0)) * text;
    const iconWidths = enabled.filter(panel => panel === "files" || panel === "changes").length * 32;
    const panelLabels = tabRoom >= 110 + panelWidths;
    const panelIcons = panelLabels || tabRoom >= 110 + iconWidths;
    const tabWidth = tabRoom - (panelLabels ? panelWidths : panelIcons ? iconWidths : 0);
    const narrowTab = tabWidth < 145;

    // The label at the pointer says it all then: no tooltip covers that.
    const dragged = allPanes.some(p => p.dragged);
    const stop = (_e, cx) => cx.stop_propagation();
    const button = (id, icon, label, action, round = false, size = round ? 22 : 24) => div().id(id).size(size).flex_none().flex().items_center().justify_center()
      .rounded(round ? size / 2 : 6).when(round, el => el.bg(t.raised)).text_color(t.muted).hover(s => s.bg(t.hover).text_color(t.foreground))
      .accessibility_label(label).when(!dragged, el => el.tooltip(label)).on_mouse_down("left", stop).on_click(action).child(icon);
    const item = (c, i) => {
      const lead = allPanes.find(p => p.tab === c.id && p.program?.agent) ?? allPanes.find(p => p.tab === c.id);
      const program = lead?.program;
      const name = c.title;
      const ink = c.active ? t.foreground : t.muted;
      const squeeze = c.active && narrowTab;
      // One sign, whichever machine it is.
      const far = machinesIn(c, allPanes), lost = far.some(isAway);
      const tab = h_flex().id(`tab-${c.id}`).h(TAB_HEIGHT).px(squeeze ? 4 : 13).gap(squeeze ? 4 : 7).rounded_t(7).items_center().flex_none().text_size("normal")
        .relative().text_color(ink)
        // The line under it is all that marks the tab you are in.
        .when(c.active, el => el.font_medium().child(div().id("tab-indicator").absolute().left(squeeze ? 4 : 9).right(squeeze ? 4 : 9).bottom(0).h(2).rounded(1).bg(t.accent))
          .when(Number.isFinite(tabWidth), tab => tab.max_w(Math.max(0, tabWidth - (compact ? 0 : 4))).when(!dragged, el => el.tooltip(name))))
        .when(!c.active || dragged, el => el.hover(s => s.bg(dragged ? `${t.accent}2e` : t.hover).text_color(t.foreground)))
        .on_mouse_down("left", (e, cx) => { cx.stop_propagation(); if (e.click_count === 2) { this.let_go(); run("tab.rename", { id: c.id }); return; } this.pressed = c.id; run("tab.drag", { id: c.id }); })
        .on_hover((on, cx) => { this.rest(c.id, on, cx); this.over(c.id, on); })
        .on_mouse_up("left", () => {
          const from = this.pressed; this.let_go();
          // A tab keeps its place among those of its machine.
          if (from && from !== c.id && shown.some(tab => tab.id === from)) { if (c.part.tabs.some(tab => tab.id === from)) run("tab.move", { id: from, index: c.part.tabs.findIndex(tab => tab.id === c.id) + 1 }); }
          else run("tab.select", { id: c.id });
        })
        .on_mouse_down("right", (_e, cx) => { cx.stop_propagation(); openOverlay({ mod: "menu", kind: "popup", width: 200, props: { tab: "tab", target: { id: c.id, space: c.part.id } } }); })
        .when(far.length > 0, el => el.child(div().id(`tab-far-${c.id}`).flex_none().when(!dragged, el => el.tooltip(far.map(m => `${machineLabel(m)}${isAway(m) ? " (away)" : ""}`).join(", ")))
          .child(svg(`mods/workspace-chrome/${lost ? "server-off" : "server"}.svg`).size(13).text_color(lost ? t.blocked : quiet(t)))))
        .when(Boolean(this.admin) && !c.part.machine, el => el.child(div().flex_none().tooltip("Runs as administrator").child(svg("mods/sheet-tabs/admin.svg").size(14).text_color(t.muted))))
        .when(Boolean(program?.icon), el => el.child(div().flex_none()
          .child(program.tint ? svg(program.icon).size(14).text_color(ink) : image(program.icon).size(14))))
        .child(div().min_w(0).max_w(170).truncate().child(name))
        // The number of the key that goes there.
        .when(!squeeze && shown.length > 1, el => el.child(div().flex_none().text_size("small").text_color(t.dim).child(`#${i + 1}`)))
        .when(!squeeze && Boolean(c.zoomed), el => el.child(svg("mods/pane/unzoom.svg").size(12).flex_none().text_color(ink)))
        .when(!squeeze && c.status === "working", el => el.child(svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.muted).spin(900)))
        .when(!squeeze && (c.status === "blocked" || c.status === "done"), el => el.child(div().size(6).rounded(3).flex_none().bg(t.muted)))
        .when(c.active && !squeeze, el => el.child(div().id(`close-${c.id}`).flex_none().text_color(t.dim).hover(s => s.text_color(ink))
          .accessibility_label("Close tab").tooltip("Close tab")
          .on_mouse_down("left", stop).on_click((_e, cx) => { cx.stop_propagation(); run("tab.close", { id: c.id }); }).child(svg("mods/pane/close.svg").size(12))));
      return h_flex().id(`tab-slot-${c.id}`).relative().h(TAB_HEIGHT).items_start().flex_none()
        .when(!compact, el => el.px(2))
        .when(i > 0, el => el.child(div().id(`tab-line-${c.id}`).absolute().left(-0.5).top(8).w(1).h(12).bg(t.dim).opacity(0.45)))
        // A rename or status dot on this or an earlier tab can push the active one out.
        .on_size_change((size, cx) => {
          this.widths.set(c.id, size.width / settings().zoom);
          if (i <= active) { this.scroll.scroll_to_item(active); cx.notify(); }
          this.measure(cx);
        })
        .child(tab);
    };
    this.shown = shown;
    const ids = new Set(shown.map(tab => tab.id));
    for (const id of this.widths.keys()) if (!ids.has(id)) this.widths.delete(id);
    if (!shown.length) {
      this.measuring?.cancel();
      this.measuring = null;
      this.edges = { left: [], right: [] };
    }
    const shape = `${[...ids]}|${selected}|${this.rowWidth}`;
    if (shape !== this.shape) { this.shape = shape; this.measure(cx); }
    const hiddenLeft = this.edges.left.filter(id => ids.has(id)), hiddenRight = this.edges.right.filter(id => ids.has(id));
    // How many tabs are off that side; a click lists them.
    const more = (side, hidden) => div().h(TAB_HEIGHT).self_end().flex_none().flex().items_center().when(side === "left", el => el.mr(4)).when(side === "right", el => el.ml(4).mr(6))
      .child(h_flex().id(`more-${side}`).h(22).px(7).items_center().rounded(11).text_size("small").font_medium()
        .bg(t.raised).text_color(t.muted).hover(s => s.bg(t.hover).text_color(t.foreground))
        .accessibility_label(`${hidden.length} more tabs`).tooltip(`${hidden.length} more`)
        .on_mouse_down("left", stop).on_click(() => openOverlay({ mod: "sheet-tabs", kind: "popup", width: 220,
          height: Math.min(310, hidden.length * 31 + 10), props: { hidden } }))
        .child(side === "left" ? `‹ ${hidden.length}` : `${hidden.length} ›`));
    const rect = PathBuilder.fill().move_to("0%", "0%").line_to("100%", "0%").line_to("100%", "100%").line_to("0%", "100%").close().build();
    const fade = side => div().absolute().top(0).h_full().w(36).when(side === "left", el => el.left(0)).when(side === "right", el => el.right(0))
      .child(globalThis.window.paint_path(rect, Background.linear_gradient(side === "left" ? 270 : 90, `${t.chrome}00`, t.chrome)).absolute().top(0).left(0).size_full());
    const panel = findNode(root, "panel"), body = findNode(root, "panel-body");
    const page = findPage(root), inBody = new Set((body?.children ?? []).map(c => c.id));
    this.syncPanel(space, panel, body, enabled.filter(id => inBody.has(id)), cx);
    // Apollo starts on the terminals, also when it was closed with the page open.
    if (!this.started) {
      this.started = true;
      if (page?.on && !checking()) run("layout.select", { stack: page.stack, child: page.tab });
    }
    const togglePage = () => {
      run("layout.select", { stack: page.stack, child: page.on ? page.tab : page.page });
      if (!page.on) run("changes.open");
    };
    const panelButton = (id, label, icon) => {
      const paged = id === "changes" && page, on = paged ? page.on : panel && !panel.hidden && body?.active === id;
      return h_flex().id(`panel-${id}`).h(24).px(9).gap(6).flex_none().items_center().rounded(7)
        .accessibility_label(label).when(!panelLabels, el => el.tooltip(label))
        .text_size("normal").when(on, el => el.bg(t.selected)).text_color(on ? t.foreground : t.muted)
        .hover(s => s.bg(t.hover)).on_mouse_down("left", stop)
        .on_click((_e, cx) => { if (paged) togglePage(); else this.choosePanel(space, on ? null : id, cx); }).child(svg(icon).size(14)).when(panelLabels, el => el.child(label));
    };
    const windowIcon = name => svg(`mods/tabs/win-${name}.svg`).size(windows && !compact ? 16 : 14);
    const captionSize = compact ? 20 : windows ? 28 : 22;
    return h_flex().id("sheet-tab-row").relative().size_full().min_w(0).pl(left).pr(right)
      .on_size_change(({ width }, cx) => {
        if (width === this.rowWidth) return;
        this.rowWidth = width;
        cx.notify();
      })
      .on_window_mouse_move(e => { if (e.pressed_button !== "left") this.let_go(); })
      .on_mouse_up("left", () => this.let_go())
      .on_scroll_wheel((e, cx) => { this.wheel(e); this.measure(cx); })
      .when(toggle, el => el.child(h_flex().h(TAB_HEIGHT).self_end().flex_none().items_center()
        .child(Button.new("restore-sidebar").size(24).flex_none().flex().items_center().justify_center().rounded(6)
          .text_color(t.muted).hover(s => s.bg(t.hover).text_color(t.foreground)).focus(s => s.bg(t.selected))
          .accessibility_label(buttonLabel(sidebar.hidden)).tooltip(buttonLabel(sidebar.hidden)).on_mouse_down("left", stop)
          .on_click(toggleSidebar).child(svg("mods/workspace-chrome/sidebar.svg").size(15)))))
      .when(hiddenLeft.length > 0, el => el.child(more("left", hiddenLeft)))
      .child(div().relative().flex_initial().min_w(0).h_full()
        .child(h_flex().id("tab-scroll").h_full().items_end().overflow_x_scroll().track_scroll(this.scroll)
          .on_size_change((_size, cx) => { if (active >= 0) { this.scroll.scroll_to_item(active); cx.notify(); } this.measure(cx); })
          .children(shown.map(item)))
        .when(hiddenLeft.length > 0, el => el.child(fade("left")))
        .when(hiddenRight.length > 0, el => el.child(fade("right"))))
      .when(hiddenRight.length > 0, el => el.child(more("right", hiddenRight)))
      // The + and what is free beside it: a pane that is let go there gets a tab of its own.
      .child(h_flex().id("tab-free").h(TAB_HEIGHT).self_end().flex_1().min_w(24).items_center().rounded_t(7).on_hover(on => this.over("new", on))
        .when(dragged, el => el.hover(s => s.bg(`${t.accent}2e`)))
        .child(button("tab-new", svg("mods/workspace-chrome/plus.svg").size(15), "New tab", () => openOverlay({ mod: "new-menu", kind: "popup", width: 250, height: 512 }))))
      .child(h_flex().h(TAB_HEIGHT).self_end().flex_none().items_center()
        .when(panelIcons && enabled.includes("files"), el => el.child(panelButton("files", "Files", "mods/files/file.svg")))
        .when(panelIcons && enabled.includes("changes"), el => el.child(panelButton("changes", "Changes", "mods/changes/changes.svg")))
        .when(w?.buttons, el => el.child(h_flex().ml(compact ? 0 : 16).gap(compact ? 4 : 8).flex_none()
          .child(button("minimize", windowIcon("min"), "Minimize", () => run("window.minimize"), !windows, captionSize))
          .child(button("maximize", windowIcon(w.maximized ? "restore" : "max"), w.maximized ? "Restore" : "Maximize", () => run("window.maximize"), !windows, captionSize))
          .child(button("close-window", windowIcon("close"), "Close window", () => run("window.close"), !windows, captionSize)))));
  }
}
