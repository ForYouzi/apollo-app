// Go to a tab. Drops from the Terminals layout's space chip (popup, at: "top"). Spaces with
// something that needs you come first, quiet spaces (no agent running)
// fold into "earlier". Type to filter, ↑/↓ and Enter to go, ctrl+d to close
// a tab, Esc to leave. Last rows: new work (a tab here, a space on this
// computer or on each connected machine). With props { move: pane } it asks where that pane goes.

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { agents, machineLabel, machineRecords, machines, panes, spaces, terminals, run, apc, theme, settings, props, closeOverlay, shared, setShared } from "apollo";

const MARK = { ansi6: "#22a99a", ansi3: "#e3814f", ansi4: "#5b8def", ansi5: "#8b7cf6", ansi2: "#3fae6a", ansi1: "#d9649a" };

// Space colors, kept by space id in shared "space.colors": a theme
// color name ("ansi6") or a picked #rrggbb. A space seen without one gets
// the theme color fewest spaces use, once; every mod does the same in the
// same order, so they agree, and adding or renaming spaces moves nothing.
const PROJECT_COLORS = ["ansi6", "ansi3", "ansi4", "ansi5", "ansi2", "ansi1"];
function spaceColors() {
  const ids = new Set(spaces().map((p) => p.id));
  const kept = Object.fromEntries(Object.entries(shared("space.colors") ?? {}).filter(([id]) => ids.has(id) || id.includes("/"))); // A machine that is away takes its spaces along.
  let changed = Object.keys(kept).length !== Object.keys(shared("space.colors") ?? {}).length;
  for (const p of spaces()) {
    if (kept[p.id] || p.name === "~") continue;
    const uses = (c) => Object.values(kept).filter((v) => v === c).length;
    kept[p.id] = PROJECT_COLORS.reduce((best, c) => (uses(c) < uses(best) ? c : best));
    changed = true;
  }
  if (changed) setShared("space.colors", kept);
  return kept;
}
function spaceColor(t, p) {
  if (p.name === "~") return t.dim;
  const c = spaceColors()[p.id] ?? PROJECT_COLORS[0];
  return c.startsWith("#") ? c : (MARK[c] ?? t[c]);
}

// Keep the whole leading emoji in the avatar (same rule in spaces and picker).
// Newer pictographs such as 🖥 may be drawn as emoji without VS16. A trailing
// selector, modifier or joiner can signal that we matched only part of a glyph.
const EMOJI = /^(?:[#*0-9]\uFE0F?\u20E3|\p{Regional_Indicator}{2}|(?:\p{Emoji_Presentation}|(?=[\u{1F000}-\u{1FFFF}])\p{Extended_Pictographic}|\p{Extended_Pictographic}(?=\uFE0F)|\p{Emoji_Modifier_Base}(?=\p{Emoji_Modifier}))\uFE0F?[\p{Emoji_Modifier}\u{E0020}-\u{E007F}]*(?:\u200D\p{Extended_Pictographic}\uFE0F?\p{Emoji_Modifier}?)*)(?![\p{Grapheme_Extend}\p{Emoji_Modifier}\u200D])/u;
function spaceAvatar(name) {
  return EMOJI.exec(name)?.[0] ?? ([...name][0]?.toUpperCase() ?? "?");
}

function by(items, key) {
  const groups = new Map();
  for (const item of items) {
    const id = item[key];
    if (!groups.has(id)) groups.set(id, []);
    groups.get(id).push(item);
  }
  return groups;
}

// `groups`: the names of each agent its tab isn't enough to get to, by its address; those of the rest under null.
function matches(words, visible, groups) {
  const text = visible.toLowerCase();
  const hints = new Set();
  let agent = null;
  for (const word of words) {
    if (text.includes(word)) continue;
    let match;
    for (const [of, names] of groups) {
      match = names.find((s) => s?.toLowerCase().includes(word));
      if (match) { agent ??= of; break; }
    }
    if (!match) return null;
    hints.add(match);
  }
  return { hint: [...hints].join(" · "), agent };
}

// What a row is and where it goes: the tab's own row goes on to the agent it is called after.
const keyOf = (r) => `${r.kind} ${r.id ?? r.machine ?? r.w?.id ?? ""} ${r.agent ?? ""}`;

export default class Picker extends View {
  init(_props, cx) {
    this.filter = "";
    this.move = props()?.move;
    this.merge = props()?.merge; // A whole tab, which goes into another one.
    this.join = props()?.join; // A space, which becomes one with another one.
    this.input = InputState.new({ placeholder: this.join ? "Join with a space on another machine…" : this.merge ? "Move the tab into another one…" : this.move ? "Move the pane to a tab or space…" : "Go to a tab, space or agent…" });
    this.input.on("change", (_e, cx) => {
      this.filter = this.input.value().trim();
      this.at = this.filter ? Math.max(0, this.rows().filter(r => r.kind !== "head").findIndex(r => ["ctx", "agent"].includes(r.kind))) : 0;
      this.on = null;
      cx.notify();
    });
    this.input.on("submit", (_e, cx) => {
      const rows = this.rows().filter(r => r.kind !== "head");
      if (this.follow(rows)) this.go(rows[this.at], cx);
    });
    this.input.focus();
    cx.timer.after(600, () => this.input.focus());
    this.at = null;
    this.scroll = 0;
    this.showEarlier = false;
    this.machines = [];
    this.handle = cx.focus_handle();
    cx.spawn(async (cx) => {
      try {
        const r = await apc(["machine", "ls", "--json"]);
        if (r.code === 0) this.machines = (JSON.parse(r.stdout).machines ?? []).filter((m) => m.state === "connected" && !m.temporary).map((m) => m.name);
      } catch {}
      cx.notify();
    });
  }

  close() {
    closeOverlay(props().overlay);
  }

  // Nothing goes there or comes from there now: a machine that is away, and a device of an Apollo Network.
  closed(m) { return Boolean(m) && Boolean(machineRecords()?.find((k) => k.name === m)?.network || machines().some((k) => k.name === m && !k.connected)); }

  // The spaces on machines where this one has no part yet, each once.
  joins(words) {
    const all = spaces(), key = (s) => s.group ?? s.id, mine = all.find((s) => s.id === this.join);
    if (!mine) return [];
    const on = (s) => all.filter((part) => key(part) === key(s)).map((part) => part.machine ?? null), taken = new Set(on(mine));
    if ([...taken].some((m) => this.closed(m))) return [];
    const free = (s) => key(s) !== key(mine) && all.find((part) => key(part) === key(s)) === s && on(s).every((m) => !taken.has(m) && !this.closed(m));
    return all.filter((w) => free(w) && words.every((word) => w.name.toLowerCase().includes(word)))
      .map((w) => ({ kind: "join", id: w.id, w, name: w.name, who: on(w).map((m) => m ? machineLabel(m) : "This computer").join(" · "), status: w.status }));
  }

  rows() {
    const words = this.filter.toLowerCase().split(/\s+/).filter(Boolean);
    if (this.join) return this.joins(words);
    const all = by(agents(), "tab");
    const allPanes = panes();
    const perTab = by(allPanes, "tab");
    const live = terminals().filter((x) => x.state === "live");
    const children = by(live, "parent");
    const paned = new Set(allPanes.map((p) => p.terminal));
    const terms = new Map(live.map((x) => [x.address, x]));
    const shown = (address) => terms.get(address)?.names.short ?? address;
    const paneless = new Set(agents().filter((a) => a.pane === "").map((a) => a.address));
    // Team counts include children with panes. Search leaves them to their own tabs.
    function descendants(root, stopAtPane) {
      if (!children.has(root)) return [];
      const result = [];
      const seen = new Set([root]);
      for (const address of seen) {
        for (const child of children.get(address) ?? []) {
          if (seen.has(child.address) || (stopAtPane && paned.has(child.address))) continue;
          seen.add(child.address);
          result.push(child);
        }
      }
      return result;
    }
    const moving = this.move || this.merge, from = this.merge ?? (this.move && allPanes.find((p) => p.pane === this.move)?.tab), home = from && spaces().find((s) => s.tabs.some((c) => c.id === from));
    // To another machine goes what runs on one that is there, and only programs are seen there.
    const gone = (this.merge ? perTab.get(from) ?? [] : allPanes.filter((p) => p.pane === this.move)).map((p) => p.terminal).filter(Boolean).map((t) => t.includes("/") ? t.split("/")[0] : null);
    const leaves = gone.length > 0 && ![home?.machine, ...gone].some((m) => this.closed(m));
    const groups = spaces().filter((w) => !moving || (w.machine ?? null) === (home?.machine ?? null) || leaves && !this.closed(w.machine)).map((w) => {
      const ctxs = [];
      for (const ctx of w.tabs) {
        if (moving && ctx.id === from) continue;
        const mine = all.get(ctx.id) ?? [];
        const own = perTab.get(ctx.id) ?? [];
        const first = own.find((p) => p.program?.agent) ?? own[0], name = ctx.title;
        const who = mine.map((a) => a.program?.name ?? "agent").join(" · ");
        let found = [{ hint: "", agent: null }];
        if (words.length) {
          const names = new Map([[null, [ctx.name]]]), add = (of, ...more) => names.get(of)?.push(...more) ?? names.set(of, more);
          const leads = new Set(mine.map((a) => a.address));
          for (const p of own) {
            // An agent beside the focused pane, or one whose pane shows a child for now; the tab alone leads to the others.
            const to = leads.has(p.terminal) && (p.agent_terminal !== p.terminal || (own.length > 1 && !p.focused)) ? p.terminal : null;
            const term = terms.get(p.terminal);
            // A named pane hides its program. A child shown there for now has its own name below.
            add(to, p.agent_terminal && p.agent_terminal !== p.terminal ? null : p.agent_name, p.title, p.name, p.program?.name, p.default_name);
            if (!term) continue;
            add(to, term.agent_name, term.title, term.name);
            for (const child of descendants(term.address, true)) add(paneless.has(child.address) ? child.address : null, child.title, child.name, child.names.short);
          }
          const text = [w.name, name, who].join(" ");
          // A pane's default name starts with its folder's, mostly that of its space, which says nothing about its agent.
          const plain = new Set(own.map((p) => p.default_name)), tells = (s, word) => s?.toLowerCase().includes(word) && !(plain.has(s) && w.name.toLowerCase().includes(word));
          // The tab, and each agent there that it doesn't lead to; else what they say together.
          const tab = matches(words, text, [[null, names.get(null)]]), rows = [tab && { ...tab, own: true }];
          // The agent the tab's own row is called after is not listed again: that row goes to it.
          for (const [agent, its] of names) {
            const row = agent && matches(words, text, [[agent, its]]);
            if (!row || !its.some((s) => words.some((word) => tells(s, word)))) continue;
            if (rows[0] && agent === (first.agent_terminal || first.terminal)) rows[0].agent = agent === first.terminal ? agent : null; // A child shown there is there.
            else rows.push({ hint: row.hint || shown(agent), agent });
          }
          found = rows.filter(Boolean);
          if (!found.length) found = [matches(words, text, names)].filter(Boolean);
          // Who each row is, for two of one name: its agent, or the one whose name says why the tab is there.
          for (const f of found) {
            if (f.agent && !f.own) { f.is = { address: f.agent, name: shown(f.agent) }; continue; }
            const p = own.find((p) => p.agent_name && (name === p.agent_name || f.hint.includes(p.agent_name)));
            if (p) f.is = { address: p.agent_terminal ?? p.terminal, name: p.agent_name, tab: name === p.agent_name };
          }
        }
        let team = 0;
        for (const a of mine) team += descendants(a.address, false).length;
        if (moving) found.length = Math.min(found.length, 1); // It is about the tab, not about who is in it.
        found.forEach(({ hint, agent, is, own }) => ctxs.push({ id: agent && !own ? `${ctx.id}-${agent}` : ctx.id, w, ctx, name, who, hint, agent, is, own, team }));
      }
      return { w, ctxs };
    });
    // Two of one name, or two rows that say the same: their addresses tell them apart, as in the palette.
    const rows = groups.flatMap((g) => g.ctxs).filter((c) => c.is), same = new Map();
    const keys = (c) => [`name ${c.is.name}`, ...(c.agent && !c.own ? [`row ${c.ctx.id} ${c.hint}`] : [])];
    for (const c of rows) for (const key of keys(c)) same.set(key, (same.get(key) ?? new Set()).add(c.is.address));
    for (const [c, twice] of rows.map((c) => [c, keys(c).some((key) => same.get(key).size > 1)])) {
      if (twice) c[c.is.tab ? "name" : "hint"] += ` (${c.is.address})`;
    }
    const busy = groups.filter((p) => p.w.status && p.ctxs.length);
    const quiet = groups.filter((p) => !p.w.status && p.ctxs.length);
    busy.sort((a, b) => (b.w.status === "blocked") - (a.w.status === "blocked"));
    const out = [];
    // Those in the background have no tab to go to: a row for each. Nor has one whose starter closed, with those it started.
    const names = new Map(), alone = new Set();
    for (const a of agents()) if (a.background || !a.pane && (a.starter_closed || alone.has(a.starter))) alone.add(a.address);
    const back = agents().filter((a) => alone.has(a.address) && !moving).map((a) => {
      const k = terms.get(a.address) ?? a, name = a.names.short;
      names.set(name, (names.get(name) ?? 0) + 1);
      return { kind: "agent", id: `agent-${a.address}`, agent: a.address, status: a.status, name, who: a.program?.name ?? "agent", hint: a.space_name, says: [k.name, k.title] };
    });
    const found = back.flatMap((r) => {
      const hit = matches(words, [r.name, r.hint, r.who].join(" "), [[null, r.says]]);
      return hit ? [{ ...r, name: names.get(r.name) > 1 ? `${r.name} (${r.agent})` : r.name }] : [];
    });
    const add = ({ w, ctxs }, hidden) => {
      const rows = ctxs.filter((c) => Boolean(c.hint) === hidden);
      if (!rows.length) return;
      if (out.at(-1)?.w !== w) out.push({ kind: "head", w });
      for (const c of rows) out.push({ kind: "ctx", ...c });
    };
    for (const group of busy) add(group, false);
    if (found.length) out.push({ kind: "head", label: "Background" }, ...found);
    if (!words.length && quiet.length) out.push({ kind: "earlier", count: quiet.length });
    if (this.showEarlier || words.length) for (const group of quiet) add(group, false);
    if (words.length) for (const group of [...busy, ...quiet]) add(group, true);
    if (this.merge) return out;
    if (this.move) {
      const named = groups.map(({ w }) => w).filter((w) => words.every((word) => w.name.toLowerCase().includes(word)));
      // A space on several machines is one name: each of its parts says which machine it is on.
      const where = (w) => groups.some((o) => o.w.name === w.name && (o.w.machine ?? null) !== (w.machine ?? null)) ? ` on ${w.machine ? machineLabel(w.machine) : "this computer"}` : "";
      for (const w of named) out.push({ kind: "new", w, where: where(w) });
      // A new space is on the machine where it runs.
      if (!gone.some((m) => m !== (home?.machine ?? null) && this.closed(m))) out.push({ kind: "space", machine: null });
      return out;
    }
    out.push({ kind: "new" });
    out.push({ kind: "space", machine: null });
    for (const m of this.machines) out.push({ kind: "space", machine: m });
    return out;
  }

  // The list can change while it is open: the chosen entry stays chosen, and `at` is only the row it is
  // in now. False once it is gone: then nothing is chosen, until the person moves.
  follow(list) {
    if (this.on && this.on.at === this.at) {
      const i = list.findIndex(it => keyOf(it) === this.on.key);
      this.at = this.on.at = i < 0 ? Math.max(0, Math.min(this.at, list.length - 1)) : i;
      return i >= 0;
    }
    this.at = Math.max(0, Math.min(this.at, list.length - 1));
    this.on = list[this.at] && { at: this.at, key: keyOf(list[this.at]) };
    return Boolean(this.on);
  }

  go(r, cx) {
    if (!r) return;
    if (r.kind === "earlier") {
      this.at = this.rows().filter(r => r.kind !== "head").findIndex(r => r.kind === "earlier");
      this.showEarlier = !this.showEarlier;
      this.input.focus();
      cx.notify();
      return;
    }
    this.close();
    if (this.join) run("space.join", { id: this.join, with: r.id });
    else if (this.merge) { if (r.kind === "ctx") run("tab.merge", { id: this.merge, to: r.ctx.id }); }
    else if (this.move) run("pane.move", { pane: this.move, to: r.kind === "ctx" ? r.ctx.id : r.kind === "new" ? r.w.id : "space" });
    else if (r.kind === "ctx") {
      run("tab.select", { id: r.ctx.id });
      // Found by an agent the tab alone doesn't show: on to that one.
      if (r.agent) run("agent.focus", { terminal: r.agent });
    }
    else if (r.kind === "agent") run("agent.focus", { terminal: r.agent });
    else if (r.kind === "new") run("tab.new");
    else if (r.kind === "space") run("space.new", { machine: r.machine ?? "" });
  }

  glyph(t, st) {
    if (st === "working") return svg("mods/workspace-chrome/spinner.svg").size(12).flex_none().text_color(t.working).spin(900);
    return div().w(12).flex_none().text_color(t[st] ?? t.dim).child(st === "idle" ? "○" : st ? "●" : "·");
  }

  render() {
    const t = theme();
    const rows = this.rows();
    // Those that another agent started and that have no pane.
    const starters = new Set(agents().filter((a) => a.starter).map((a) => a.address));
    const pickable = rows.filter((r) => r.kind !== "head");
    // Opens on where you are.
    if (this.at === null) this.at = Math.max(0, pickable.findIndex((r) => r.kind === "ctx" && r.w.active && r.ctx.active));
    const sel = this.follow(pickable) ? pickable[this.at] : undefined;
    // One continuous strip: each row (and the group title before it) at a fixed
    // y. Scrolling moves the strip only as far as it takes to keep the selected
    // row in view, so the arrows can't run the selection off the list.
    const H = { head: 29, earlier: 35, new: 36, ctx: 32, agent: 32, space: 32 };
    const tops = [];
    let y = 0;
    rows.forEach((r) => { tops.push(y); y += H[r.kind] ?? 32; });
    const total = y;
    const height = Math.min(320, this.listHeight ?? 320);
    const fixed = total > height;
    const maxScroll = Math.max(0, total - height);
    this.scroll = Math.max(0, Math.min(this.scroll, maxScroll));
    const si = rows.indexOf(sel);
    if (si >= 0) {
      if (tops[si] < this.scroll) this.scroll = tops[si];
      if (tops[si] + (H[sel.kind] ?? 32) > this.scroll + height) this.scroll = tops[si] + (H[sel.kind] ?? 32) - height;
    }
    const place = (el, i) =>
      fixed
        ? el.absolute().left(0).right(0).top(tops[i] - this.scroll).bottom(height - (tops[i] + (H[rows[i].kind] ?? 32) - this.scroll))
        : el;
    const visible = (i) => !fixed || (tops[i] + (H[rows[i].kind] ?? 32) > this.scroll && tops[i] < this.scroll + height);

    const row = (r) => {
      if (r.kind === "head") {
        return h_flex()
          .px(10)
          .pt(10)
          .pb(3)
          .gap(8)
          .items_center()
          .text_size("small")
          .font_semibold()
          .text_color(t.dim)
          .when(Boolean(r.w), (el) => el.child(h_flex().size(18).rounded(5).bg(spaceColor(t, r.w)).items_center().justify_center().text_size("small").font_bold().text_color("#ffffff").child(spaceAvatar(r.w.name))))
          .child(r.label ?? (r.w.machine ? `${r.w.name} · ${machineLabel(r.w.machine)}` : r.w.name));
      }
      if (r.kind === "earlier") {
        return h_flex()
          .id("pk-earlier")
          .mt(6)
          .px(10)
          .py(6)
          .border_t(1)
          .border_color(t.border)
          .text_size("small")
          .text_color(t.dim)
          .cursor_pointer()
          .when(r === sel, (el) => el.bg(t.hover).text_color(t.foreground))
          .hover((s) => s.bg(t.hover).text_color(t.foreground))
          .on_click((_e, cx) => this.go(r, cx))
          .child(`earlier: ${r.count} quiet space${r.count > 1 ? "s" : ""} ${this.showEarlier ? "▴" : "▾"}`);
      }
      const on = r === sel;
      if (r.kind === "new" || r.kind === "space") {
        const label = r.kind === "new" ? (r.w ? `new tab in ${r.w.name}${r.where}` : "new tab") : r.machine ? `new space on ${machineLabel(r.machine)}` : "new space";
        return h_flex()
          .id(r.kind === "new" ? `pk-new${r.w ? `-${r.w.id}` : ""}` : `pk-space-${r.machine ?? "here"}`)
          .mx(4)
          .when(r.kind === "new", (el) => el.mt(4))
          .px(10)
          .h(32)
          .items_center()
          .rounded(7)
          .gap(10)
          .text_color(t.muted)
          .cursor_pointer()
          .when(on, (el) => el.bg(t.hover))
          .hover((s) => s.bg(t.hover))
          .on_click(() => this.go(r))
          .child(div().w(12).child("+"))
          .child(label);
      }
      const here = r.w?.active && r.ctx?.active, status = r.ctx ? r.ctx.status : r.status;
      return h_flex()
        .id(`pk-${r.id}`)
        .mx(4)
        .px(10)
.h(32)
        .rounded(7)
        .gap(10)
        .items_center()
        .cursor_pointer()
        .when(on, (el) => el.bg(t.hover))
        .hover((s) => s.bg(t.hover))
        .on_click(() => this.go(r))
        .child(this.glyph(t, status))
        .child(div().flex_1().truncate().text_color(t.foreground).when(here, (d) => d.font_semibold()).child(r.name))
        .when(starters.has(r.agent), (el) => el.child(svg("mods/workspace-chrome/corner-down-right.svg").size(12).mr(-4).flex_none().text_color(t.dim)))
        .when(r.hint, (el) => el.child(div().flex_1().truncate().text_size("small").text_color(t.dim).child(r.hint)))
        .when(status === "blocked", (el) => el.child(div().text_size("small").text_color(t.blocked).child("needs you")))
        .when(status === "done", (el) => el.child(div().text_size("small").text_color(t.done).child("finished")))
        .child(div().text_size("small").text_color(t.dim).child(r.who + (r.team ? `  +${r.team}` : "")));
    };

    // A space goes with its last tab.
    const last = this.merge && spaces().find((s) => s.tabs.some((c) => c.id === this.merge)), goes = last?.tabs.length === 1 && !(last.group && spaces().some((s) => s !== last && s.group === last.group)) ? last.name : null;
    return v_flex()
      .id("picker")
      .track_focus(this.handle)
      .w_full()
      .min_h(0)
      .p(18)
      .gap(10)
      .bg(t.popover)
      .text_size("normal")
      .on_key_down((e, cx) => {
        const k = e.key;
        if (k === "escape") return this.close();
        if (k === "down" || k === "up") {
          this.at = (this.at + (k === "down" ? 1 : pickable.length - 1)) % pickable.length;
          this.on = null;
        }
        else if (k === "d" && e.modifiers.control && !this.move && !this.merge && !this.join) {
          // Not from an agent's row: it would end the others in that tab, too.
          if (sel?.kind === "ctx" && (sel.own || !sel.agent)) {
            this.close();
            run("tab.close", { id: sel.ctx.id });
          }
        } else return;
        cx.stop_propagation();
        cx.notify();
      })
      .child(h_flex().items_center().child(div().flex_1().text_size("big").font_semibold().text_color(t.foreground).child(this.join ? `Join ${spaces().find((s) => s.id === this.join)?.name ?? "space"} with…` : this.merge ? "Move tab into…" : this.move ? "Move pane to…" : "Go to…")).child(div().id("picker-esc").px(6).py(2).rounded(5).text_size("small").text_color(t.dim).cursor_pointer().hover((s) => s.bg(t.hover).text_color(t.foreground)).on_click(() => this.close()).child("Esc")))
      .when(Boolean(goes), (el) => el.child(div().text_size("small").text_color(t.muted).child(`${goes} closes, its programs run on`)))
      .child(
        h_flex().h(36).flex_none().px(10).gap(8).items_center().rounded(9).border_1().border_color(t.accent).bg(t.background)
          .child(svg("mods/workspace-chrome/search.svg").size(15).text_color(t.dim))
          .child(Input.new(this.input).flex_1().h_full().text_size("normal").text_color(t.foreground)),
      )
      .child(
        v_flex()
          .id("pk-list")
          .on_size_change((size, cx) => {
            this.listHeight = size.height / settings().zoom;
            cx.notify();
          })
          .h(this.join && !rows.length ? 30 : Math.min(320, total))
          .min_h(0)
          .mb(6)
          .when(fixed, (el) =>
            el.overflow_hidden().on_scroll_wheel((e, cx) => {
              this.scroll = Math.max(0, Math.min(this.scroll - e.delta.y, maxScroll));
              // The selection follows the wheel, so the next frame doesn't scroll back to it.
              while (this.at < pickable.length - 1 && tops[rows.indexOf(pickable[this.at])] < this.scroll) this.at++;
              while (this.at > 0 && tops[rows.indexOf(pickable[this.at])] + (H[pickable[this.at].kind] ?? 32) > this.scroll + height) this.at--;
              cx.notify();
            }))
          .when(Boolean(this.join) && !rows.length, (el) => el.child(div().px(10).pb(8).text_color(t.dim).child("No space on another machine can be joined with it.")))
          .children(rows.map((r, i) => (visible(i) ? place(row(r), i) : null)).filter(Boolean)),
      );
  }
}
