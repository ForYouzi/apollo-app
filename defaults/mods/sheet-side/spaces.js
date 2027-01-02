// Workspace spaces adapted from Apollo's shipped spaces mod. Worktrees sit under their checkout,
// grouped by machine when more than one is known. Under a space's name, where its
// first terminal is now: folder, branch, ahead/behind. Agent state lives in the agents list, not here. Click to
// switch, right-click for its menu, drag to reorder.

import { div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { spaceBoxes } from "./groups.js";
import { age, awayOf, badge, bar, foldedBar, guestsOf, joined, keyOf, here, mark, openMenu, tint, CARD, GAP } from "./agents.js";
import { spaces, machines, machineLabel, machineRecords, panes, run, openOverlay, exec, apc, shared, setShared, watchFolder, window, checking, layoutOptions, home } from "apollo";

const runsOn = pane => (pane.terminal ?? "").includes("/") ? pane.terminal.split("/")[0] : null;

// Where a space is now: its first terminal's live folder, else where it was made.
// `ps`: panes(), read once by the caller (each read copies every pane).
export function place(s, ps) {
  const tabs = new Set((s.tabs ?? []).map((c) => c.id));
  // Not that of a program of another machine, which one of its tabs shows.
  return ps.find((p) => tabs.has(p.tab) && p.cwd && runsOn(p) === (s.machine ?? null))?.cwd || s.folder;
}

function spaceLocations(sp, ps) {
  const spaceByTab = new Map();
  const cwdBySpace = new Map();
  const machines = new Map(sp.map(s => [s.id, s.machine ?? null]));
  for (const s of sp) for (const tab of s.tabs ?? []) spaceByTab.set(tab.id, s.id);
  // Pane order decides the first live folder, even for a space with multiple tabs.
  for (const pane of ps) {
    const id = spaceByTab.get(pane.tab);
    if (id && pane.cwd && !cwdBySpace.has(id) && runsOn(pane) === machines.get(id)) cwdBySpace.set(id, pane.cwd);
  }
  const locations = sp.map(s => {
    const machine = s.machine ?? null;
    const cwd = cwdBySpace.get(s.id) ?? s.folder;
    return { machine, cwd, key: JSON.stringify([machine, cwd]) };
  });
  return { spaceByTab, locations };
}
const base = (path) => path.replace(/\/+$/, "").split("/").pop();
// The folder a space shows: its checkout, else the folder it's in. Windows paths may use either slash;
// elsewhere a backslash is part of a name.
const slashes = (path) => /^([a-z]:[\\/]|\\\\)/i.test(path) ? path.replace(/\\/g, "/") : path;
function folderName(cwd, g, machine) {
  const path = slashes(g?.top ?? cwd ?? "");
  return !machine && path === slashes(home()) ? "~" : base(path) || path;
}
// A repo's name from its git folder: the folder holding .git, a bare repo's own
// name, or the folder holding a hidden bare repo (<project>/.bare).
const repoName = (common) => {
  if (common.endsWith("/.git")) return base(common.slice(0, -5));
  const own = base(common);
  return own === ".bare" ? base(common.slice(0, -own.length - 1)) : own.replace(/\.git$/, "");
};
// By its place among the whole spaces the app shows the part that was in front last. An id is exactly that part.
function show(w, whole) {
  const all = joined(spaces()), key = keyOf(w);
  run("space.select", whole && all.get(key)?.length > 1 ? { index: [...all.keys()].indexOf(key) + 1 } : { id: w.id });
}
const WORST = ["blocked", "done", "working", "idle"];
// Changes made outside Apollo (an editor's save, a commit in another app): looked
// for this often, in repos the list shows, while the window is in front.
const FALLBACK = 60000;
// Places looked at together (two git runs each). All at once, a few hundred spaces
// run out of the app's open files (256 when started from the Dock on macOS) or
// past a machine core's 16 running execs, and those spaces wait for FALLBACK.
const AT_ONCE = 6;

// Both runs, finished: a place isn't done while one of its runs still holds a slot.
async function both(a, b) {
  const done = await Promise.allSettled([a, b]);
  const failed = done.find((d) => d.status === "rejected");
  if (failed) throw failed.reason;
  return done.map((d) => d.value);
}

// How tall the spaces list is, so that neither it nor the agents under it scroll where both fit: as
// its content. It takes what the agents (`agents` tall) leave free, or a quarter when that is more
// than it needs. Where the two don't fit, it has at most half or four spaces, whichever is less, and
// at least one. `chrome` is what stands above the spaces, `one` a space's own height.
export function listHeight(total, chrome, content, one, agents) {
  const free = total - agents, most = Math.max(Math.min(total / 2, chrome + 4 * one), free);
  return Math.max(Math.min(chrome + content, most), Math.min(total / 4, free), chrome + one);
}

export const PALETTE = [
  ["ansi6", "Cyan"], ["ansi3", "Yellow"], ["ansi4", "Blue"],
  ["ansi5", "Magenta"], ["ansi2", "Green"], ["ansi1", "Red"],
];
export const DEFAULT_COLOR = PALETTE[0][0];
// A colored square with the space's first letter, or its leading emoji. Theme colors can be
// too pale under a letter, so color names map to one strong color per hue, light and dark alike.
const STRONG = { ansi6: "#1b8a7e", ansi3: "#c8653a", ansi4: "#3f74d9", ansi5: "#7461e0", ansi2: "#2f8f55", ansi1: "#c24f84" };
const lettersOn = () => layoutOptions().space_marks === "letter";
// The color a space shows: the swatches in its menu use the same one.
export const markFill = (t, color) => lettersOn() && STRONG[color ?? DEFAULT_COLOR] || colorFill(t, color);
const luminance = hex => {
  const [r, g, b] = [1, 3, 5].map(i => parseInt(hex.slice(i, i + 2), 16) / 255)
    .map(c => c <= 0.03928 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4);
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
};
const letterMark = (name, fill, size, text, ink) => h_flex().size(size).flex_none().rounded(5).when(Boolean(fill), el => el.bg(fill))
  .items_center().justify_center().text_size(text).font_bold()
  // White on the strong colors; on a custom color, whichever of white or near-black reads better.
  .text_color(!fill ? ink : /^#[0-9a-f]{6}$/i.test(fill) && !Object.values(STRONG).includes(fill) && luminance(fill) > 0.18 ? "#1b1b1b" : "#ffffff")
  .child(EMOJI.exec(name)?.[0] ?? ([...name][0]?.toUpperCase() ?? "?"));

const colorFill = (t, color) => typeof color === "string" && /^#[0-9a-f]{6}$/i.test(color)
  ? color : t[color ?? DEFAULT_COLOR] ?? t[DEFAULT_COLOR];

// Keep the whole leading emoji in the avatar (same rule in spaces and picker).
// Newer pictographs such as 🖥 may be drawn as emoji without VS16. A trailing
// selector, modifier or joiner can signal that we matched only part of a glyph.
const EMOJI = /^(?:[#*0-9]\uFE0F?\u20E3|\p{Regional_Indicator}{2}|(?:\p{Emoji_Presentation}|(?=[\u{1F000}-\u{1FFFF}])\p{Extended_Pictographic}|\p{Extended_Pictographic}(?=\uFE0F)|\p{Emoji_Modifier_Base}(?=\p{Emoji_Modifier}))\uFE0F?[\p{Emoji_Modifier}\u{E0020}-\u{E007F}]*(?:\u200D\p{Extended_Pictographic}\uFE0F?\p{Emoji_Modifier}?)*)(?![\p{Grapheme_Extend}\p{Emoji_Modifier}\u200D])/u;

const REPAIRS = "sidebar.reconnecting";
// Being connected right now. Only for so long: Apollo can have been closed in the middle of it.
export const trying = repair => repair?.busy > Date.now() - 120000;

// Without those the person disconnected: the window tells them, as `off` in machines().
const staying = records => records.filter(m => !m.temporary && m.state !== "disconnected");
export async function coreMachines() {
  const result = await apc(["machine", "ls", "--json"]);
  return result.code === 0 ? staying(JSON.parse(result.stdout).machines ?? []) : null;
}

export class SpaceList {
  // `live`: whether the page this list is on is the one shown. The other looks nothing up.
  constructor(cx, persist, live = () => true) {
    this.persist = persist;
    this.live = live;
    this.git = {}; // location key -> { name, branch, ahead, behind, repo, linked }, null: not a repo
    this.checked = {}; // location key -> when it was last looked at
    this.unsure = new Set(); // locations git couldn't answer for (a machine away)
    this.pending = new Set(); // locations to look at next
    this.busy = {}; // pane -> an agent working or a program in front of its shell
    this.ready = {}; // machine -> its layout was readable at the last look
    this.at = {}; // space -> its location key at the last look
    this.watching = new Map(); // local repos' pending folder watches
    // Spaces made while this runs wait (at most a moment) for their git, so a
    // worktree appears under its repo instead of jumping there.
    this.shown = new Set(spaces().map((s) => s.id));
    this.born = {};
    this.pressed = null;
    this.over = null;
    this.narrow = false; // too narrow for a folder and a branch on one line
    this.activeAt = -1; // the active space's place among the list's children (headers and rows), -1 when not drawn
    this.machines = [];
    this.machinesLoaded = false;
    this.folded = this.savedFolds();
    if (checking()) return;
    this.refreshMachines(cx);
    // Refresh only when the refs could have changed (see `due`).
    cx.timer.every(250, cx => {
      const paused = !live();
      if (this.paused && !paused) this.checked = {}; // Shown again: nothing was looked up meanwhile.
      this.paused = paused;
      if (!paused) this.repaired(machines().filter(m => m.name && m.connected));
      if (window()?.visible && !paused) this.checkNew(cx);
    });
  }

  // The machines whose rows are folded away. Another copy of this list may have written it last.
  savedFolds() {
    try { return new Set(JSON.parse(localStorage.getItem("machines.folded") ?? "[]")); } catch { return new Set(); }
  }

  // The same for the boxes of spaces, by the id that keyOf gives.
  foldedSpaces() {
    try { return new Set(JSON.parse(localStorage.getItem("spaces.folded") ?? "[]")); } catch { return new Set(); }
  }

  foldSpace(key, folded, known) {
    const all = this.foldedSpaces();
    folded ? all.add(key) : all.delete(key);
    // Without those of spaces that are gone.
    if (this.persist) localStorage.setItem("spaces.folded", JSON.stringify([...all].filter(one => known.has(one))));
  }

  // One machine's fold, on what is saved now: this list may have been behind the other page meanwhile.
  setFold(name, folded) {
    if (this.persist) this.folded = this.savedFolds();
    if (folded) this.folded.add(name);
    else this.folded.delete(name);
    if (this.persist) localStorage.setItem("machines.folded", JSON.stringify([...this.folded]));
  }

  // Machines that are being connected again, or could not be: name -> { busy, error }.
  // Read afresh each time: the sidebar's two pages work on the same record, also while one of them is at it.
  get reconnecting() {
    const saved = shared(REPAIRS);
    return saved && typeof saved === "object" && !Array.isArray(saved) ? saved : {};
  }

  // `state` null: nothing to repair any more.
  setRepair(name, state) {
    if (!this.persist) return;
    const { [name]: _, ...others } = this.reconnecting;
    setShared(REPAIRS, state ? { ...others, [name]: state } : others);
  }

  checkNew(cx) {
    const now = Date.now();
    const sp = spaces(), ms = machines();
    for (const s of sp) if (!this.shown.has(s.id)) this.born[s.id] ??= now;
    const due = this.due(now, sp, panes(), ms);
    if (due.size) this.refreshGit(due, cx);
    if (sp.some((s) => !this.shown.has(s.id)) || this.orderingDue(now, ms)) cx.notify();
  }

  // Places whose git could have changed: new ones (a new space, a cd), where a
  // command or an agent's turn just ended (a checkout, a commit, edits), those on
  // a machine that is back, and repos in view whose fallback is due.
  due(now, sp, ps, ms) {
    // Moved there: what it knew of that place may be old.
    const { spaceByTab, locations } = spaceLocations(sp, ps);
    const at = Object.fromEntries(sp.map((s, i) => [s.id, locations[i].key]));
    const placeByKey = new Map();
    for (const loc of locations) if (loc.cwd) placeByKey.set(loc.key, loc.machine);
    const keys = new Set(placeByKey.keys());
    for (const k of Object.keys(this.git)) if (!keys.has(k)) {
      delete this.git[k];
      delete this.checked[k];
      this.unsure.delete(k);
    }
    const repos = new Set(Object.values(this.git).filter(Boolean).map((g) => g.repo));
    for (const [repo, pending] of this.watching) if (!repos.has(JSON.stringify([null, repo]))) {
      this.watching.delete(repo);
      pending.cancel();
    }
    const due = new Set([...keys].filter((k) => !(k in this.git)));
    for (const [id, k] of Object.entries(at)) if (this.at[id] && this.at[id] !== k && keys.has(k)) due.add(k);
    this.at = at;
    const busy = {};
    for (const p of ps) {
      const space = spaceByTab.get(p.tab);
      if (!p.terminal || !space) continue;
      busy[p.pane] = p.status === "working" || !(p.program?.shell || p.program?.agent);
      if (this.busy[p.pane] && !busy[p.pane]) this.sameRepo(at[space], keys).forEach((k) => due.add(k));
    }
    this.busy = busy;
    const returned = new Set();
    for (const m of ms) {
      const ready = m.layout === "ready";
      if (ready && this.ready[m.name] === false) returned.add(m.name);
      this.ready[m.name] = ready;
    }
    const active = window()?.active;
    for (const [key, machine] of placeByKey) {
      if (returned.has(machine)) due.add(key);
      if (active && (this.git[key] || this.unsure.has(key)) && (this.by === "space" || !this.folded.has(machine))
        && now - (this.checked[key] ?? 0) > FALLBACK) due.add(key);
    }
    return due;
  }

  // `key` and the other places in its repo (a commit there moves their ahead/behind).
  sameRepo(key, keys) {
    const repo = this.git[key]?.repo;
    return [key, ...(repo ? [...keys].filter((k) => this.git[k]?.repo === repo) : [])];
  }

  // The machines as apollo-core told them since they were asked for.
  followMachines() {
    const records = machineRecords(), told = JSON.stringify(records);
    if (!records || told === this.told) return;
    this.told = told;
    this.machines = staying(records);
    this.machinesLoaded = true;
  }

  refreshMachines(cx) {
    const told = JSON.stringify(machineRecords());
    cx.spawn(async cx => {
      try {
        const known = await coreMachines();
        // What was told meanwhile is newer than this answer.
        if (known && (!machineRecords() || JSON.stringify(machineRecords()) === told)) {
          this.machines = known;
          this.machinesLoaded = true;
          this.repaired(known.filter(m => m.state === "connected"));
        }
      } catch {}
      cx.notify();
    });
  }

  // Connected again, perhaps by another version or from a terminal: nothing to repair.
  repaired(connected) {
    const open = this.reconnecting;
    for (const { name } of connected) if (Object.hasOwn(open, name) && !trying(open[name])) this.setRepair(name, null);
  }

  rebuilt(machine) {
    return machine?.state === "unreachable" && /^a different core answers there \("[^"]+"\)$/.test(machine.why ?? "");
  }

  reconnect(machine, cx) {
    if (!machine) return; // apollo-core's list is on its way.
    const name = machine.name;
    // What asked for it can be old: never replace a machine the window is connected to.
    if (trying(this.reconnecting[name]) || machines().some(m => m.name === name && m.connected)) return;
    const state = { busy: Date.now(), error: null };
    this.setRepair(name, state);
    cx.spawn(async cx => {
      try {
        // In one step: when it fails, the machine stays in the list as it was.
        const args = ["machine", "add"];
        if (machine.via) args.push("--via", machine.target);
        else args.push(machine.target);
        args.push("--name", name, "--replace", name);
        if (machine.session) args.push("--session", machine.session);
        if (machine.temporary) args.push("--hidden");
        const r = await apc([...args, "--json"]);
        if (r.code !== 0) {
          let error;
          try { error = JSON.parse(r.stdout || r.stderr).error?.message; } catch {}
          throw new Error(error || r.stderr || r.stdout || "Couldn't connect.");
        }
        this.setFold(name, false);
        this.setRepair(name, null);
      } catch (e) {
        this.setRepair(name, { ...state, busy: 0, error: String(e.message ?? e) });
      }
      this.refreshMachines(cx);
      cx.notify();
    });
  }

  // One look at a time, each place once however often it was asked for meanwhile.
  refreshGit(keys, cx) {
    for (const k of keys) this.pending.add(k);
    if (this.refreshing) return;
    this.refreshing = true;
    cx.spawn(async (cx) => {
      while (this.pending.size) {
        const keys = [...this.pending];
        this.pending.clear();
        let next = 0;
        await Promise.all(Array.from({ length: Math.min(AT_ONCE, keys.length) }, async () => {
          while (next < keys.length) await this.check(keys[next++], cx);
        }));
      }
      this.refreshing = false;
      cx.notify();
    });
  }

  // One place's git: branch, ahead/behind, its repo.
  async check(key, cx) {
    const [on, cwd] = JSON.parse(key);
    this.checked[key] = Date.now();
    this.unsure.delete(key);
    try {
      // Ref-only reads avoid scanning the worktree or waking its index watch.
      // Two reads: a folder name may itself contain a newline.
      const [r, common] = await both(
        exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
        exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
      );
      if (r.code !== 0 || common.code !== 0) {
        // Only git's own "no" is remembered as no repo; anything else is asked again.
        if (!/not a git repository/i.test(r.code !== 0 ? r.stderr : common.stderr)) {
          this.unsure.add(key);
          this.git[key] ??= null;
        } else this.git[key] = null;
        return;
      }
      // The repo's own .git folder names it; a worktree's top differs from it.
      const top = r.stdout.replace(/\n$/, ""), repo = common.stdout.replace(/\n$/, "");
      const [branch, counts] = await both(
        exec("git", ["symbolic-ref", "-q", "HEAD"], { cwd, on }),
        exec("git", ["rev-list", "--left-right", "--count", "HEAD...@{upstream}"], { cwd, on }),
      );
      const name = repoName(repo);
      const [ahead, behind] = counts.code === 0 ? counts.stdout.trim().split(/\s+/).map(Number) : [0, 0];
      const info = { name, top, branch: branch.code === 0 ? branch.stdout.trim().replace(/^refs\/heads\//, "") : "(detached)", ahead, behind, repo: JSON.stringify([on, repo]), linked: repo !== `${top}/.git` };
      this.git[key] = info;
      if (!on) this.watch(repo, cx);
    } catch {
      // Couldn't ask (the machine is away): keep what it showed, look again later.
      this.git[key] ??= null;
      this.unsure.add(key);
    }
  }

  watch(repo, cx) {
    if (this.watching.has(repo)) return;
    const pending = watchFolder(repo);
    this.watching.set(repo, pending);
    cx.spawn(async (cx) => {
      let current = pending;
      try {
        for (;;) {
          await current;
          if (this.watching.get(repo) !== current) return;
          if (!this.live()) break;
          const mine = JSON.stringify([null, repo]);
          const keys = Object.keys(this.git).filter((k) => this.git[k]?.repo === mine);
          if (!keys.length) break;
          this.refreshGit(keys, cx);
          current = watchFolder(repo);
          this.watching.set(repo, current);
        }
      } catch {}
      if (this.watching.get(repo) === current) this.watching.delete(repo);
    });
  }

  menu(w) {
    openOverlay({ mod: "sheet-side", kind: "popup", width: 216, height: 420, props: { menu: "space", space: w.id, apart: !this.by } });
  }

  orderingDue(now, ms) {
    return this.ordering && now - this.ordering.at >= 1000
      && this.ordering.machines.every(name => ms.some(m => m.name === name && m.layout === "ready"));
  }

  // Spaces in order, each worktree space moved under its main checkout's.
  ordered(sp, ms) {
    const { locations } = spaceLocations(sp, panes());
    const now = Date.now();
    const list = sp.map((w, i) => {
      const key = locations[i].key;
      if (!this.shown.has(w.id) && (key in this.git || now - (this.born[w.id] ??= now) > 1500))
        this.shown.add(w.id);
      return { w, i, g: this.git[key] ?? null, cwd: locations[i].cwd };
    });
    const mains = new Set(list.filter((r) => r.g && !r.g.linked).map((r) => r.g.repo));
    const nested = (r) => r.g?.linked && mains.has(r.g.repo);
    const worktrees = new Map();
    for (const r of list) {
      if (!nested(r)) continue;
      if (!worktrees.has(r.g.repo)) worktrees.set(r.g.repo, []);
      worktrees.get(r.g.repo).push({ ...r, tree: true });
    }
    const out = [];
    const placed = new Set(); // repos whose worktrees are listed (under the first of its spaces)
    for (const r of list) {
      if (nested(r)) continue;
      out.push({ ...r, tree: false });
      if (!r.g || r.g.linked || placed.has(r.g.repo)) continue;
      placed.add(r.g.repo);
      for (const k of worktrees.get(r.g.repo) ?? []) out.push(k);
    }
    // Simulate the batch so later indexes include earlier moves. An attempted
    // write can lose a sync conflict: allow the echo to settle before retrying.
    const order = sp.map(w => w.id);
    const target = out.map(r => r.w.id);
    const key = JSON.stringify([order, target, ms]);
    if (order.every((id, i) => id === target[i])) {
      this.ordering = null;
    } else if (this.ordering?.key !== key || this.orderingDue(now, ms)) {
      const moved = new Set();
      this.ordering = { key, at: Date.now(), machines: [] };
      for (let i = 0; i < out.length; i++) {
        const from = order.indexOf(out[i].w.id);
        if (from === i) continue;
        run("space.move", { id: out[i].w.id, index: i + 1 });
        moved.add(out[i].w.machine ?? null);
        order.splice(i, 0, order.splice(from, 1)[0]);
      }
      this.ordering.machines = [...moved];
    }
    return out.filter(r => this.shown.has(r.w.id));
  }

  // Every other machine with something to show, in the order of core's list. Which there are, the window says: `this.machines`
  // is apc's last answer, and only adds how each one is.
  remotes(sp, more = []) {
    return [...new Set([...machines().map(m => m.name), ...sp.map(s => s.machine), ...more].filter(Boolean))];
  }

  // One box around a machine's rows. Each row draws its own piece of the frame, so that the list still
  // scrolls by rows.
  // `on`: what is in front is in it. That shows also while its machine is away, which its head says.
  frame(t, rows, away, collapsed, on = false) {
    const edge = on ? t.accent : away ? tint(t.blocked, "55") ?? t.blocked : t.border;
    return rows.map((row, i) => v_flex().flex_none().px(collapsed ? 0 : 5).border_l(1).border_r(1).border_color(edge)
      .when(i === 0, el => el.pt(4).border_t(1).rounded_t(11))
      .when(i === rows.length - 1, el => el.pb(3).mb(8).border_b(1).rounded_b(11)).child(row));
  }

  // How a machine is, and what a person can do about it.
  stateOf(m, ms) {
    const repair = this.reconnecting[m];
    const machine = this.machines.find(k => k.name === m);
    // The window's own connection has the last word: apc's list is from its last look.
    const known = ms.find(k => k.name === m), off = Boolean(known?.off), title = m ? machineLabel(m) : "This computer";
    const on = known?.connected, away = awayOf(m), connected = !m || (on ?? machine?.state === "connected");
    // The window knows at once that a line is lost; apc's own word for it comes with the next look.
    const word = connected ? "connected" : off ? "disconnected" : away && [undefined, "connected", "unreachable"].includes(machine?.state)
      ? away.since ? `away ${age(Date.now() - away.since)}` : "away" : (machine?.state ?? "asleep").replace(/_/g, " ");
    const rebuilt = trying(repair) || (!connected && (this.rebuilt(machine) || Boolean(repair)));
    const login = !connected && machine?.state === "needs_login";
    const signIn = () => openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { login: m } });
    const connect = () => run("machine.connect", { machine: m });
    return { m, repair, machine, off, title, away, connected, word, rebuilt, login, signIn, connect };
  }

  // The line that a machine's box starts with. `box`: there is one.
  machineHead(t, { m, repair, machine, off, title, away, connected, word, rebuilt, login, signIn, connect }, { collapsed, folded, status, box, fold }) {
    const dot = away ? t.blocked : connected ? t[status] ?? t.ansi2 : t.dim;
    const icon = svg(`mods/workspace-chrome/${m ? "server" : "monitor"}.svg`).size(13).flex_none();
    return h_flex().id(`machine-${m ?? "local"}`).h(26).flex_none().px(8).gap(7).items_center().rounded(7).text_size("small").text_color(t.dim)
      .when(collapsed, el => el.justify_center().tooltip(login ? `${title} needs a login. Click to sign in.` : off ? `${title} · ${word}. Click to connect.` : m ? `${title} · ${word}` : title))
      .on_mouse_down("right", () => openMenu("machine", { machine: m }))
      .cursor_pointer().hover(s => s.bg(t.hover))
      .on_click((_e, cx) => {
        if (collapsed && login) { signIn(); return; }
        if (collapsed && off) { connect(); return; }
        fold?.(cx);
      })
      .when(!collapsed && machine?.keeps_running_after_logout === false, el => el.child(div().id(`machine-logout-${m}`)
        .flex_none().text_color(t.blocked).tooltip("Agents stop when you disconnect. Click for the fix.")
        .on_click((_e, cx) => { cx.stop_propagation(); openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { tab: "ssh" } }); }).child("⚠")))
      .when(collapsed, el => el.child(div().relative().flex_none().child(icon)
        .when(Boolean(m) || Boolean(status), el => el.child(div().absolute().right(-3).bottom(-2).size(6).rounded(3).bg(dot)))))
      .when(!collapsed, el => el.child(icon).child(div().flex_1().min_w(0).truncate().when(Boolean(box) && !away, el => el.text_color(t.foreground)).child(title))
        .when(Boolean(status) && !away, el => el.child(mark(t, status, true)))
        .when(Boolean(machine?.shadows_network), el => el.child(div().px(4).rounded(3).bg(t.raised).child("SSH")))
        .when(!connected && !rebuilt && !login && !off, el => el.child(div().flex_none().when(Boolean(away), el => el.text_color(t.blocked)).child(word)))
        .when(rebuilt, el => el.child(h_flex().flex_none().gap(3).items_center()
          .child(div().max_w(140).truncate().child(repair?.error ? box ? "failed ·" : repair.error : "rebuilt ·"))
          .child(div().id(`machine-connect-${m}`).text_color(repair?.error ? t.blocked : t.muted)
            .hover(s => s.text_color(t.foreground))
            .tooltip(repair?.error || "This machine was rebuilt or replaced. Click to connect to the new one.")
            .on_click((_e, cx) => { cx.stop_propagation(); this.reconnect(machine, cx); })
            .child(trying(repair) ? "Connecting…" : "Connect"))))
        .when(connected && !box, el => el.child(div().id(`machine-add-${m ?? "local"}`).flex_none().px(4).rounded(4).hover(s => s.bg(t.hover).text_color(t.foreground))
          .on_click((_e, cx) => { cx.stop_propagation(); run("space.new", { machine: m ?? "" }); }).child("+")))
        .child(div().size(6).rounded(3).flex_none().bg(away ? t.blocked : connected ? t.ansi2 : t.dim))
        .when(Boolean(fold), el => el.child(svg(`mods/workspace-chrome/chevron-${folded ? "right" : "down"}.svg`).size(11).flex_none())));
  }

  // Its layout is on its way, or a space of it waits for its git.
  loading(m, sp, ms) {
    const layout = ms.find(k => k.name === m)?.layout;
    return layout === "loading" || (!layout && this.machines.some(k => k.name === m && k.state === "connected"))
      || sp.some(s => (s.machine ?? null) === m && !this.shown.has(s.id));
  }

  loadingRow(t, m, collapsed) {
    return h_flex().id(`machine-loading-${m ?? "local"}`).h(28).flex_none().px(8).items_center().when(collapsed, el => el.justify_center()).text_size("small").text_color(t.dim).child(collapsed ? "…" : "Loading…");
  }

  // Why it could not be connected again, on a line of its own: beside the name it would push that out.
  failure(t, { rebuilt, repair }, key) {
    return rebuilt && repair?.error ? [div().id(`machine-error-${key}`).px(8).pb(5).flex_none().min_w(0).truncate().text_size("small").line_height(1.4).text_color(t.dim).tooltip(repair.error).child(repair.error)] : [];
  }

  // What to do where a machine needs the person. `key`: what it stands under, as more than one space can be there.
  guidance(t, { m, off, login, signIn, connect }, collapsed, key = m) {
    return !collapsed && (login || off) ? [h_flex().h(34).pl(8).pr(5).pb(4).gap(8).items_center().flex_none()
      .child(div().flex_1().min_w(0).truncate().text_size("small").text_color(off ? t.dim : t.blocked).child(off ? "Disconnected" : "Needs a login"))
      .child(div().id(`machine-${off ? "connect" : "login"}-${key}`).flex_none().h(24).px(9).flex().items_center().rounded(6).border_1().border_color(t.input)
        .bg(t.raised).text_size("small").font_medium().text_color(t.foreground).cursor_pointer().role("button").hover(s => s.bg(t.hover))
        .on_click((_e, cx) => { cx.stop_propagation(); off ? connect() : signIn(); }).child(off ? "Connect" : "Sign in"))] : [];
  }

  // The rows, under a header per machine once one isn't this computer. With `box`, a machine's rows are
  // in a box with its agents: { machines, spaces(m), agents(m), status(m) } gives the parts it lacks.
  grouped(t, collapsed, sp, ms, colors, box) {
    if (this.persist) this.folded = this.savedFolds();
    const rows = this.ordered(sp, ms);
    const fromIndex = this.pressed === null ? -1 : sp.findIndex(s => s.id === this.pressed);
    const draw = (r, off) => {
      const fill = markFill(t, colors[r.w.id]);
      return collapsed ? this.tile(r, t, fill, off) : this.row(r, t, fill, fromIndex, sp).when(Boolean(off), el => el.opacity(0.5));
    };
    // Where the active space's row lands among the children this returns: the list scrolls by its direct
    // children, and machine headers, login notes and loading rows count too.
    this.activeAt = -1;
    // A card or a tile, with the gap after it.
    const one = this.one = collapsed ? 38 : CARD + GAP;
    this.tall = rows.length * one;
    let before = 0;
    const remote = this.remotes(rows.map(r => r.w), box?.machines);
    const loading = m => this.loading(m, sp, ms), loadingRow = m => this.loadingRow(t, m, collapsed);
    if (!remote.length && !box) {
      if (loading(null) && !rows.length) return [loadingRow(null)];
      this.activeAt = rows.findIndex(r => r.w.active);
      return rows.map(r => draw(r));
    }
    const machineNames = [null, ...remote];
    // A space with parts on several machines stands once, in the box of its first one.
    const guests = guestsOf(sp), all = joined(sp);
    // It is in front with any of its parts.
    const wholeOf = r => {
      const parts = all.get(keyOf(r.w)), front = parts.find(part => part.active) ?? r.w;
      return parts.length < 2 ? r : { ...r, whole: true, w: { ...r.w, active: front.active, status: WORST.find(status => parts.some(part => part.status === status && !awayOf(part.machine))) ?? null } };
    };
    return machineNames.flatMap((m) => {
      const mine = rows.filter((r) => (r.w.machine ?? null) === m && !(box && guests.has(r.w.id))).map(r => box ? wholeOf(r) : r);
      const now = this.stateOf(m, ms), { repair, off, away, connected, rebuilt } = now;
      const folded = this.folded.has(m), status = box && folded ? box.status(m) : null;
      const head = this.machineHead(t, now, { collapsed, folded, status, box: Boolean(box), fold: cx => { this.setFold(m, !folded); cx.notify(); } });
      const empty = h_flex().id(`machine-new-${m ?? "local"}`).h(28).flex_none().px(8).gap(7).items_center().rounded(7)
        .text_size("small").text_color(t.dim).hover(s => s.bg(t.hover).text_color(t.foreground))
        .on_click(() => run("space.new", { machine: m ?? "" }))
        .child(svg("mods/workspace-chrome/plus.svg").size(12).flex_none()).child(div().min_w(0).truncate().child("New space there"));
      if (!collapsed && rebuilt) {
        before += 1;
        this.tall += 28 - mine.length * one;
        const why = box ? this.failure(t, now, m) : [];
        before += why.length;
        return box ? this.frame(t, [head, ...why], away ?? repair, collapsed, m === box.front) : [head];
      }
      const guidance = this.guidance(t, now, collapsed);
      if (box) {
        const cards = mine.map(r => draw(r, Boolean(away))), helpers = folded ? [] : box.agents(m);
        // Opened while it is away: its core has the spaces, so there is nothing to show yet.
        const unknown = Boolean(away) && !mine.length && !guidance.length;
        const bare = !mine.length && helpers.length > 0;
        const inside = folded ? guidance : [...(collapsed || unknown || off || bare ? [] : [box.spaces(m, connected)]), ...guidance,
          ...(mine.length ? cards : unknown && !collapsed ? [div().px(8).pb(5).flex_none().text_size("small").line_height(1.4).text_color(t.dim).child("Its spaces show here once it is back.")]
            : loading(m) ? [loadingRow(m)] : collapsed || !connected || bare ? [] : [empty]),
          ...(helpers.length ? [...(bare ? [] : [div().h(1).mx(collapsed ? 6 : 8).mt(collapsed ? 3 : 2).flex_none().bg(t.border)]), ...helpers] : [])];
        const all = [head, ...inside], at = folded ? -1 : all.indexOf(cards[mine.findIndex(r => r.w.active)]);
        if (at >= 0) this.activeAt = before + at;
        before += all.length;
        return this.frame(t, all, away, collapsed, m === box.front);
      }
      const items = [head, ...guidance, ...(folded ? [] : mine.length ? mine.map(r => draw(r, Boolean(away))) : loading(m) ? [loadingRow(m)] : collapsed || off ? [] : [empty])];
      this.tall += 28 + (folded ? -mine.length * one : mine.length || off ? 0 : 28) + (guidance.length ? 34 : 0);
      const first = folded ? -1 : mine.findIndex(r => r.w.active);
      if (first >= 0) this.activeAt = before + 1 + guidance.length + first;
      before += items.length;
      return items;
    });
  }

  // Folded: the space's letter in its color, with a dot for how its agents are doing.
  // `whole`: it stands for all parts of its space. `menu`: what its menu is about.
  tile({ w, tree, whole }, t, fill, off, menu = w) {
    const size = tree ? 24 : 30, emoji = EMOJI.exec(w.name)?.[0];
    return h_flex().relative().h(size + 8).flex_none().items_center().justify_center()
      .when(w.active, el => el.child(foldedBar(fill)))
      .child(h_flex().id(`space-${w.id}`).relative().size(size).rounded(8).items_center().justify_center().cursor_pointer()
        .when(w.active, el => el.bg(emoji ? t.selected : fill))
        .hover(s => s.opacity(0.85))
        .tooltip(w.name).on_click(() => show(w, whole)).on_mouse_down("right", () => this.menu(menu))
        .when(!w.active, el => el.child(div().absolute().top(0).left(0).size(size).rounded(8).bg(emoji ? t.raised : fill).opacity(emoji ? 1 : 0.22)))
        .child(emoji ? div().text_size(size / 2).child(emoji) : letterMark(w.name, w.active ? fill : null, size, size / 2, fill))
        .children([off ? null : badge(t, w.status)].filter(Boolean)))
      .when(Boolean(off), el => el.opacity(0.5));
  }

  // Ahead and behind: "\u21912", "\u21931".
  counts(g) {
    return [g?.ahead > 0 && `\u2191${g.ahead}`, g?.behind > 0 && `\u2193${g.behind}`].filter(Boolean);
  }

  // Under the name: folder and branch, each behind its icon. They share the line, the folder up to half of
  // it, so neither pushes the other out. Without room for both, the branch is only in the tooltip.
  where({ w, g, cwd }, t) {
    const part = (icon, text) => h_flex().min_w(0).gap(4).items_center()
      .child(svg(`mods/workspace-chrome/${icon}.svg`).size(11).flex_none()).child(div().min_w(0).truncate().child(text));
    const folder = part("folder", folderName(cwd, g, w.machine)), both = Boolean(g) && !this.narrow;
    return h_flex().gap(10).items_center().w_full().min_w(0).text_size("small").line_height(1.3).text_color(t.dim)
      .child(both ? folder.flex_none().max_w("50%") : folder).when(both, el => el.child(part("branch", g.branch).flex_initial()));
  }

  // Pressed and let go in place, it goes there. Dragged, it changes the order of the spaces of its machine.
  dragged(el, w, sp, whole) {
    return el
      .on_mouse_down("left", () => {
        this.pressed = w.id;
        this.over = w.id;
      })
      .on_mouse_move((_e, cx) => {
        if (this.pressed === null) return;
        const source = sp.find(s => s.id === this.pressed);
        const over = source && (source.machine ?? null) === (w.machine ?? null) ? w.id : null;
        if (this.over !== over) {
          this.over = over;
          cx.notify();
        }
      })
      .on_mouse_up("left", (_e, cx) => {
        const from = this.pressed;
        const over = this.over;
        this.pressed = null;
        this.over = null;
        if (from !== null && over === w.id && from !== w.id) {
          const index = spaces().find(s => s.id === w.id)?.index;
          if (index) run("space.move", { id: from, index });
        } else if (from === w.id) show(w, whole);
        cx.notify();
      });
  }

  // Where a dragged one lands.
  landing(t, w, i, fromIndex) {
    return this.pressed !== null && this.over === w.id && this.pressed !== w.id ? div().absolute().left(0).right(0).h(2).bg(t.accent)
      .when(fromIndex < i, line => line.bottom(0)).when(fromIndex > i, line => line.top(0)) : null;
  }

  // The first line of a space's box. `front`: the part in front, or the first one.
  spaceHead({ w, i, tree }, t, { fill, fromIndex, sp, on, folded, front, status, fold }) {
    const button = (id, icon, label, action) => h_flex().id(id).size(22).flex_none().items_center().justify_center().rounded(6).text_color(t.dim)
      .hover(s => s.bg(t.hover).text_color(t.foreground)).cursor_pointer().tooltip(label).on_mouse_down("left", (_e, cx) => cx.stop_propagation()).on_mouse_up("left", (_e, cx) => cx.stop_propagation())
      .on_click((_e, cx) => { cx.stop_propagation(); action(cx); }).child(svg(`mods/workspace-chrome/${icon}.svg`).size(icon === "plus" ? 14 : 11));
    return h_flex().id(`space-${w.id}`).relative().h(28).flex_none().pl(tree ? 14 : 8).pr(2).gap(8).items_center().rounded(7).cursor_pointer().hover(s => s.bg(t.hover))
      .when(this.pressed === w.id && this.over !== w.id, el => el.opacity(0.5))
      .children([this.landing(t, w, i, fromIndex)].filter(Boolean))
      .when(true, el => this.dragged(el, w, sp, true))
      .on_mouse_down("right", () => this.menu(front.w)).tooltip(w.name)
      .child(div().w(3).h(14).rounded(2).flex_none().bg(fill).opacity(on ? 1 : 0.7))
      .child(div().flex_1().min_w(0).truncate().font_medium().text_color(t.foreground).child(w.name))
      .when(Boolean(status) && (folded || status === "blocked"), el => el.child(mark(t, status, true)))
      .child(button(`space-add-${w.id}`, "plus", "New tab", () => run("tab.new", { space: front.w.id })))
      .child(button(`space-fold-${w.id}`, `chevron-${folded ? "right" : "down"}`, folded ? "Unfold" : "Fold", fold));
  }

  // A card like an agent's, with a bar in the space's color. A worktree's is set in under its checkout.
  row({ w, i, g, tree, cwd, whole }, t, fill, fromIndex, sp) {
    const on = w.active;
    const letters = lettersOn();
    const emoji = letters && EMOJI.exec(w.name)?.[0];
    return v_flex()
      .relative()
      .id(`space-${w.id}`)
      .when(Boolean(tree), el => el.ml(this.narrow ? 8 : 16))
      .pl(17)
      .pr(10)
      .h(CARD)
      .mb(GAP)
      .flex_none()
      .justify_center()
      .rounded(9)
      .bg(on ? here(t) : t.raised)
      .when(!on, (el) => el.hover((s) => s.bg(t.hover)))
      .child(bar(fill, on))
      .when(this.pressed === w.id && this.over !== w.id, (el) => el.opacity(0.5))
      .children([this.landing(t, w, i, fromIndex)].filter(Boolean))
      .when(true, el => this.dragged(el, w, sp, whole))
      .on_mouse_down("right", () => this.menu(w))
      .tooltip([w.name, g?.top ?? cwd, [g?.branch, ...this.counts(g)].filter(Boolean).join(" ")].filter(Boolean).join(" \u00b7 "))
      .child(
        h_flex()
          .gap(9)
          .items_center()
          .when(letters, el => el.child(letterMark(w.name, fill, 22, 12)))
          .child(v_flex().flex_1().min_w(0)
            .child(h_flex().w_full().min_w(0).gap(5).items_center()
              .child(div().flex_1().min_w(0).truncate().line_height(1.3).text_color(on ? t.foreground : t.muted).child(emoji ? w.name.slice(emoji.length).trimStart() : w.name))
              // In a narrow one only the tooltip has them: the name needs the room.
              .when(!this.narrow, el => el.children(this.counts(g).map(text => div().flex_none().text_size("small").text_color(t.dim).child(text)))))
            .child(this.where({ w, g, cwd }, t))),
      );
  }

  rows(t, collapsed, sp, box) {
    this.followMachines();
    this.by = box?.by; // What the boxes are, if there are any.
    const ms = machines();
    const colors = { ...(shared("space.colors") ?? {}) };
    let changed = false;
    // Absent spaces can be on a machine whose layout has not loaded yet.
    if (sp.length && this.machinesLoaded && ms.length && ms.every(m => m.layout === "ready")
      && this.machines.every(m => m.state === "connected" && ms.some(slot => slot.name === m.name))) {
      const ids = new Set(sp.map(p => p.id));
      for (const id of Object.keys(colors)) {
        if (ids.has(id)) continue;
        delete colors[id];
        changed = true;
      }
    }
    const counts = new Map(PALETTE.map(([token]) => [token, 0]));
    for (const color of Object.values(colors)) if (counts.has(color)) counts.set(color, counts.get(color) + 1);
    for (const p of sp) {
      if (colors[p.id] || p.name === "~") continue;
      let color = DEFAULT_COLOR;
      for (const [token, count] of counts) if (count < counts.get(color)) color = token;
      colors[p.id] = color;
      counts.set(color, counts.get(color) + 1);
      changed = true;
    }
    // The parts of one space have one color, the first one's.
    for (const [first, ...others] of joined(sp).values()) for (const part of others) if (colors[part.id] !== colors[first.id]) { colors[part.id] = colors[first.id]; changed = true; }
    if (changed) setShared("space.colors", colors);
    return box?.by === "space" ? spaceBoxes(this, t, collapsed, sp, ms, colors, box) : this.grouped(t, collapsed, sp, ms, colors, box);
  }
}
