import { div, image, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { agents, spaces, machines, machineLabel, openOverlay, run, setShared, settings, shared, setAgentOrder, window } from "apollo";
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
// What the sidebar's boxes are: the spaces, or the machines.
export const bySpace = () => shared("sidebar.group") === "space";

// Spaces with the same mark are one that has a part on each of their machines. It stands where its first part does.
export const keyOf = space => space.group ?? space.id;
export function joined(sp) {
  const all = new Map();
  for (const space of sp) all.set(keyOf(space), [...(all.get(keyOf(space)) ?? []), space]);
  return all;
}
// The parts that only add to a space which stands on another machine.
export const guestsOf = sp => new Set([...joined(sp).values()].flatMap(parts => parts.slice(1).map(part => part.id)));

// One that another agent started, without a pane of its own.
const paneless = a => a.pane === "";
// An agent, and right after it those it started that have no pane, as agents() lists them: they stay together.
// `items`: agents, or { agent } of each.
function families(items) {
  const found = [];
  for (const item of items) (item.agent ?? item).starter && found.length ? found.at(-1).push(item) : found.push([item]);
  return found;
}
// One that runs on another machine than the agent that started it stands in the box of its own.
function onOneMachine(family) {
  const found = new Map();
  for (const item of family) {
    const machine = machineOf(item.agent);
    found.set(machine, [...(found.get(machine) ?? []), item]);
  }
  return [...found.values()].map(items => items.map(item => ({ ...item, depth: (item.agent.depth ?? 0) - Math.min(...items.map(({ agent }) => agent.depth ?? 0)) })));
}
// How far a card is set in: a step for each agent above it, two at most.
const indent = (depth, narrow) => Math.min(depth, 2) * (narrow ? 8 : 16);

// A name that has to be short: what tells `box-1` from `box-2` is at its end.
const brief = name => { const signs = [...name]; return signs.length > 12 ? `${signs.slice(0, 5).join("")}…${signs.slice(-6).join("")}` : name; };
// The sign for another machine has a color of its own: no space has it. The tab bar has the same.
const quiet = t => { const [a, b] = [t.ansi4, t.muted].map(color => /^#([0-9a-f]{2})([0-9a-f]{2})([0-9a-f]{2})/i.exec(color)?.slice(1).map(part => parseInt(part, 16)));
  return a && b ? `#${a.map((part, i) => Math.round(part + (b[i] - part) / 3).toString(16).padStart(2, "0")).join("")}` : t.muted; };
// The second line of a card: what doesn't fit goes as a whole, the last one first. It wraps, and only its first row is seen.
const fits = (first, parts) => { const high = Math.ceil(17 * (settings()?.ui_text_small ?? 1));
  return h_flex().flex_1().min_w(0).h(high).gap(4).flex_wrap().overflow_hidden()
    .children([first && first.h(high), ...parts.map((part, i) => div().h(high).flex_none().child(first || i ? `\u00b7 ${part}` : part))].filter(Boolean)); };
// Where something is, at the right end of a card's second line.
const chip = ({ glyph, text, color }, off) => h_flex().h(17).px(5).gap(4).flex_none().items_center().rounded(5).border_1()
  .border_color(tint(color, "99") ?? color).text_color(color).font_medium().when(off, el => el.opacity(0.6))
  .child(svg(`mods/workspace-chrome/${glyph}.svg`).size(11).flex_none()).child(brief(text));
// It opens over the tab.
const goTo = a => paneless(a) ? run("terminal.peek", { terminal: a.address }) : run("pane.focus", { pane: a.pane });
const menuOf = a => openMenu(paneless(a) ? "helper" : "agent", { terminal: a.address });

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

// Before the icon of an agent that another one started, where it has no pane of its own.
const childMark = t => svg("mods/workspace-chrome/corner-down-right.svg").size(12).flex_none().text_color(t.dim);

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
  const groupOf = a => a.pinned ? "pinned" : a.background ? "background" : groupedBySpace() ? `space-${a.space}` : null;
  const all = families(list).map(family => [groupOf(family[0]), family.length]);
  const groups = new Set(all.map(([group]) => group).filter(Boolean)), hidden = foldedGroups();
  return 40 + all.reduce((sum, [group, count]) => sum + (hidden.has(group) ? 0 : count), 0) * (CARD + GAP) + groups.size * 30;
}

export class AgentList {
  constructor(cx, persist) {
    this.persist = persist;
    this.pendingPins = new Map();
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

  // The row shows a click at once: until the core has it, or for a few seconds.
  togglePin(agent, cx) {
    const { address } = agent, before = this.pendingPins.get(address);
    // While an earlier click is on its way, the row's own pin can still be from before it.
    const request = { pinned: !(before ?? agent).pinned, first: !before };
    this.pendingPins.set(address, request);
    this.hovered = null;
    cx.notify();
    cx.timer.after(4000, cx => {
      if (this.pendingPins.get(address) !== request) return;
      this.pendingPins.delete(address);
      cx.notify();
    });
    run("terminal.pin", { terminal: address, pinned: request.pinned });
  }

  track(list, now) {
    if (this.persist) this.changed = this.savedChanges();
    let dirty = false;
    for (const a of list) {
      const status = a.status === "done" ? "idle" : a.status;
      const previous = this.changed[a.address];
      if (previous?.s === status) continue;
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

  // `box`: what its box is, "space" or "machine"; null without boxes. `from`: the agent that started it.
  // `home`: the machine where its space stands. `depth`: how many of its box are above it.
  row(t, a, now, { byPriority, box, from, home, depth }) {
    const machine = machineOf(a), gone = awayOf(machine), away = Boolean(gone);
    // Away, its status is what it was then.
    const duration = away ? agoOf(gone) : age(now - this.changed[a.address].at);
    const pic = appIcon(a.program, 18, t);
    const word = away ? was[a.status] : sections[a.status], ink = away || a.status === "idle" ? t.dim : t[a.status];
    // By space it says its machine, by machine its space when that stands on another one.
    const color = spaceColor(t, a), guest = box === "machine" && Boolean(a.space_name) && home !== undefined && home !== machine;
    const sign = box === "space" ? machine && { glyph: "server", text: machineLabel(machine), color: quiet(t) } : guest && { glyph: "layers", text: a.space_name, color };
    // Under a space's own heading, its name would only repeat.
    const where = [box && a.starter && !depth && from && `by ${from}`, box !== "space" && !guest && (byPriority || a.pinned || a.background) ? a.space_name : null,
      !box && machine && machineLabel(machine), duration].filter(Boolean);
    // That its starter closed comes before how it is, unless it needs the person.
    const closed = a.starter_closed && "Starter closed", leads = closed && (away || a.status !== "blocked");
    const says = guest ? `${a.names.short} runs on ${machine ? machineLabel(machine) : "this computer"} and works for ${a.space_name}, which is on ${home ? machineLabel(home) : "this computer"}`
      : [a.space_name, a.names.short, from && `from ${from}`, machine && machineLabel(machine)].filter(Boolean).join(" · ");
    const card = h_flex().id(`agent-${a.address}`).relative().h(CARD).mb(GAP).ml(indent(depth, this.narrow)).pl(17).pr(10).gap(10).rounded(9).flex_none().items_center()
      .bg(a.focused ? here(t) : t.raised)
      .when(!a.focused, el => el.hover(s => s.bg(t.hover))).cursor_pointer()
      .child(bar(color, Boolean(a.focused)))
      .tooltip(says)
      .on_hover((over, cx) => {
        if (over) this.hovered = a.address;
        else if (this.hovered === a.address) this.hovered = null;
        cx.notify();
      })
      .on_click(() => goTo(a))
      .on_mouse_down("right", () => menuOf(a))
      .when(Boolean(a.starter) && (!box || depth > 0), el => el.child(childMark(t).mr(-5)))
      .when(Boolean(pic), el => el.child(div().id(`agent-icon-${a.address}`).flex_none().when(away, icon => icon.opacity(0.4)).child(pic)))
      .child(v_flex().flex_1().min_w(0)
        .child(div().w_full().truncate().line_height(1.3).text_color(away ? t.dim : a.status === "idle" && !a.focused ? t.muted : t.foreground).child(a.names.short))
        .child(h_flex().w_full().min_w(0).gap(4).items_center().text_size("small").line_height(1.3).text_color(t.dim)
          .child(fits(leads ? div().flex_none().child(closed) : word ? div().flex_none().text_color(ink).child(word) : null, [leads ? word : closed, ...where].filter(Boolean)))
          .when(Boolean(sign), el => el.child(chip(sign, away)))))
      .when(this.hovered === a.address && !a.starter, el => el.child(
        div().id(`pin-${a.address}`).p(2).rounded(4).flex_none().text_color(t.dim).cursor_pointer()
          .hover(s => s.bg(t.hover).text_color(t.foreground))
          .tooltip(a.pinned ? "Unpin" : "Pin to the top")
          .on_click((_e, cx) => {
            cx.stop_propagation();
            this.togglePin(a, cx);
          })
          .child(svg(`mods/workspace-chrome/${a.pinned ? "pin-off" : "pin"}.svg`).size(13))));
    if (a.focused) this.front = card;
    return card;
  }

  // Every agent's rows. With `boxes`, those of each box instead, in that order: machines, or with `by`
  // "space" the ids of spaces, and null for those without a tab.
  rows(t, folded, boxes = null, by = "machine") {
    this.front = null; // The card of the agent in front.
    const list = agents().map(agent => {
      const request = this.pendingPins.get(agent.address);
      if (!request) return agent;
      if (request.first && agent.pinned === request.pinned) {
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
    // An agent moves with those it started. One of them that needs the person lifts them all.
    const all = families(top).flatMap(family => boxes && by === "machine" ? onOneMachine(family) : [family]), lead = family => family.find(item => item.state === "blocked") ?? family[0];
    // Those of machines that are away come last, in the order they had.
    if (byPriority) all.sort((x, y) => {
      const a = lead(x), b = lead(y);
      return urgency(b.state) - urgency(a.state)
        || (a.state || b.state ? 0 : urgency(b.agent.status) - urgency(a.agent.status))
        || this.changed[b.agent.address].at - this.changed[a.agent.address].at
        || b.agent.seq - a.agent.seq;
    });
    // Each with the one that started it, in the box of its machine. Those without a tab are a group at the end.
    const groupOf = agent => agent.pinned ? "pinned" : agent.background ? "background" : "rest";
    const ids = new Set(boxes), sp = boxes ? spaces() : [], first = joined(sp);
    const homeOf = new Map(sp.map(space => [space.id, first.get(keyOf(space))[0].machine ?? null]));
    // By space it stands below the machine where it runs, also when a tab of another one shows it. Those it started stand with it.
    const partOf = agent => first.get(keyOf(sp.find(space => space.id === agent.space) ?? { id: agent.space }))?.find(part => (part.machine ?? null) === machineOf(agent))?.id ?? agent.space;
    const boxOf = agent => by === "machine" ? machineOf(agent) : agent.background ? null : ids.has(partOf(agent)) ? partOf(agent) : null;
    const of = (group, box) => all.filter(([{ agent }]) => groupOf(agent) === group && (box === undefined || boxOf(agent) === box)).flat();

    const parts = boxes
      ? boxes.map(machine => ({ machine, pinned: of("pinned", machine), rest: of("rest", machine), background: of("background", machine) }))
      : [{ pinned: of("pinned"), rest: of("rest"), background: of("background") }];
    const ordered = parts.flatMap(part => [...part.pinned, ...part.rest, ...part.background]);
    setAgentOrder(ordered.map(({ agent }) => agent.address));
    const named = new Map(ordered.map(({ agent }) => [agent.address, agent.names.short]));
    const tile = ({ agent: a, state }) => {
      const name = named.get(a.address), away = awayOf(machineOf(a));
      const card = h_flex().relative().h(42).flex_none().items_center().justify_center()
        .when(Boolean(a.focused), el => el.child(foldedBar(spaceColor(t, a))))
        .child(h_flex().id(`agent-${a.address}`).relative().size(34).rounded(9).items_center().justify_center().cursor_pointer()
          .bg(a.focused ? here(t) : tint(spaceColor(t, a), "38") ?? t.raised).hover(s => s.bg(t.hover))
          .tooltip([name, a.starter && `from ${named.get(a.starter)}`, a.space_name, away ? was[a.status] : sections[state], agoOf(away)].filter(Boolean).join(" · ")).on_click(() => goTo(a))
          .on_mouse_down("right", () => menuOf(a))
          .child(div().when(Boolean(away) || (state === "idle" && !a.focused), el => el.opacity(away ? 0.4 : 0.55))
            .child(appIcon(a.program, 18, t) ?? div().text_color(t.foreground).child([...name][0]?.toUpperCase() ?? "?")))
          .children([away ? null : badge(t, state)].filter(Boolean)));
      if (a.focused) this.front = card;
      return card;
    };

    const hidden = foldedGroups();
    const draw = ({ machine, pinned, rest, background }) => {
      if (folded) return [...pinned, ...rest, ...background].map(tile);
      // In the box of a space, those that are pinned only stand first.
      const groups = !pinned.length ? [] : by === "space" && machine ? [{ id: "all", label: null, members: [...pinned] }] : [{ id: machine ? `pinned-${machine}` : "pinned", label: "Pinned", members: pinned }];
      for (const item of rest) {
        const { agent } = item;
        // By priority, each card says its status: one list, without headings.
        // Nor has a space one that stands in the box of another machine.
        const guest = boxes && by === "machine" && homeOf.has(agent.space) && homeOf.get(agent.space) !== machine;
        const id = byPriority || by === "space" ? "all" : guest ? "guests" : `space-${agent.space}`;
        if (groups.at(-1)?.id === id) groups.at(-1).members.push(item);
        else groups.push({ id, label: id === "all" || guest ? null : agent.space_name, members: [item] });
      }
      if (background.length) groups.push({ id: machine ? `background-${machine}` : "background", label: "Background", members: background, counted: true });
      return groups.flatMap(({ id, label, members, counted }) => {
        const open = !label || !hidden.has(id);
        const top = members.reduce((top, { agent }) => urgency(known(agent)) > urgency(top) ? known(agent) : top, null);
        const header = label && h_flex().id(`agent-section-${id}`).mt(4).h(26).px(8).gap(7).flex_none().items_center().text_size("small")
          .text_color(t.dim).child(div().font_medium().truncate().child(label))
          .when(!open || counted, el => el.child(div().text_color(t.dim).child(String(members.length))))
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
        return [...(header ? [header] : []), ...(open ? members.map(({ agent: a, depth }) => this.row(t, a, now, {
          byPriority, box: boxes && by, from: a.starter && named.get(a.starter), home: homeOf.get(a.space), depth: depth ?? a.depth ?? 0,
        })) : [])];
      });
    };
    return boxes ? parts.map(draw) : draw(parts[0]);
  }
}
