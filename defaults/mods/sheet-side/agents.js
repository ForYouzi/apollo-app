import { div, image, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { agents, terminals, panes, spaces, machines, machineLabel, apc, openOverlay, run, setShared, shared, setAgentOrder, window } from "apollo";
import { markFill } from "./spaces.js";

const rank = { blocked: 4, done: 3, working: 2, idle: 1 };
const urgency = status => rank[status] ?? 0;
const sections = { blocked: "Needs you", done: "Done", working: "Working", idle: "Idle" };
const was = { blocked: "Was waiting", done: "Was done", working: "Was working", idle: "Was idle" };
// The machine an agent runs on: null for this computer.
export const machineOf = a => a.address.includes("/") ? a.address.split("/")[0] : null;
// A machine that can't be reached: { since } (null: unknown). What is known of it is from before then.
export function awayOf(m) {
  const host = m ? machines().find(k => k.name === m) : null;
  return host && !host.connected && !host.off ? { since: host.since ?? null } : null;
}
const agoOf = away => away?.since ? `${age(Date.now() - away.since)} ago` : null;
// The right-click menu of an agent, one without a pane ("helper") or a machine.
export const openMenu = (tab, target) => openOverlay({ mod: "menu", kind: "popup", width: 216, height: 320, props: { tab, target } });
export const groupedBySpace = () => shared("agents.sort") === "grouped";

// Keep the same title rules as the shipped Agents list.
const clean = s => (s ?? "").replace(/^(?:\[ [!.] \] |[✋⏳]\uFE0F?(?=\s)|(?!(?:\p{Emoji}\uFE0F|[#*]\u20E3))[^\p{L}\p{N}\p{Ps}\p{Pi}\p{Emoji_Presentation}])+/u, "").trim();

// One that another agent started, without a pane of its own.
const paneless = a => a.pane === "";
// What it is called: the name someone gave it, else the core's.
const called = k => k.agent_name || k.name || k.template || k.program?.name || k.address;
// It opens over the tab.
const goTo = a => paneless(a) ? run("terminal.peek", { terminal: a.address }) : run("pane.focus", { pane: a.pane });
const menuOf = a => openMenu(paneless(a) ? "helper" : "agent", { terminal: a.address });

function labelsFor(list) {
  const leads = new Map();
  for (const pane of panes()) {
    if (!pane.terminal) continue;
    const lead = leads.get(pane.tab);
    if (!lead || (!lead.program?.agent && (pane.program?.agent || (!lead.focused && pane.focused)))) leads.set(pane.tab, pane);
  }
  const tabs = new Map(spaces().flatMap(s => s.tabs).map(tab => [tab.id, tab]));
  const counts = new Map();
  for (const a of list) if (!paneless(a)) counts.set(a.tab, (counts.get(a.tab) ?? 0) + 1);
  const labels = new Map();
  const seen = new Map();
  const all = list.some(paneless) ? new Map(terminals().map(k => [k.address, k])) : null;
  for (const a of list) {
    if (paneless(a)) {
      const name = called(all.get(a.address) ?? a);
      labels.set(a.address, { label: name, detail: name });
      continue;
    }
    const tab = tabs.get(a.tab);
    const many = counts.get(a.tab) > 1;
    const lead = many ? a : leads.get(a.tab);
    const program = lead?.program?.name;
    const live = clean(lead?.title);
    const path = /^[~/]|^[A-Za-z]:\\/.test((lead?.title ?? "").replace(/^[^\p{L}\p{N}~/]+/u, ""));
    const telling = live && live !== (lead?.terminal ?? lead?.address) && live !== program && !path && !live.includes("@") && live.toLowerCase() !== lead?.program?.key;
    const fixed = many ? a.pane_name : lead?.name;
    const custom = tab?.named && tab.name !== program && !many;
    // As its pane is called: the agent's name, then the pane's.
    const given = a.agent_name || a.pane_name;
    const label = given || (custom ? tab.name : fixed || (telling ? live : tab?.name ?? a.title ?? program ?? ""));
    const detail = !given && !custom && !fixed && /^\d+$/.test(label) ? null : label;
    const key = JSON.stringify([a.space_name, detail]);
    seen.set(key, (seen.get(key) ?? 0) + 1);
    labels.set(a.address, { label, detail, key });
  }
  for (const entry of labels.values()) {
    if (entry.detail === null && seen.get(entry.key) > 1) entry.detail = entry.label;
  }
  return labels;
}

// What a row calls its agent. A tab's number says less than the program.
const nameOf = (a, { label, detail }) => detail ?? (/^\d+$/.test(label) ? a.program?.name || label : label);

export function age(ms) {
  const minutes = Math.floor(ms / 60000);
  if (minutes < 1) return "<1m";
  if (minutes < 60) return `${minutes}m`;
  const hours = Math.floor(minutes / 60);
  return hours < 24 ? `${hours}h` : `${Math.floor(hours / 24)}d`;
}

function appIcon(program, size, t) {
  if (!program?.icon) return null;
  return program.tint
    ? svg(program.icon).size(size).flex_none().text_color(t.foreground)
    : image(program.icon).size(size).flex_none();
}

// Every card has a bar in its space's color; where you are, it is full, on a tint of the accent. Folded, the bar stands at the window's edge.
export const here = t => tint(t.accent, "24") ?? t.selected;
// A color, see-through. A theme's own can have an alpha already; null for a form this can't change.
export function tint(color, alpha) { const rgb = /^#[0-9a-f]{6}/i.exec(color)?.[0]; return rgb ? rgb + alpha : null; }
export const CARD = 42, GAP = 4;
export const bar = (color, on) => div().absolute().left(6).top(on ? 9 : 12).bottom(on ? 9 : 12).w(3).rounded(2).bg(color).opacity(on ? 1 : 0.55);
export const foldedBar = color => div().absolute().left(0).top(8).bottom(8).w(4).rounded(2).bg(color);
const spaceColor = (t, a) => markFill(t, shared("space.colors")?.[a.space]);

// Folded: a dot on the corner says how it is going. Idle needs none.
export function badge(t, status) {
  if (!["blocked", "working", "done"].includes(status)) return null;
  return h_flex().absolute().right(-3).bottom(-3).size(12).rounded(6).bg(t.chrome ?? t.background).items_center().justify_center()
    .child(div().size(8).rounded(4).bg(t[status]));
}

export function mark(t, status, compact = false) {
  if (status === "blocked") return h_flex().h(18).px(compact ? 4 : 6).flex_none().items_center().justify_center().rounded(5)
    .bg(tint(t.blocked, "26") ?? t.raised).text_color(t.blocked).text_size("small").font_semibold().child(compact ? "!" : "Needs you");
  const slot = h_flex().w(14).flex_none().items_center().justify_center();
  if (status === "working") return slot.child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900));
  const dot = div().size(7).rounded_full();
  if (status === "idle") return slot.child(dot.border(1.5).border_color(t.idle ?? t.dim));
  return status === "done" ? slot.child(dot.bg(t.done)) : slot;
}

// The groups the person folded, by id. Shared: the spaces list needs to know how tall the agents are.
const FOLDED = "agents.folded";
const foldedGroups = () => new Set([shared(FOLDED) ?? []].flat());

// How tall the agents list is with everything in it: its heading, a card for each agent and a heading for
// each group, without what is folded. For the spaces above it, which take what it leaves.
export function agentsTall(folded) {
  const list = agents();
  if (folded) return 90 + list.length * 42;
  if (!list.length) return 80;
  const groupOf = a => a.pinned ? "pinned" : groupedBySpace() ? `space-${a.space}` : null;
  const groups = new Set(list.map(groupOf).filter(Boolean)), hidden = foldedGroups();
  return 40 + list.filter(a => !hidden.has(groupOf(a))).length * (CARD + GAP) + groups.size * 30;
}

export class AgentList {
  constructor(cx, persist) {
    this.persist = persist;
    this.pendingPins = new Map();
    this.writingPins = new Set();
    this.restoringPins = new Set();
    this.changed = this.savedChanges();

    if (persist) cx.timer.every(30000, cx => { if (window()?.visible && agents().length) cx.notify(); });
  }

  // Agent address -> its status and since when. Another copy of this list may have written it last.
  savedChanges() {
    try {
      const saved = JSON.parse(localStorage.getItem("agents.changed") ?? "{}");
      return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
    } catch { return {}; }
  }

  restorePins(all) {
    const stored = localStorage.getItem("agents.pendingPins");
    if (!stored) return;
    let pins;
    try { pins = JSON.parse(stored); } catch { return; }
    if (!Array.isArray(pins) || !pins.length) return;

    const live = new Map(all.filter(terminal => terminal.state === "live").map(terminal => [terminal.address, terminal]));
    // The core's label is the confirmation, even if the write was sent earlier.
    const pending = pins.filter(address => {
      if (typeof address !== "string" || !address) return false;
      const terminal = live.get(address);
      if (!terminal || terminal.labels?.["apollo.pinned"]) {
        this.restoringPins.delete(address);
        return !terminal;
      }
      if (!this.restoringPins.has(address)) {
        this.restoringPins.add(address);
        run("terminal.pin", { terminal: address, pinned: true });
      }
      return true;
    });
    if (pending.length !== pins.length) localStorage.setItem("agents.pendingPins", JSON.stringify(pending));
  }

  togglePin(agent, cx) {
    const request = this.pendingPins.get(agent.address);
    this.writePin(agent.address, !(request?.visible ? request.pinned : agent.pinned), cx);
  }

  writePin(address, pinned, cx) {
    const request = { pinned, accepted: false, visible: true };
    this.pendingPins.set(address, request);
    this.hovered = null;
    cx.notify();
    // The feedback can expire while an older request still holds up this one.
    cx.timer.after(4000, cx => {
      if (this.pendingPins.get(address) !== request) return;
      request.visible = false;
      if (request.accepted) this.pendingPins.delete(address);
      cx.notify();
    });

    // Use the same core label as terminal.pin, with a result we can check.
    // Serialize clicks on one row so a slow pin cannot overwrite a newer unpin.
    if (this.writingPins.has(address)) return;
    this.writingPins.add(address);
    cx.spawn(async cx => {
      try {
        for (let next = this.pendingPins.get(address); next; next = this.pendingPins.get(address)) {
          let accepted = false;
          try {
            const result = await apc(["label", address, `apollo.pinned=${next.pinned ? "1" : ""}`]);
            accepted = result.code === 0;
          } catch {}
          if (this.pendingPins.get(address) !== next) continue;
          if (accepted && next.visible) next.accepted = true;
          else this.pendingPins.delete(address);
          cx.notify();
          break;
        }
      } finally {
        this.writingPins.delete(address);
      }
    });
  }

  track(list, now) {
    if (this.persist) this.changed = this.savedChanges();
    let dirty = false;
    for (const a of list) {
      const status = a.status === "done" ? "idle" : a.status;
      const previous = this.changed[a.address];
      if ((previous?.s ?? previous?.status) === status) continue;
      this.changed[a.address] = { s: status, at: now };
      dirty = true;
    }
    if (!dirty) return;
    const addresses = new Set(list.map(a => a.address));
    for (const [address, entry] of Object.entries(this.changed)) {
      if (!addresses.has(address) && now - entry.at > 30 * 86400000) {
        delete this.changed[address];
      }
    }
    if (this.persist) localStorage.setItem("agents.changed", JSON.stringify(this.changed));
  }

  // `boxed`: in its machine's box, whose heading names the machine.
  row(t, a, { label, detail }, now, byPriority, boxed) {
    const machine = machineOf(a), gone = awayOf(machine), away = Boolean(gone);
    // Away, its status is what it was then.
    const duration = away ? agoOf(gone) : age(now - this.changed[a.address].at);
    const pic = appIcon(a.program, 18, t);
    const word = away ? was[a.status] : sections[a.status], ink = away || a.status === "idle" ? t.dim : t[a.status];
    // Under a space's own heading, its name would only repeat.
    const where = [byPriority || a.pinned ? a.space_name : null, boxed || !machine ? null : machineLabel(machine), duration].filter(Boolean).join(" · ");
    return h_flex().id(`agent-${a.address}`).relative().h(CARD).mb(GAP).pl(17).pr(10).gap(10).rounded(9).flex_none().items_center()
      .bg(a.focused ? here(t) : t.raised)
      .when(!a.focused, el => el.hover(s => s.bg(t.hover))).cursor_pointer()
      .child(bar(spaceColor(t, a), Boolean(a.focused)))
      .tooltip([a.space_name, detail, machine && machineLabel(machine)].filter(Boolean).join(" · "))
      .on_hover((over, cx) => {
        if (over) this.hovered = a.address;
        else if (this.hovered === a.address) this.hovered = null;
        cx.notify();
      })
      .on_click(() => goTo(a))
      .on_mouse_down("right", () => menuOf(a))
      .when(Boolean(pic), el => el.child(div().id(`agent-icon-${a.address}`).flex_none().when(away, icon => icon.opacity(0.4)).child(pic)))
      .child(v_flex().flex_1().min_w(0)
        .child(div().w_full().truncate().line_height(1.3).text_color(away ? t.dim : a.status === "idle" && !a.focused ? t.muted : t.foreground).child(nameOf(a, { label, detail })))
        .child(h_flex().w_full().min_w(0).gap(4).items_center().text_size("small").line_height(1.3).text_color(t.dim)
          .when(Boolean(word), el => el.child(div().flex_none().text_color(ink).child(word)).child("·"))
          .child(div().flex_1().min_w(0).truncate().child(where))))
      .when(this.hovered === a.address, el => el.child(
        div().id(`pin-${a.address}`).p(2).rounded(4).flex_none().text_color(t.dim).cursor_pointer()
          .hover(s => s.bg(t.hover).text_color(t.foreground))
          .tooltip(a.pinned ? "Unpin" : "Pin to the top")
          .on_click((_e, cx) => {
            cx.stop_propagation();
            this.togglePin(a, cx);
          })
          .child(svg(`mods/workspace-chrome/${a.pinned ? "pin-off" : "pin"}.svg`).size(13))));
  }

  // Every agent's rows. With `boxes` (machines), those of each machine's box instead, in that order.
  rows(t, folded, boxes = null) {
    const all = terminals();
    if (this.persist) this.restorePins(all);
    const list = agents().map(agent => {
      const request = this.pendingPins.get(agent.address);
      if (!request?.visible) return agent;
      if (request.accepted && agent.pinned === request.pinned) {
        this.pendingPins.delete(agent.address);
        return agent;
      }
      return { ...agent, pinned: request.pinned };
    });
    const now = Date.now();
    const known = a => awayOf(machineOf(a)) ? null : a.status;
    this.track(list, now);
    const top = list.map(a => ({ agent: a, state: known(a) }));
    const byPriority = !groupedBySpace();
    // Those of machines that are away come last, in the order they had.
    if (byPriority) top.sort((a, b) => urgency(b.state) - urgency(a.state)
      || (a.state || b.state ? 0 : urgency(b.agent.status) - urgency(a.agent.status))
      || this.changed[b.agent.address].at - this.changed[a.agent.address].at
      || b.agent.seq - a.agent.seq);
    const pinned = top.filter(item => item.agent.pinned);
    const rest = top.filter(item => !item.agent.pinned);

    const parts = boxes
      ? boxes.map(machine => ({ machine, pinned: pinned.filter(({ agent }) => machineOf(agent) === machine), rest: rest.filter(({ agent }) => machineOf(agent) === machine) }))
      : [{ pinned, rest }];
    const ordered = parts.flatMap(part => [...part.pinned, ...part.rest]);
    setAgentOrder(ordered.map(({ agent }) => agent.address));
    const titles = labelsFor(ordered.map(({ agent }) => agent));
    const tile = ({ agent: a, state }) => {
      const name = nameOf(a, titles.get(a.address)), away = awayOf(machineOf(a));
      return h_flex().relative().h(42).flex_none().items_center().justify_center()
        .when(Boolean(a.focused), el => el.child(foldedBar(spaceColor(t, a))))
        .child(h_flex().id(`agent-${a.address}`).relative().size(34).rounded(9).items_center().justify_center().cursor_pointer()
          .bg(a.focused ? here(t) : tint(spaceColor(t, a), "38") ?? t.raised).hover(s => s.bg(t.hover))
          .tooltip([name, a.space_name, away ? was[a.status] : sections[state], agoOf(away)].filter(Boolean).join(" · ")).on_click(() => goTo(a))
          .on_mouse_down("right", () => menuOf(a))
          .child(div().when(Boolean(away) || (state === "idle" && !a.focused), el => el.opacity(away ? 0.4 : 0.55))
            .child(appIcon(a.program, 18, t) ?? div().text_color(t.foreground).child([...name][0]?.toUpperCase() ?? "?")))
          .children([away ? null : badge(t, state)].filter(Boolean)));
    };

    const hidden = foldedGroups();
    const draw = ({ machine, pinned, rest }) => {
      if (folded) return [...pinned, ...rest].map(tile);
      const groups = pinned.length ? [{ id: machine ? `pinned-${machine}` : "pinned", label: "Pinned", members: pinned }] : [];
      for (const item of rest) {
        const { agent } = item;
        // By priority, each card says its status: one list, without headings.
        const id = byPriority ? "all" : `space-${agent.space}`;
        if (groups.at(-1)?.id === id) groups.at(-1).members.push(item);
        else groups.push({ id, label: byPriority ? null : agent.space_name, members: [item] });
      }
      return groups.flatMap(({ id, label, members }) => {
        const open = !label || !hidden.has(id);
        const top = members.reduce((top, { agent }) => urgency(known(agent)) > urgency(top) ? known(agent) : top, null);
        const header = label && h_flex().id(`agent-section-${id}`).mt(4).h(26).px(8).gap(7).flex_none().items_center().text_size("small")
          .text_color(t.dim).child(div().font_medium().truncate().child(label))
          .when(!open, el => el.child(div().text_color(t.dim).child(String(members.length))))
          .rounded(7).hover(s => s.bg(t.hover)).cursor_pointer()
          .on_click((_e, cx) => {
            const now = foldedGroups();
            if (open) now.add(id);
            else now.delete(id);
            // Without those of spaces that are gone.
            setShared(FOLDED, [...now].filter(group => !group.startsWith("space-") || spaces().some(s => `space-${s.id}` === group)));
            cx.notify();
          })
          .child(div().flex_1())
          .when(!open && top && top !== "idle", el => el.child(mark(t, top, true)))
          .when(!open, el => el.child(svg("mods/workspace-chrome/chevron-right.svg").size(13).text_color(t.dim)));
        return [...(header ? [header] : []), ...(open ? members.map(({ agent: a }) => this.row(t, a, titles.get(a.address), now, byPriority, Boolean(boxes))) : [])];
      });
    };
    return boxes ? parts.map(draw) : draw(parts[0]);
  }
}
