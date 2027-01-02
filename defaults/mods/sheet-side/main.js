import { View, div, image } from "gpui-kit";
import { h_flex, v_flex, ScrollHandle } from "gpui-base";
import { agents, checking, apc, directKey, layout, machineLabel, openOverlay, panes, props, run, setShared, settings, shared, spaces, theme, updates, window } from "apollo";
import { AgentList, agentsTall, awayOf, bySpace, groupedBySpace, guestsOf, machineOf } from "./agents.js";
import { SidebarMenu, formatShortcut, icon } from "./menus.js";
import { SpaceList, listHeight } from "./spaces.js";
import { SIDEBAR, DEFAULT_SIDEBAR_WIDTH, buttonFits, buttonLabel, isFolded, findNode, toggleSidebar } from "./sidebar.js";

// The sidebar's page: a box per machine, with its spaces and its agents. A layout can have the two lists instead.
const MACHINES = "sidebar-machines";
const body = root => { const node = findNode(root, "sidebar-body"); return node?.children?.some(n => n.id === MACHINES) ? node : null; };
const urgent = ["blocked", "done", "working"];

export default class SheetSide extends View {
  init(_props, cx) {
    const options = props();
    if (options?.menu) { this.menu = new SidebarMenu(options, cx); return; }
    this.part = options?.part ?? "spaces";
    const persist = !checking();
    if (this.part === "spaces" || this.part === "machines") {
      this.spaces = new SpaceList(cx, persist, () => { const page = body(layout()); return !page || (page.active === MACHINES) === (this.part === "machines"); });
      this.scroll = ScrollHandle.new();
      this.scrolls = { machine: this.scroll, space: ScrollHandle.new() };
      this.revealed = new Map(); // grouping -> what was brought into view there last
    }
    if (this.part === "agents" || this.part === "machines") {
      this.agents = new AgentList(cx, persist);
      if (shared("herd.enabled") && persist && !shared("herd.discoveryDismissed")) {
        const refresh = cx => {
          if (!window()?.visible || this.loadingHerd || this.herdUnsupported || shared("herd.discoveryDismissed")) return;
          this.loadingHerd = true;
          cx.spawn(async cx => {
            try {
              const result = await apc(["--json", "network", "status"]);
              let status = null;
              try { status = JSON.parse(result.stdout || result.stderr); } catch {}
              if (result.code !== 0) {
                const kind = status?.error?.kind;
                if (!status || ["usage", "unknown_method", "method_not_found"].includes(kind)) {
                  this.herdUnsupported = true;
                }
                return;
              }
              this.unpaired = status.joined === false && status.sync_state !== "removed";
              if (status.joined) setShared("herd.discoveryDismissed", true);
              cx.notify();
            } catch {} finally { this.loadingHerd = false; }
          });
        };
        refresh(cx);
        cx.timer.every(60000, refresh);
      }
    }
  }

  button(t, id, glyph, label, action) {
    return h_flex().id(id).size(26).flex_none().items_center().justify_center().rounded(7)
      .text_color(t.dim).hover(s => s.bg(t.hover).text_color(t.foreground)).cursor_pointer().tooltip(label)
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_click(action).child(icon(glyph, 15));
  }

  search(t, mac, width) {
    const hint = formatShortcut(directKey("app.palette"), mac);
    return h_flex().id("sheet-search").h(28).flex_1().min_w(0).items_center().px(9).gap(8).rounded(7)
      .bg(t.hover).text_color(t.dim).hover(s => s.bg(t.selected).text_color(t.foreground)).cursor_pointer()
      .on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_click(() => run("app.palette"))
      .child(image("frame/welcome/apollo.png").size(16).rounded(4).flex_none())
      .child(div().flex_1().min_w(0).truncate().text_size("normal").child("Search or run"))
      .when(Boolean(hint) && width >= 210, el => el.child(div().flex_none().text_size("small").child(hint)));
  }

  top(t, folded, mac, width) {
    const toggle = this.button(t, "sheet-sidebar-toggle", "sidebar", buttonLabel(),
      toggleSidebar);
    // The window buttons take this row's left side, so the search field sits under them.
    // pt(7): the row's middle meets the tab labels' (35 - 28/2), one line across the top.
    const room = buttonFits(layout(), width, window(), settings().zoom);
    if (folded) return h_flex().size_full().pt(7).items_center().justify_center().when(room, el => el.child(toggle));
    if (mac && !window()?.fullscreen) return h_flex().size_full().pt(7).pr(8).items_center().justify_end().when(room, el => el.child(toggle));
    return h_flex().size_full().pt(7).pl(10).pr(8).gap(3).items_center().child(this.search(t, mac, width)).child(toggle);
  }

  // "Agents 12": the window has no status row to count them. Grouped by space, no
  // "Needs you" group says how many need you, so the heading does.
  agentsTitle(t, list = agents()) {
    const needs = groupedBySpace() ? list.filter(a => a.status === "blocked" && !awayOf(machineOf(a))).length : 0;
    return h_flex().gap(6).items_center().child("Agents")
      .when(list.length > 0, el => el.child(div().text_color(t.dim).opacity(0.8).child(String(list.length))))
      .when(needs > 0, el => el.child(div().text_color(t.blocked).child(`${needs} ${needs === 1 ? "needs" : "need"} you`)));
  }

  heading(t, title) {
    return h_flex().h(30).flex_none().px(8).items_center().justify_between()
      .text_size("small").font_medium().text_color(t.dim).child(title);
  }

  machines(t, small) {
    const machine = spaces().find(s => s.active)?.machine ?? null;
    const label = machine ? machineLabel(machine) : "This computer", glyph = machine ? "server" : "monitor";
    const open = () => openOverlay({ mod: "sheet-side", kind: "popup", width: 220, height: 320, props: { menu: "machines" } });
    if (small) return this.button(t, "sheet-machines", glyph, label, open);
    return h_flex().id("sheet-machines").h(28).min_w(0).tooltip(label).px(8).gap(9).items_center().rounded(7)
      .text_size("normal").text_color(t.muted).hover(s => s.bg(t.hover).text_color(t.foreground)).cursor_pointer().on_click(open)
      .child(icon(glyph, 15)).child(div().min_w(0).truncate().child(label)).child(icon("chevron-down", 13));
  }

  footer(t, folded) {
    const { app } = updates();
    const settings = this.button(t, "sheet-settings", "settings", "Settings", () => run("app.settings"))
      .relative().when(Boolean(app.latest), el => el.child(div().absolute().top(3).right(3).size(5).rounded_full().bg(t.accent)));
    if (folded) return h_flex().size_full().items_center().justify_center().child(settings);
    // A hairline like the one over Agents: a long list ends here instead of running into the footer.
    return h_flex().size_full().px(8).items_center().justify_between().border_t(1).border_color(t.border)
      .child(this.machines(t))
      .child(settings);
  }

  reveal(scroll) {
    if (this.spaces.activeAt >= 0) scroll.scroll_to_item(this.spaces.activeAt);
  }

  // Gives the list its share of the height, so that the line under it follows the spaces. Only in a
  // layout that leaves that line alone (`resizable: false`): where it can be dragged, it stays.
  fit(root, chrome, folded) {
    const lists = findNode(root, "sidebar-lists"), node = lists?.children?.find(n => n.id === "spaces"), was = this.measured;
    if (checking() || !was || !node || node.size?.px !== undefined || lists.resizable !== false) return;
    // A layout option that sets it has the last word.
    if (Object.values(root.options ?? {}).some(option => Object.values(option.set ?? {}).some(nodes => "size" in (nodes?.spaces ?? {})))) return;
    const rest = lists.children.reduce((sum, n) => sum + (n === node || n.hidden ? 0 : n.size?.weight ?? 1), 0);
    if (!(rest > 0 && was.weight > 0)) return;
    // The height it had, with the share it had then, gives the height of both lists. The agents keep some of it.
    const total = was.height * (was.weight + rest) / was.weight, agentsNeed = agentsTall(folded);
    const height = Math.min(listHeight(total, chrome, this.spaces.tall, this.spaces.one, agentsNeed), Math.max(total * 0.9, total - agentsNeed));
    const weight = Math.round(rest * height / (total - height) * 1000) / 1000, now = node.size?.weight ?? 1;
    if (weight > 0 && Math.abs(height - was.height) > 1.5 && Math.abs(weight - now) > 0.002) run("layout.resize", { id: "spaces", weight });
  }

  // Window drags send a size per frame: the share changes once they rest.
  measure(height, cx) {
    const node = findNode(layout(), "spaces"), now = { height: height / settings().zoom, weight: node?.size?.weight ?? 1 };
    this.measuring?.cancel();
    this.measuring = cx.timer.after(this.measured ? 80 : 0, cx => { this.measured = now; cx.notify(); });
  }

  cancelSpaceDrag(cx) {
    if (this.spaces.pressed === null) return;
    this.spaces.pressed = this.spaces.over = null;
    cx.notify();
  }

  // One list from top to bottom: a box per machine, this computer's too. A window that was closed on
  // the two lists of before goes there.
  showPage(root) {
    const page = body(root);
    if (page && !checking() && page.active !== MACHINES) run("layout.select", { stack: page.id, child: MACHINES });
  }

  // What the boxes are, and how to change it: in the same place in both.
  groupRow(t, width) {
    const by = bySpace() ? "by space" : "by machine";
    return h_flex().h(30).flex_none().pl(14).pr(8).gap(2).items_center().text_size("small").font_medium().text_color(t.dim)
      .child(div().flex_1().min_w(0).truncate().child(bySpace() ? "Spaces" : "Machines"))
      .child(h_flex().id("sheet-group").h(22).pl(8).pr(5).gap(3).flex_none().items_center().rounded(7).bg(t.raised).text_color(t.muted)
        .hover(s => s.bg(t.hover).text_color(t.foreground)).cursor_pointer().tooltip("Group by machine or by space").on_click(() => this.groupMenu())
        .child(width < 170 ? by.slice(3) : by).child(icon("chevron-down", 11)))
      .child(this.button(t, "sheet-new", "plus", "New…", () => openOverlay({ mod: "new-menu", kind: "popup", width: 250, height: 512 })));
  }

  groupMenu() {
    openOverlay({ mod: "sheet-side", kind: "popup", width: 216, height: 220, props: { menu: "group" } });
  }

  sortButton(t, id) {
    const grouped = groupedBySpace();
    return this.button(t, id, grouped ? "layers" : "clock", `Sort agents: ${grouped ? "Grouped by space" : "Priority"}`,
      () => openOverlay({ mod: "agents", kind: "popup", width: 200, height: 140, props: { sortMenu: true } }));
  }

  // What the boxes hold beside the spaces.
  boxes(t, folded, sp) {
    const list = agents(), worst = some => urgent.find(status => some.some(a => a.status === status && !awayOf(machineOf(a)))) ?? null;
    const machines = [null, ...this.spaces.remotes(sp, list.map(machineOf))];
    if (bySpace()) {
      // Keys go from agent to agent as they stand here, so the list says in which order its parts are.
      const agentsOf = parts => { const ids = [...parts, null], rows = this.agents.rows(t, folded, ids, "space"); return id => rows[ids.indexOf(id)] ?? []; };
      return { by: "space", machines, agentsOf, front: () => this.agents.front,
        status: some => worst(list.filter(a => some.includes(a.space) && !a.background)) };
    }
    const guests = guestsOf(sp), of = m => list.filter(a => machineOf(a) === m), rows = this.agents.rows(t, folded, machines);
    return {
      by: "machine", machines, front: this.machineInFront(sp),
      status: m => worst(of(m)),
      spaces: (m, connected) => this.heading(t, "Spaces")
        .when(connected, el => el.child(this.button(t, `sheet-new-space-${m ?? "local"}`, "plus", "New space", () => run("space.new", { machine: m ?? "" })))),
      agents: m => {
        const cards = rows[machines.indexOf(m)] ?? [];
        if (folded || !cards.length) return cards;
        const bare = !sp.some(s => (s.machine ?? null) === m && !guests.has(s.id));
        return [this.heading(t, this.agentsTitle(t, of(m)))
          .when(bare, el => el.child(this.button(t, `sheet-new-space-${m ?? "local"}`, "plus", "New space there", () => run("space.new", { machine: m ?? "" })))), ...cards];
      },
    };
  }

  // Where the active pane runs: a tab can show programs of other machines. undefined: nothing is in front.
  machineInFront(sp) {
    const pane = panes().find(p => p.focused), space = sp.find(s => s.active);
    return pane?.terminal ? machineOf({ address: pane.shown ?? pane.terminal }) : space ? space.machine ?? null : undefined;
  }

  stripButtons(t) {
    return v_flex().flex_none().pt(6).items_center().gap(2)
      .child(this.button(t, "sheet-new-space", "plus", "New space", () => run("space.new"))).child(this.machines(t, true));
  }

  spaceList(t, folded, mac, width) {
    const boxed = this.part === "machines";
    if (boxed) this.showPage(layout());
    // Each grouping keeps its own place in its list: there and back is the same picture.
    const by = boxed && bySpace() ? "space" : "machine", scroll = boxed ? this.scrolls[by] : this.scroll;
    const searchRow = mac && !folded && !window()?.fullscreen;
    const allSpaces = spaces();
    this.spaces.narrow = width < 200;
    if (this.agents) this.agents.narrow = width < 200;
    const spaceRows = this.spaces.rows(t, folded, allSpaces, boxed ? this.boxes(t, folded, allSpaces) : null);
    if (!boxed) this.fit(layout(), folded ? 0 : (searchRow ? 28 : 0) + 34, folded);
    const active = allSpaces.find(s => s.active)?.id;
    const front = `${active} ${folded} ${by === "space" ? agents().find(a => a.focused)?.address : ""}`, seen = this.revealed.get(by);
    if (front !== seen?.front || this.spaces.activeAt !== seen.at) {
      this.revealed.set(by, { front, at: this.spaces.activeAt });
      this.reveal(scroll);
    }
    return v_flex().size_full().min_h(0).text_size("normal")
      .when(!boxed, el => el.on_size_change(({ height }, cx) => this.measure(height, cx)))
      .on_window_mouse_move((e, cx) => {
        if (e.pressed_button !== "left") this.cancelSpaceDrag(cx);
      })
      .when(searchRow, el => el.child(h_flex().flex_none().px(8).child(this.search(t, mac, width))))
      .when(!folded && !boxed, el => el.child(this.heading(t, "Spaces").mt(1).mx(8)
        .child(this.button(t, "sheet-new-space", "plus", "New space", () => run("space.new")))))
      .when(boxed && !folded, el => el.child(this.groupRow(t, width)))
      .when(boxed && folded, el => el.child(h_flex().flex_none().justify_center().child(this.button(t, "sheet-group", by === "space" ? "layers" : "server", `Grouped by ${by}`, () => this.groupMenu()))))
      .child(v_flex().id(by === "space" ? "sheet-groups" : "sheet-spaces").flex_1().min_h(0).px(boxed ? folded ? 5 : 6 : folded ? 0 : 8).when(boxed, el => el.pt(4))
        .overflow_y_scrollbar().mode("hover").track_scroll(scroll)
        .on_size_change(({ height }, cx) => {
          // It also says so when the grouping changes: that list stays where it was.
          if (this.spaces.activeAt < 0 || height === this.tall) return;
          this.tall = height;
          this.reveal(scroll);
          cx.notify();
        })
        .on_mouse_up("left", (_e, cx) => this.cancelSpaceDrag(cx))
        .children(spaceRows))
      .when(boxed && folded, el => el.child(this.stripButtons(t)))
      .when(boxed && !folded && this.unpaired && !shared("herd.discoveryDismissed"), el => el.child(this.herdDiscovery(t)));
  }

  herdDiscovery(t) {
    return v_flex().id("herd-discovery").flex_none().mx(8).mb(7).p(8).gap(4).rounded(8)
      .bg(t.raised).border_1().border_color(t.border)
      .child(h_flex().items_start().gap(5)
        .child(div().flex_1().min_w(0).font_medium().text_size("small").text_color(t.foreground).child("Reach your spaces from anywhere"))
        .child(this.button(t, "herd-discovery-dismiss", "x", "Dismiss herd setup", () => setShared("herd.discoveryDismissed", true)).size(19)))
      .child(div().text_size("small").line_height(1.3).text_color(t.muted).child("Pair your phone or other computers without SSH config."))
      .child(div().id("herd-discovery-setup").self_start().px(7).py(3).rounded(5).bg(t.hover).text_size("small")
        .text_color(t.foreground).cursor_pointer().hover(s => s.bg(t.selected))
        .on_click(() => run("mod.open", { name: "machine-add" })).child("Set up"));
  }

  agentList(t, folded) {
    const sort = this.sortButton(t, "sheet-agent-sort");
    return v_flex().size_full().min_h(0).text_size("normal")
      .when(!folded, el => el.child(this.heading(t, this.agentsTitle(t)).mx(8).mt(6).child(sort)))
      .when(!folded && agents().length === 0, el => el.child(div().px(16).text_size("small").line_height(1.4).text_color(t.dim)
        .tooltip("Older versions and agents inside tmux may not report it.")
        .child("Agents show up here once they report their status.")))
      .child(v_flex().id("sheet-agents").flex_1().min_h(0).px(folded ? 0 : 8).when(folded, el => el.pt(6))
        .overflow_y_scrollbar().mode("hover").children(this.agents.rows(t, folded)))
      .when(folded, el => el.child(this.stripButtons(t)))
      .when(!folded && this.unpaired && !shared("herd.discoveryDismissed"), el => el.child(this.herdDiscovery(t)));
  }

  render() {
    const t = theme();
    if (this.menu) return this.menu.render(t);
    const root = layout();
    const node = findNode(root, SIDEBAR.id);
    const width = node?.size?.px ?? DEFAULT_SIDEBAR_WIDTH;
    const folded = isFolded();
    switch (this.part) {
      case "top": this.showPage(root); return this.top(t, folded, window()?.platform === "macos", width);
      case "foot": return this.footer(t, folded);
      case "agents": return this.agents ? this.agentList(t, folded) : div().size_full();
      default: return this.spaces ? this.spaceList(t, folded, window()?.platform === "macos", width) : div().size_full();
    }
  }
}
