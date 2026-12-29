import { div, image, svg } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { agents, terminals, panes, focused, spaces, machines, machineLabel, apc, openOverlay, run, setShared, shared, setAgentOrder, window, layoutOptions } from "apollo";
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
// The right-click menu of an agent, a helper or a machine.
export const openMenu = (tab, target) => openOverlay({ mod: "menu", kind: "popup", width: 216, height: 320, props: { tab, target } });
export const groupedBySpace = () => shared("agents.sort") === "grouped";

// Keep the same title rules as the shipped Agents list.
const clean = s => (s ?? "").replace(/^(?:\[ [!.] \] |[✋⏳]\uFE0F?(?=\s)|(?!(?:\p{Emoji}\uFE0F|[#*]\u20E3))[^\p{L}\p{N}\p{Ps}\p{Pi}\p{Emoji_Presentation}])+/u, "").trim();

function labelsFor(list) {
  const leads = new Map();
  for (const pane of panes()) {
    if (!pane.terminal) continue;
    const lead = leads.get(pane.tab);
    if (!lead || (!lead.program?.agent && (pane.program?.agent || (!lead.focused && pane.focused)))) leads.set(pane.tab, pane);
  }
  const tabs = new Map(spaces().flatMap(s => s.tabs).map(tab => [tab.id, tab]));
  const counts = new Map();
  for (const a of list) counts.set(a.tab, (counts.get(a.tab) ?? 0) + 1);
  const labels = new Map();
  const seen = new Map();
  for (const a of list) {
    const tab = tabs.get(a.tab);
    const many = counts.get(a.tab) > 1;
    const lead = many ? a : leads.get(a.tab);
    const program = lead?.program?.name;
    const live = clean(lead?.title);
    const path = /^[~/]|^[A-Za-z]:\\/.test((lead?.title ?? "").replace(/^[^\p{L}\p{N}~/]+/u, ""));
    const telling = live && live !== (lead?.terminal ?? lead?.address) && live !== program && !path && !live.includes("@") && live.toLowerCase() !== lead?.program?.key;
    const fixed = many ? a.pane_name : lead?.name;
    const custom = tab?.named && tab.name !== program && !many;
    const label = custom ? tab.name : fixed || (telling ? live : tab?.name ?? a.title ?? program ?? "");
    const detail = !custom && !fixed && /^\d+$/.test(label) ? null : label;
    const key = JSON.stringify([a.space_name, detail]);
    seen.set(key, (seen.get(key) ?? 0) + 1);
    labels.set(a.address, { label, detail, key });
  }
  for (const entry of labels.values()) {
    if (entry.detail === null && seen.get(entry.key) > 1) entry.detail = entry.label;
  }
  return labels;
}

// What a helper's row calls it: the name it was given, on its tab while it is alone there or on its
// pane, else its own.
const called = k => {
  const pane = panes().find(p => p.terminal === k.address), tab = pane && spaces().flatMap(s => s.tabs ?? []).find(tab => tab.id === pane.tab);
  const alone = tab?.named && agents().filter(a => a.tab === tab.id).length < 2;
  return (alone && tab.name) || pane?.name || k.name || k.template || k.program?.name || k.address;
};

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

// How tall the agents list is with everything in it: its heading, a card for each agent, a row for
// each helper and a heading for each group, without what is folded. For the spaces above it, which take what it leaves.
export function agentsTall(folded) {
  const list = agents(), listed = new Map(list.map(a => [a.address, a]));
  if (folded) return 90 + list.length * 42;
  if (!list.length) return 80;
  const all = new Map(terminals().map(k => [k.address, k])), choices = helperChoices();
  // The agent whose card a helper stands under.
  const lead = k => {
    let found = null, up = k.parent;
    for (const seen = new Set([k.address]); up && !seen.has(up); up = all.get(up)?.parent) { seen.add(up); if (listed.has(up)) found = up; }
    return found;
  };
  const rows = [...all.values()].filter(k => k.parent && k.state === "live").map(k => [k, lead(k)]).filter(([, a]) => a);
  const under = new Set(rows.map(([k]) => k.address)), cards = list.filter(a => a.pinned || !under.has(a.address));
  const groupOf = a => a.pinned ? "pinned" : groupedBySpace() ? `space-${a.space}` : null;
  const groups = new Set(cards.map(groupOf).filter(Boolean)), hidden = foldedGroups(), open = cards.filter(a => !hidden.has(groupOf(a)));
  // A helper that needs the person shows its whole family, as `rows` does.
  const waiting = k => (listed.get(k.address)?.status ?? (k.status === "error" ? "blocked" : k.status)) === "blocked";
  const helpers = open.reduce((sum, a) => {
    const own = rows.filter(([, lead]) => lead === a.address);
    return sum + ((choices[a.address] ?? layoutOptions().helpers === "folded") && !own.some(([k]) => waiting(k)) ? 0 : own.length);
  }, 0);
  return 40 + open.length * (CARD + GAP) + helpers * 26 + groups.size * 30;
}

// Agent address -> helpers folded (true) or shown (false), as the person last chose. Read fresh
// each time: several copies of this mod share the store, and none may write over another's click.
function helperChoices() {
  try {
    const value = JSON.parse(localStorage.getItem("helpers.folded") ?? "{}");
    return value && typeof value === "object" && !Array.isArray(value) ? value : {};
  } catch { return {}; }
}
const saveHelperChoices = choices => localStorage.setItem("helpers.folded", JSON.stringify(choices));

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
    // A fold outlives its agent only as long as the agent's age record does.
    if (this.persist) {
      const choices = helperChoices();
      const stale = Object.keys(choices).filter(a => !addresses.has(a) && !(a in this.changed));
      if (stale.length) { for (const a of stale) delete choices[a]; saveHelperChoices(choices); }
    }
    if (this.persist) localStorage.setItem("agents.changed", JSON.stringify(this.changed));
  }

  // `boxed`: in its machine's box, whose heading names the machine.
  row(t, a, { label, detail }, members, now, byPriority, folded, forced, boxed) {
    const toggle = (_e, cx) => {
      cx.stop_propagation();
      saveHelperChoices({ ...helperChoices(), [a.address]: !folded });
      cx.notify();
    };
    const machine = machineOf(a), gone = awayOf(machine), away = Boolean(gone);
    // Away, its status is what it was then.
    const duration = away ? agoOf(gone) : age(now - this.changed[a.address].at);
    const pic = appIcon(a.program, 18, t);
    const word = away ? was[a.status] : sections[a.status], ink = away || a.status === "idle" ? t.dim : t[a.status];
    // Under a space's own heading, its name would only repeat.
    const where = [byPriority || a.pinned ? a.space_name : null, boxed || !machine ? null : machineLabel(machine), duration].filter(Boolean).join(" · ");
    const helperStatus = members.reduce((top, kid) => urgency(kid.status) > urgency(top) ? kid.status : top, null);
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
      .on_click(() => run("pane.focus", { pane: a.pane }))
      .on_mouse_down("right", () => openMenu("agent", { terminal: a.address }))
      .when(Boolean(pic), el => el.child(div().id(`agent-icon-${a.address}`).flex_none().when(away, icon => icon.opacity(0.4)).child(pic)
        .when(members.length > 0 && !forced, icon => icon.on_click(toggle))))
      .child(v_flex().flex_1().min_w(0)
        .child(div().w_full().truncate().line_height(1.3).text_color(away ? t.dim : a.status === "idle" && !a.focused ? t.muted : t.foreground).child(nameOf(a, { label, detail })))
        .child(h_flex().w_full().min_w(0).gap(4).items_center().text_size("small").line_height(1.3).text_color(t.dim)
          .when(Boolean(word), el => el.child(div().flex_none().text_color(ink).child(word)).child("·"))
          .child(div().flex_1().min_w(0).truncate().child(where))))
      .when(members.length > 0, el => el.child(h_flex().id(`helper-fold-${a.address}`).gap(2).flex_none().items_center()
        .text_size("small").text_color(folded ? t[helperStatus] ?? t.dim : t.dim)
        .when(!forced, btn => btn.h(18).px(3).rounded(4).cursor_pointer()
          .hover(s => s.bg(t.hover).text_color(t.foreground))
          .on_click(toggle).tooltip(folded ? "Show helpers" : "Hide helpers"))
        .child(svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`).size(11))
        .when(folded, btn => btn.child(String(members.length)))))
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

  subRow(t, parent, { terminal: k, status, lines }, shown, listed, byPriority) {
    const pic = appIcon(k.program, 14, t);
    return h_flex().id(`helper-${parent}-${k.address}`).h(26).pl(28).pr(8).rounded(7).flex_none().items_center()
      .when(k.address === shown, el => el.bg(t.selected)).hover(s => s.bg(t.hover)).cursor_pointer()
      .on_click(() => run(listed.has(k.address) ? "pane.focus" : "terminal.peek", { terminal: k.address }))
      .on_mouse_down("right", () => openMenu("helper", { terminal: k.address }))
      .children(lines.map(line => div().self_start().mt(-4).w(9).h(17).mr(4).flex_none()
        .when(Boolean(line), el => el.border_l(1.5).border_color(t.input))
        .when(line === "└" || line === "├", el => el.border_b(1.5).rounded_bl(6))))
      .when(Boolean(pic), el => el.child(div().mr(8).child(pic)))
      .child(div().flex_1().min_w(0).truncate().text_color(k.address === shown ? t.foreground : t.muted).child(called(k)))
      .child(mark(t, status, byPriority));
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
    const listed = new Map(list.map(a => [a.address, a.status]));
    // With boxes, an agent that one on another machine started is in the box of its own machine, also
    // when helpers that no box lists are between them.
    const parents = new Map(all.map(k => [k.address, k.parent]));
    const elsewhere = k => {
      if (!boxes || !listed.has(k.address)) return false;
      const seen = new Set([k.address]);
      let up = k.parent;
      while (up && !listed.has(up) && !seen.has(up)) { seen.add(up); up = parents.get(up); }
      return Boolean(up) && listed.has(up) && machineOf(k) !== machineOf({ address: up });
    };
    const families = new Map();
    for (const k of all) {
      if (!k.parent || k.state !== "live") continue;
      if (elsewhere(k)) continue;
      if (!families.has(k.parent)) families.set(k.parent, []);
      families.get(k.parent).push(k);
    }
    const tree = (parent, lead = []) => {
      const members = families.get(parent) ?? [];
      return members.flatMap((k, i) => {
        const last = i === members.length - 1;
        const status = awayOf(machineOf(k)) ? null : listed.get(k.address) ?? (k.status === "error" ? "blocked" : k.status === "done" ? "idle" : k.status);
        return [{ terminal: k, status, lines: [...lead, last ? "└" : "├"] }, ...tree(k.address, [...lead, last ? "" : "│"])];
      });
    };
    const helpers = new Map(list.map(a => [a.address, tree(a.address)]));
    const nested = new Set([...helpers.values()].flatMap(ks => ks.map(k => k.terminal.address)));
    const now = Date.now();
    const known = a => awayOf(machineOf(a)) ? null : a.status;
    const status = a => [known(a), ...helpers.get(a.address).map(k => k.status === "done" ? "idle" : k.status)]
      .reduce((top, next) => urgency(next) > urgency(top) ? next : top, null);
    this.track(list, now);
    const top = list.filter(a => folded || a.pinned || !nested.has(a.address)).map(a => ({ agent: a, state: status(a) }));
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
    // A helper has no tile of its own: its parent's tile shows the family's most urgent status.
    const tile = ({ agent: a, state }) => {
      const name = nameOf(a, titles.get(a.address)), away = awayOf(machineOf(a));
      return h_flex().relative().h(42).flex_none().items_center().justify_center()
        .when(Boolean(a.focused), el => el.child(foldedBar(spaceColor(t, a))))
        .child(h_flex().id(`agent-${a.address}`).relative().size(34).rounded(9).items_center().justify_center().cursor_pointer()
          .bg(a.focused ? here(t) : tint(spaceColor(t, a), "38") ?? t.raised).hover(s => s.bg(t.hover))
          .tooltip([name, a.space_name, away ? was[a.status] : sections[state], agoOf(away)].filter(Boolean).join(" · ")).on_click(() => run("pane.focus", { pane: a.pane }))
          .on_mouse_down("right", () => openMenu("agent", { terminal: a.address }))
          .child(div().when(Boolean(away) || (state === "idle" && !a.focused), el => el.opacity(away ? 0.4 : 0.55))
            .child(appIcon(a.program, 18, t) ?? div().text_color(t.foreground).child([...name][0]?.toUpperCase() ?? "?")))
          .children([away ? null : badge(t, state)].filter(Boolean)));
    };

    const shown = focused()?.agent, hidden = foldedGroups();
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
        const choices = helperChoices();
        return [...(header ? [header] : []), ...(open ? members.flatMap(({ agent: a }) => {
          const kids = helpers.get(a.address);
          const forced = kids.some(k => k.status === "blocked");
          // Until the person chooses, the layout's option decides; a helper that needs you always shows.
          const folded = (choices[a.address] ?? layoutOptions().helpers === "folded") && !forced;
          return [this.row(t, a, titles.get(a.address), kids, now, byPriority, folded, forced, Boolean(boxes)),
            ...(folded ? [] : kids.map(k => this.subRow(t, a.address, k, shown, listed, byPriority)))];
        }) : [])];
      });
    };
    return boxes ? parts.map(draw) : draw(parts[0]);
  }
}
