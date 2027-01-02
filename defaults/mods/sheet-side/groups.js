// The sidebar by space: a box for each space with its agents, one part for each machine that it is on.

import { div, svg } from "gpui-kit";
import { h_flex } from "gpui-base";
import { run } from "apollo";
import { joined, keyOf, openMenu } from "./agents.js";
import { markFill, trying } from "./spaces.js";

const glyph = (name, size) => svg(`mods/workspace-chrome/${name}.svg`).size(size).flex_none();

// `list` is the SpaceList: git, folds, drags and what it knows of the machines are the same in both groupings.
// `box`: { agentsOf(ids) -> (id or null: those outside of every space) => rows, front(), status(ids) }.
export function spaceBoxes(list, t, collapsed, sp, ms, colors, box) {
  const rows = list.ordered(sp, ms), byId = new Map(rows.map(r => [r.w.id, r])), all = joined(sp), folds = list.foldedSpaces();
  const fromIndex = list.pressed === null ? -1 : sp.findIndex(s => s.id === list.pressed);
  const out = [], put = (items, ...how) => { const at = out.length; out.push(...list.frame(t, items, ...how)); return at; };
  list.activeAt = -1;
  // A box is where its first part is.
  const groups = rows.map(first => [first, all.get(keyOf(first.w)).map(space => byId.get(space.id)).filter(Boolean)]).filter(([first, parts]) => parts[0] === first);
  const agents = box.agentsOf(groups.flatMap(([, parts]) => parts.map(part => part.w.id)));
  for (const [first, parts] of groups) {
    const key = keyOf(first.w), front = parts.find(part => part.w.active) ?? first, status = box.status(parts.map(part => part.w.id));
    const on = parts.some(part => part.w.active), fill = markFill(t, colors[first.w.id]), folded = folds.has(key);
    const head = collapsed ? list.tile({ ...first, whole: true, w: { ...first.w, active: on, status } }, t, fill, parts.every(part => list.stateOf(part.w.machine ?? null, ms).away), front.w) : list.spaceHead(first, t, { fill, fromIndex, sp, on, folded, front, status,
      fold: cx => { list.foldSpace(key, !folded, new Set(all.keys())); cx.notify(); } });
    const inside = folded && !collapsed ? [] : parts.flatMap((part, i) => {
      const m = part.w.machine ?? null, now = list.stateOf(m, ms), cards = agents(part.w.id);
      if (collapsed) return cards;
      const line = m || parts.length > 1 ? partHead(list, t, part, now, i > 0) : div().pl(12).pr(8).pb(4).flex_none().child(list.where(part, t));
      return [line, ...list.failure(t, now, part.w.id), ...list.guidance(t, now, false, part.w.id), ...cards];
    });
    const items = [head, ...inside], start = put(items, null, collapsed, on);
    if (on) list.activeAt = start + Math.max(0, items.indexOf(box.front()));
  }
  const loose = agents(null);
  if (loose.length) put(loose, null, collapsed);
  // A machine without a space is only here while it needs the person, or is not known yet.
  for (const m of list.remotes([], box.machines)) {
    const now = list.stateOf(m, ms), loading = now.connected && !now.rebuilt && list.loading(m, sp, ms);
    if (sp.some(space => space.machine === m) || (now.connected && !now.rebuilt && !loading)) continue;
    const head = list.machineHead(t, now, { collapsed, folded: false, status: null, box: true });
    put([head, ...(loading ? [list.loadingRow(t, m, collapsed)] : collapsed ? [] : list.failure(t, now, m)), ...list.guidance(t, now, collapsed)], now.away, collapsed);
  }
  return out;
}

// The line of one machine in the box of a space: its name, the branch there and how the machine is. A click
// goes to what runs there, the other button has the machine's menu.
function partHead(list, t, { w, g }, { m, repair, machine, title, away, connected, word, rebuilt, off, login }, line) {
  const ink = away ? t.blocked : t.muted;
  return h_flex().id(`part-${w.id}`).h(26).px(8).gap(7).items_center().flex_none().text_size("small").text_color(t.dim).cursor_pointer().hover(s => s.bg(t.hover))
    .on_click(() => run("space.select", { id: w.id }))
    .when(line, el => el.mt(2).border_t(1).border_color(t.border))
    .on_mouse_down("right", () => openMenu("machine", { machine: m }))
    .tooltip([title, g?.top ?? w.folder, g?.branch].filter(Boolean).join(" · "))
    .child(glyph(m ? "server" : "monitor", 13).text_color(ink)).child(div().flex_initial().min_w(0).truncate().text_color(ink).child(title))
    .child(div().flex_1())
    .when(connected && Boolean(g?.branch), el => el.child(div().flex_initial().min_w(0).truncate().child(g.branch)))
    .when(!connected && !rebuilt && !login && !off, el => el.child(div().flex_none().when(Boolean(away), el => el.text_color(t.blocked)).child(word)))
    .when(rebuilt, el => el.child(div().id(`part-connect-${w.id}`).flex_none().cursor_pointer().text_color(repair?.error ? t.blocked : t.muted).hover(s => s.text_color(t.foreground))
      .tooltip(repair?.error || "This machine was rebuilt or replaced. Click to connect to the new one.")
      .on_click((_e, cx) => { cx.stop_propagation(); list.reconnect(machine, cx); }).child(trying(repair) ? "Connecting…" : repair?.error ? "failed · Connect" : "rebuilt · Connect")))
    .child(div().size(6).rounded(3).flex_none().bg(away ? t.blocked : connected ? t.ansi2 : t.dim));
}
