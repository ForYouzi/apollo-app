// The changed files of one repository, kept up to date. No drawing here.
import { spaces, panes, focused, exec, watchFolder, window } from "apollo";
import { chunkPath, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy, unquote } from "./diff.js";
import { script } from "./git.js";

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = globalThis[Symbol.for("apollo.repoStatus.v2")] ??= new Map();

async function repoStatus(root, on, { after, visiting, urgent, allowInactive }, cx, current) {
  const repo = JSON.stringify([on, root]), now = Date.now();
  for (const [key, scan] of scans) {
    if (scan.pollAt <= now || (!scan.pollAt && scan.task.is_done())) scans.delete(key);
  }
  while (current()) {
    let scan = scans.get(repo);
    const pending = scan && !scan.pollAt && !scan.task.is_done();
    const reusable = scan?.status?.code === 0 && Date.now() < scan.pollAt
      && (scan.started >= after || (!urgent && Date.now() < scan.watchAt));
    if (!reusable && (!pending || (visiting && scan.started !== undefined && scan.started < after))) {
      if (!allowInactive && window()?.active === false) return null;
      const next = {};
      next.task = cx.spawn(async cx => {
        await cx.sleep(25); // Let both listeners for a watch batch join before starting Git.
        if (!allowInactive && window()?.active === false) return;
        next.started = Date.now();
        try {
          next.status = await exec("git", ["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"], { cwd: root, on });
        } catch (error) {
          next.error = error;
        } finally {
          const finished = Date.now(), duration = finished - next.started;
          const delay = duration < 500 ? 0 : Math.min(60000, 5 * duration);
          next.watchAt = finished + delay;
          next.pollAt = finished + Math.max(10000, delay);
          if (next.status?.code !== 0 && scans.get(repo) === next) scans.delete(repo);
        }
      });
      scans.set(repo, next);
      scan = next;
    }
    // Resume through our own host task, so another copy's close cannot cancel our follow-up work.
    while (current() && !scan.pollAt && !scan.task.is_done()) await cx.sleep(50);
    if (!current()) return null;
    if (!scan.pollAt) continue; // The scanning copy closed or reloaded.
    return scan;
  }
  return null;
}

// The folder in front: the focused pane's, or the repository a wide view of this panel shows.
export function location() {
  const space = spaces().find((s) => s.active), f = focused();
  const pane = f?.pane ? panes().find(p => p.pane === f.pane) : null;
  if (pane?.mod === "changes" && pane.props?.root) return { cwd: pane.props.root, on: pane.props.on ?? null };
  const on = f?.pane === null ? (f.terminal?.includes("/") ? f.terminal.split("/")[0] : null) : space?.machine ?? null;
  return { cwd: pane?.cwd || f?.cwd || space?.folder, on };
}

// The person's git settings must not change the text we read.
const DIFF = ["--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--full-index", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/", "--inter-hunk-context=0", "-U3"];
const FILES = 1000, READS = 8, IDS = 100;
// The app keeps the first 8 MiB a command answers and does not say that it cut the rest.
const ANSWER = 8 * 1024 * 1024 - 4;
const cutOff = (text) => text.length > ANSWER / 3 && text.length + (text.match(/[\u0080-\u07ff\ud800-\udfff]/g)?.length ?? 0) + 2 * (text.match(/[\u0800-\ud7ff\ue000-\uffff]/g)?.length ?? 0) >= ANSWER;
const UNREADABLE = "Too large or unreadable to show", NONE = "000000";
const batches = (all, size) => Array.from({ length: Math.ceil(all.length / size) }, (_, i) => all.slice(i * size, (i + 1) * size));
const slashes = (path) => String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
const shownLines = (text) => (text.endsWith("\n") ? text.slice(0, -1) : text).split("\n").map((l) => tidy(l.endsWith("\r") ? l.slice(0, -1) : l));
const bare = (name) => name.startsWith('"') ? unquote(name.slice(1, -1)) : name;
const firstLine = (text) => text.endsWith("\n") ? text.slice(0, -1).replace(/\r$/, "") : text;

// `git diff-tree --raw`: ":oldmode newmode oldid newid letter<tab>path". `hash` names both sides in full.
const entry = (row) => {
  const [facts, name] = [row.slice(1, row.indexOf("\t")), row.slice(row.indexOf("\t") + 1)], [om, nm, oid, nid, letter] = facts.split(" ");
  return { path: bare(name), om, nm, oid, nid, letter, old: om === NONE ? "" : `${om},${oid}`, id: nm === NONE ? "" : `${nm},${nid}`, hash: `${om === NONE ? "" : `${om},${oid}`}..${nm === NONE ? "" : `${nm},${nid}`}` };
};

// What the scripts say went wrong, for a person.
const WHY = {
  moved: "something was committed, or another branch was checked out, meanwhile. Look at the changes again.",
  crossed: "something else was committed at the same moment. Both commits are there; look at the last ones in a terminal.",
  locked: "Git is busy in this repository. Try again in a moment. If that does not help, a program may have left the file `index.lock` in the Git folder.",
  links: "this disk can't link files, which a safe undo needs. Use Git in a terminal.",
  together: "a file and a folder of the same name replace each other. Tick both sides, or commit everything.",
  hidden: "the file holds something git does not show, like other line endings, so taking it back could lose it.",
  gone: "the copy it was kept in is not there any more.",
  failed: "the file could not be written.", busy: "a merge or rebase is not finished. Finish it in a terminal first.", conflict: "there are conflicts to resolve first.",
  nothing: "there is nothing to commit in these files.", changed: "the file changed after you read it.", staged: "the file is staged. Unstage it first.", kind: "a link, a folder or another repository can't be undone here.",
};
const why = (r) => {
  if (r.code?.startsWith("partly ")) return `${bare(r.code.slice(7))} has a staged version that is not the one on screen. Stage or unstage all of it first.`;
  if (r.code?.startsWith("kept ")) return `an agent wrote the file at the same moment. Its version is in place; the one you saw is saved in ${r.code.slice(5)}.`;
  if (r.code?.startsWith("saved ")) return `the file could not be put in its place. The one you saw is saved in ${r.code.slice(6)}.`;
  return WHY[r.code] ?? (r.error || "git did not answer.");
};

export class Repo {
  // `place()` gives { cwd, on }; `changed(cx)` runs when there is something new to draw. `seen(on, root)`
  // gives the last look (see review.js) and `about(on, root)` the comments; `idle()` is true
  // while nobody can see this. `trees` says which worktree `place()` is (worktrees.js).
  constructor(place, changed, { seen = () => null, about = () => [], idle = () => false, trees = null } = {}) {
    this.trees = trees;
    this.place = place; this.changed = changed; this.seen = seen; this.about = about; this.idle = idle;
    this.at = null; this.now = new Map(); this.texts = new Map(); this.moves = new Map();
    // What is compared: "uncommitted", "new" (since the last look) or "branch"; `want` when a person chose it.
    this.want = null; this.view = "uncommitted"; this.opening = {};
    this.base = null; this.counts = { uncommitted: 0, new: 0, branch: 0 }; this.touched = { now: new Set(), branch: new Set() };
    // Why nothing newer than what is on screen can be read just now.
    this.waiting = null; this.listed = new Set();
    this.files = []; this.root = null; this.on = null; this.error = null; this.limited = false; this.conflicts = false;
    this.loading = false; this.busy = false; this.cache = new Map();
  }

  start(cx) {
    this.refresh(cx);
    cx.timer.every(500, cx => this.refreshIfDue(cx));
  }

  key() { return JSON.stringify([this.place(), this.want]); }

  // The page was opened, or a person chose what to compare.
  open(cx) { this.want = null; this.opening = {}; this.trees?.open(); this.refresh(cx, true); }
  choose(view, cx) { this.want = view; this.refresh(cx, true); }

  // Called while drawing: follows the folder in front.
  follow(cx) {
    if (this.key() !== this.context?.key) this.refresh(cx);
    else this.refreshIfDue(cx);
  }

  refreshIfDue(cx) {
    const active = window()?.active !== false, context = this.context;
    const refocused = active && this.windowActive === false;
    this.windowActive = active;
    if (!context) return;
    if (refocused && (context.dirtyAt || !context.watch)) context.catchUp = true;
    if (!active || this.idle()) return;
    // Also while a commit runs: the page can be opened then.
    this.trees?.look(cx);
    if (this.busy) return;
    // Files may have chosen another worktree: both show the same.
    if (this.trees && this.key() !== context.key) { this.refresh(cx); this.changed(cx); return; }
    if (this.loading) return;
    const now = Date.now();
    if (context.catchUp || (context.dirtyAt && now >= context.watchAt) || now >= context.pollAt) this.refresh(cx);
  }

  watch(root, context, cx) {
    if (context.on || context.watch?.root === root) return;
    context.watch?.pending?.cancel();
    const watch = { root };
    context.watch = watch;
    cx.spawn(async cx => {
      try {
        while (this.context === context && context.watch === watch) {
          watch.pending = watchFolder(root);
          const paths = await watch.pending;
          if (paths.length && context.watch === watch && this.current(context)) {
            context.dirtyAt = Date.now() + 1;
            this.refreshIfDue(cx);
          }
        }
      } catch {
        if (context.watch === watch) context.watch = null;
      }
    });
  }

  // Whether what is on screen was read from the folder that it is about now. Nothing is done to it else.
  get here() { return !this.trees?.waiting && this.context?.key === this.key() && this.context.root === this.root; }

  // One visit to a folder: results from an earlier visit to the same folder are stale too.
  current(context) {
    return this.context === context && this.key() === context.key;
  }

  refresh(cx, force = false) {
    const { cwd, on } = this.place(), next = this.key();
    const visiting = next !== this.context?.key;
    if (visiting) {
      this.context?.watch?.pending?.cancel();
      // Another folder of the same repository, most likely: what is on screen stays until git says otherwise.
      // Not a worktree inside its folder, which has files of its own.
      const tree = this.trees?.within(cwd), same = this.root && (on ?? null) === (this.on ?? null) && `${slashes(cwd)}/`.startsWith(`${slashes(this.root)}/`) && (!tree || slashes(tree) === slashes(this.root));
      this.context = { key: next, on, dirtyAt: 0, made: null }; this.waiting = null;
      if (!same) { this.root = null; this.at = null; this.files = []; this.cache = new Map(); this.error = null; this.limited = false; this.conflicts = false; this.base = null; this.rewritten = false; this.counts = { uncommitted: 0, new: 0, branch: 0 }; }
      this.loading = false;
    }
    // A load left behind in another folder (a slow git, a read that never ends) must not hold this one.
    const context = this.context;
    const now = Date.now();
    if (!cwd) {
      context.catchUp = false;
      context.dirtyAt = 0;
      context.pollAt = now + 10000;
      return;
    }
    if (this.loading || this.busy) { context.catchUp ||= force; return; }
    const opening = this.opening;
    if (force || (context.catchUp && !context.dirtyAt)) context.dirtyAt = now + 1;
    const request = {
      after: visiting ? now + 1 : context.dirtyAt || (context.lastStatus ?? -1) + 1,
      visiting,
      urgent: force || visiting || context.catchUp,
      allowInactive: force || visiting,
    };
    context.catchUp = false;
    context.pollAt = context.watchAt = now + 10000;
    this.loading = true;
    cx.spawn(async (cx) => {
      try {
        // It can be another worktree than the folder in front: then this ends, and the next one is about that.
        await this.trees?.ready(cx);
        if (!this.current(context)) return;
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on }), root = firstLine(top.stdout);
        if (!this.current(context)) return;
        this.trees?.found(cwd, top.code === 0 ? root : null);
        context.root = top.code === 0 ? root : null;
        if (top.code !== 0 || (this.root && this.root !== root)) { this.root = null; this.at = null; this.files = []; this.cache = new Map(); }
        if (top.code !== 0) { this.error = "Not a git repository"; return; }
        this.watch(root, context, cx);
        const scan = await repoStatus(root, on, request, cx, () => this.context === context);
        if (!scan || !this.current(context)) return;
        const { status, started, pollAt, watchAt } = scan;
        context.lastStatus = started;
        context.pollAt = pollAt;
        context.watchAt = watchAt;
        // A failed scan still answers the edit that asked for it: retrying at once would spin.
        if (context.dirtyAt <= started) context.dirtyAt = 0;
        if (scan.error) throw scan.error;
        if (status.code !== 0) throw new Error(status.stderr);
        if (request.urgent && request.after > started) context.catchUp = true;
        const current = () => this.current(context), found = await this.compare(root, on, current);
        if (!found || !current()) return;
        const loaded = await this.load(root, on, found, cx, current);
        if (!loaded || !current()) return;
        for (const file of loaded) file.scope = found.view;
        const { view, counts, base, touched, listed, rewritten, at } = found;
        Object.assign(this, { root, on, files: loaded, limited: found.entries.length > FILES, error: null, waiting: null, view, counts, base, touched, listed, rewritten, at });
        await this.readCommented(root, on, current);
        if (!current()) return;
        // Comments on a file git does not take in now are not over.
        for (const [path, { id }] of this.now) if (id === null) touched.now.add(path);
        if (this.want && this.want !== view) { this.want = null; context.key = this.key(); }
        if (this.opening === opening) this.opening = null;
        // Of every file: a commit takes the ones that are not listed too.
        this.conflicts = found.conflicts.size > 0;
      } catch (e) { if (this.current(context)) { this.error = String(e); this.trees?.look(cx, true); } } // The worktree may be gone.
      finally {
        if (this.context === context) this.loading = false;
        if (context.soon) { context.dirtyAt = Date.now() + 1; context.watchAt = Date.now() + context.soon; context.soon = 0; }
        this.changed(cx);
      }
    });
  }

  // Takes a snapshot, and says what there is to review and which of it to show.
  async compare(root, on, current) {
    // The files with comments are asked about by name, as many as a command line surely takes.
    const seen = this.seen(on, root), commented = [...new Set(this.about(on, root).map((c) => c.path))], asked = commented.slice(0, IDS), r = await script("snap", [seen?.tree ?? "", ...asked], { root, on });
    if (!current()) return null;
    // An agent's git was at work all the time: what is on screen stays, and the next look is soon.
    if (r.code === "moved" || r.code === "locked") {
      this.context.soon = r.code === "moved" ? 700 : 3000; this.error = null;
      this.waiting = r.code === "moved" ? "Git is at work here. Looking again…" : "Git is busy here. Looking again… If this stays, a program may have left the file `index.lock` in the Git folder.";
      return null;
    }
    if (!r.ok) throw new Error(r.error || "git did not answer");
    if (!r.out.endsWith("=\n.\n") && !/\n\.\n$/.test(r.out)) throw new Error("There are too many changes to list");
    const parts = r.out.split(/^=\n/m), [head, tree, commit, name, empty, last, branch, staged] = parts[0].split("\n"), list = (part) => part.split("\n").filter((l) => l.startsWith(":")).map(entry), names = (part) => part.split("\n").filter((l) => l.startsWith("~")).map((l) => bare(l.slice(1))), bits = (part) => part.split("\n").filter(Boolean).map((b) => b === "1");
    // Of the same moment as the snapshot. What was asked for before may be over by now.
    const conflicts = new Set(names(parts[4])), now = list(parts[1]), listed = new Set(now.map((e) => e.path));
    // Git names these too, but has no text for them: repositories inside this one, huge files, and what can't be read.
    const note = (path, letter, note) => ({ path, letter, hash: "", note: conflicts.has(path) ? "Conflict without a text diff" : note });
    const rest = [...list(parts[5]).map((e) => note(e.path, "M", e.om === "160000" ? "Another repository" : UNREADABLE)), ...names(parts[5]).filter((path) => !this.trees?.holds(`${root}/${path}`)).map((path) => note(path, "A", path.endsWith("/") ? "Another repository" : UNREADABLE)), ...[...conflicts].map((path) => note(path, "M")), ...names(parts[6]).map((path) => note(path, "M", "Staged, but the file itself is not like that any more"))]
      .filter((e, i, all) => !listed.has(e.path) && all.findIndex((o) => o.path === e.path) === i);
    // A file that is only left out of the snapshot now (it grew, or is ignored) was not deleted.
    const only = seen?.paths && new Set(seen.paths), unread = new Map(rest.map((e) => [e.path, e])), there = bits(parts[7]), looked = last ? list(parts[2]) : [];
    const left = new Set(looked.filter((e) => e.letter === "D").filter((_, i) => there[i]).map((e) => e.path)), fresh = looked.filter((e) => !only || only.has(e.path)).map((e) => left.has(e.path) ? unread.get(e.path) : e).filter(Boolean), all = commit ? list(parts[3]) : [];
    // Those nobody asked about may be there.
    const about = bits(parts[8]), kept = new Set(commented.filter((_, i) => i >= asked.length || about[i]));
    const lists = { uncommitted: [...now, ...rest], new: fresh, branch: commit ? [...all.filter((e) => unread.get(e.path)?.note !== UNREADABLE), ...rest.filter((e) => e.note === UNREADABLE || !all.some((o) => o.path === e.path))] : [] };
    for (const e of Object.values(lists).flat()) e.conflict = conflicts.has(e.path);
    const counts = { uncommitted: lists.uncommitted.length, new: fresh.length, branch: lists.branch.length };
    // Back with an agent's answer: that comes first. Work it committed is on the branch.
    let view = this.want ?? (this.opening ? null : this.view);
    if (!view || !counts[view]) view = seen?.given && counts.new ? "new" : counts.uncommitted || !counts.branch ? "uncommitted" : "branch";
    const from = view === "new" ? last : view === "branch" ? commit : head || empty;
    const rewritten = view === "new" && Boolean(seen?.head) && seen.head !== head && (await exec("git", ["merge-base", "--is-ancestor", seen.head, "HEAD"], { cwd: root, on })).code !== 0;
    const paths = (l) => new Set(l.map((e) => e.path));
    return { view, counts, rewritten, entries: lists[view], base: commit ? { commit, name } : null, at: { root, on, head, branch, tree, staged, from, left: rest.filter((e) => e.note === UNREADABLE || e.note === "Another repository").length, kept }, conflicts, touched: { now: new Set([...paths(lists.uncommitted), ...paths(fresh)]), branch: paths(lists.branch) }, listed: paths(lists[view]) };
  }

  // Every file's diff between two snapshots. A file whose both sides are the same keeps its object, with its
  // colors and opened code.
  async load(root, on, { entries: all, at }, cx, current) {
    const entries = all.slice(0, FILES), cache = new Map(), git = (args) => exec("git", ["--literal-pathspecs", ...args], { cwd: root, on });
    let turn = Date.now();
    const breathe = async () => { if (Date.now() - turn > 8) { await cx.sleep(1); turn = Date.now(); } };
    const facts = (file, e) => Object.assign(file, { path: e.path, hash: e.hash, id: e.id, old: e.old, entry: e, conflict: e.conflict, status: e.conflict ? "U" : e.letter === "A" || e.letter === "D" ? e.letter : "M", fresh: e.letter === "A", gone: e.letter === "D" });
    const keep = async (e, make) => {
      const old = this.cache.get(e.path), file = make();
      if (old?.file.opened && e.id) { file.opened = old.file.opened; file.full = await this.read(root, on, e.nid); }
      cache.set(e.path, { source: `${e.hash} ${e.note ?? ""}`, file: facts(file, e) });
      await breathe();
    };
    const missing = [];
    for (const e of entries) {
      const old = this.cache.get(e.path);
      if (old?.source === `${e.hash} ${e.note ?? ""}`) { facts(old.file, e); cache.set(e.path, old); }
      else if (e.note) await keep(e, () => ({ ...newFile(e.path, ""), note: e.note }));
      else missing.push(e);
    }
    const read = async (some) => {
      const wanted = new Map(some.map((e) => [e.path, e])), r = await git(["diff-tree", "-r", "-p", ...DIFF, at.from, at.tree, "--", ...some.length === 1 || some.length < missing.length ? some.map((e) => e.path) : []]);
      if (r.code !== 0 || cutOff(r.stdout)) throw new Error(r.stderr || "too large");
      const chunks = new Map();
      for (const chunk of splitDiff(r.stdout)) { const path = chunkPath(chunk); if (wanted.has(path)) chunks.set(path, [...chunks.get(path) ?? [], chunk]); }
      for (const [path, own] of chunks) await keep(wanted.get(path), () => own.map(parseFile).reduce(replaced));
    };
    if (missing.length) {
      try { await read(missing); }
      catch {
        // Too much for one answer (or one file git cannot read): ask for each file alone.
        for (const some of batches(missing, READS)) {
          if (!current()) return null;
          await Promise.all(some.map((e) => read([e]).catch(() => {})));
        }
      }
    }
    if (!current()) return null;
    for (const e of missing) if (!cache.has(e.path)) await keep(e, () => ({ ...newFile(e.path, ""), note: UNREADABLE }));
    this.cache = cache;
    return entries.map((e) => cache.get(e.path).file).sort((a, b) => order(a.path, b.path));
  }

  // What the files with comments hold in this snapshot: Map(path -> { id, lines, moves }). `lines` is null when
  // there is no text, `id` when the file is there but git did not take it in, and `moves` says what changed since each content a comment was written or given on.
  async readCommented(root, on, current) {
    const all = this.about(on, root), paths = [...new Set(all.map((c) => c.path))], now = new Map(paths.map((path) => [path, { id: this.at.kept.has(path) ? null : "", lines: null, moves: new Map() }])), texts = new Map(), moves = new Map();
    for (const some of batches(paths, IDS)) {
      const r = await exec("git", ["--literal-pathspecs", "-c", "core.quotePath=true", "ls-tree", this.at.tree, "--", ...some], { cwd: root, on });
      if (r.code !== 0) return;
      for (const l of r.stdout.split("\n")) {
        const [, mode, kind, id, name] = /^(\d+) (\w+) (\w+)\t(.+)$/.exec(l) ?? [];
        if (kind === "commit" && now.has(bare(name))) now.get(bare(name)).id = `${mode},${id}`;
        if (kind !== "blob" || !now.has(bare(name))) continue;
        texts.set(id, this.texts.get(id) ?? await this.read(root, on, id) ?? null);
        Object.assign(now.get(bare(name)), { id: `${mode},${id}`, lines: texts.get(id) });
      }
    }
    for (const { path, spot } of all) {
      const is = now.get(path);
      if (!spot?.id || !is.id || is.moves.has(spot.id)) continue;
      // Another repository's commit is one line.
      if (/^160000,/.test(spot.id) || /^160000,/.test(is.id)) { is.moves.set(spot.id, spot.id === is.id ? [] : [[1, 1, 1, 1]]); continue; }
      const pair = [spot.id, is.id].map((id) => id.split(",")[1]), key = pair.join("..");
      if (!moves.has(key)) moves.set(key, this.moves.get(key) ?? await this.between(root, on, ...pair));
      is.moves.set(spot.id, moves.get(key));
    }
    if (current()) { this.now = now; this.texts = texts; this.moves = moves; }
  }

  // Which lines differ between two contents: [start, count, start, count] of each change, or null when git can't say.
  async between(root, on, a, b) {
    if (a === b) return [];
    const r = await exec("git", ["diff", ...DIFF.filter((o) => o !== "-U3"), "-U0", a, b], { cwd: root, on }).catch(() => null);
    if (!r || r.code !== 0 || cutOff(r.stdout)) return null;
    const hunks = [...r.stdout.matchAll(/^@@ -(\d+)(?:,(\d+))? \+(\d+)(?:,(\d+))? @@/gm)].map(([, a, b = 1, c, d = 1]) => [a, b, c, d].map(Number));
    return hunks.length ? hunks : null; // A binary file has none, though it differs.
  }

  // The lines of a content git has.
  async read(root, on, id) {
    const r = await exec("git", ["cat-file", "blob", id], { cwd: root, on }).catch(() => null);
    return !r || r.code !== 0 || cutOff(r.stdout) || r.stdout.includes("\0") ? undefined : shownLines(r.stdout);
  }

  // Shows the unchanged lines `from` to `to` of a file. False when they can't be.
  async openGap(file, from, to) {
    file.full ??= file.entry?.nid && await this.read(this.root, this.on, file.entry.nid);
    if (!file.full) return false;
    (file.opened ??= []).push([from, to ?? Infinity]);
    return true;
  }

  // The last look with one file as it is on screen now: ticked, and so no longer new. One after the other,
  // because each starts from the one before.
  look(file, seen, now) {
    const { at } = this, { path, entry: e } = file;
    if (!at || !this.here || !e || !file.hash) return Promise.resolve(null);
    const next = (this.looking ?? Promise.resolve()).then(async () => {
      for (;;) {
        const before = seen();
        // Git may have thrown a very old look away.
        const r = before && await script("set", [before.tree, path, e.nm, e.nid], at), after = seen();
        if (before?.tree !== after?.tree || before?.at !== after?.at) {
          // Comments were given while git worked, on what was on screen then: a newer look at this file too.
          if (after?.given && after.at !== before?.at) return null;
          continue;
        }
        if (r?.code === "together") return { error: `${path} replaces a folder or a file of the same name, so it can't be put aside alone. It stays new until you next give comments.` };
        // Everything new is newer than the first look it is made of.
        return r?.ok ? { ...before, tree: r.out.trim(), ...before.paths && { paths: [...new Set([...before.paths, path])] } } : { at: now, head: at.head, given: false, tree: at.tree, paths: [path] };
      }
    });
    this.looking = next.catch(() => {});
    return next;
  }

  // Commits what is on screen: everything, or only the files named. `at` is the snapshot that was on screen.
  // Gives { error } or { note } or {}; null when it can't run now.
  async commit(message, cx, paths = null, at = this.at) {
    if (!message || !at || this.busy || this.loading || this.conflicts) return null;
    if (!this.here) return { error: "Nothing was committed: this shows another folder by now. Look at its changes first." };
    if (paths && paths.join(" ").length > 20000) return { error: "Commit failed: these are too many files to name one by one. Tick all of them, or none, to commit everything." };
    this.busy = true;
    try {
      const r = await script("commit", [at.head, at.branch, at.tree, at.staged, paths ? "some" : "all", message, ...paths ?? []], { ...at, timeout: 600000 }); // Its hooks may run tests.
      if (!r.ok) return { error: `Commit failed: ${why(r)}` };
      const notes = [
        /^hook$/m.test(r.out) && "A hook of this repository changed what went in.",
        /^branch /m.test(r.out) && `It went to ${/^branch (.*)$/m.exec(r.out)[1]}, which was checked out meanwhile.`,
        /^index$/m.test(r.out) && "Git's list of staged files could not follow. Look at `git status` in a terminal before the next commit.",
        !paths && at.left > 0 && `${at.left === 1 ? "1 file" : `${at.left} files`} git could not take in: still uncommitted.`,
      ].filter(Boolean);
      return notes.length ? { note: ["Committed.", ...notes].join(" ") } : {};
    } catch (e) { return { error: `The commit did not finish: ${e.message ?? e}. It may still go on; look at \`git log\` in a terminal before you try again.` }; }
    finally { this.busy = false; this.refresh(cx, true); }
  }

  // Takes a file's change back, or only the change `line` is part of. Gives { undone } to put it back with, or { error }.
  async undo(file, line, cx, at = this.at) {
    if (!at || this.busy || this.view === "branch" || !file.entry) return { error: "Nothing was undone. Try again in a moment." };
    if (!this.here || at.root !== this.root) return { error: "Nothing was undone: this shows another folder by now. Look at its changes first." };
    const patch = line ? patchOf(file, line) : "", { om, oid, nm, nid } = file.entry;
    if (patch === null || patch.length > 20000) return { error: "Nothing was undone: this change can't be taken out by itself. Undo the file's changes instead." };
    this.busy = true;
    try {
      const r = await script("undo", [at.head, at.branch, at.tree, file.path, om, oid, nm, nid, patch, `${Date.now().toString(36)}${Math.random().toString(36).slice(2, 7)}-${file.path.split("/").pop().replace(/[^\w.-]/g, "_").slice(0, 40)}`], at);
      return r.ok ? { undone: { folder: firstLine(r.out), path: file.path, had: nm !== NONE, left: Boolean(patch) || om !== NONE, root: at.root, on: at.on } } : { error: `Nothing was undone: ${why(r)}` };
    } catch (e) { return { error: `Nothing was undone: ${e.message ?? e}` }; }
    finally { this.busy = false; this.refresh(cx, true); }
  }

  // Puts back what `undo` took. Gives an error text, or null.
  async redo({ folder, path, had, left, root, on }, cx) {
    const r = await script("redo", [folder, path, had ? "1" : "", left ? "1" : ""], { root, on }).catch((e) => ({ ok: false, error: String(e) }));
    this.refresh(cx, true);
    return r.ok ? null : r.code === "gone" || r.code === "locked" ? `It can't be put back: ${why(r)}` : `It can't be put back, because the file changed since. What it was is saved in ${folder}.`;
  }
}
