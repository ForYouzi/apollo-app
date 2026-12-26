// The changed files of one repository, kept up to date. No drawing here.
import { spaces, panes, focused, exec, readTextFile, watchFolder, window, writeTextFile } from "herdr";
import { chunkPath, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy } from "./diff.js";

// The panels share data in one VM, but their host tasks belong to separate copies.
const scans = globalThis[Symbol.for("herdr.repoStatus.v2")] ??= new Map();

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

// Reads write nothing under .git (no index refresh or lock, no fsmonitor cookie):
// the folder watch would see it, and every refresh would start the next one.
const READ = ["--no-optional-locks", "-c", "core.fsmonitor=false", "-c", "diff.autoRefreshIndex=false"];
// The person's git settings must not change the text we read.
const DIFF = ["--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--no-relative", "--full-index", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/", "-U3"];
const FILES = 1000, READS = 8, IDS = 100;
// The app keeps the first 8 MiB a command answers and does not say that it cut the rest.
const ANSWER = 8 * 1024 * 1024 - 4;
const cutOff = (text) => text.length > ANSWER / 3 && text.length + (text.match(/[\u0080-\u07ff\ud800-\udfff]/g)?.length ?? 0) + 2 * (text.match(/[\u0800-\ud7ff\ue000-\uffff]/g)?.length ?? 0) >= ANSWER;
const UNREADABLE = "Too large or unreadable to show";
// Branches a person's work usually starts from, the likeliest first.
const STARTS = ["origin/HEAD", "origin/main", "origin/master", "main", "master"];
const literal = (paths) => paths.map((path) => `:(literal)${path}`);
const batches = (all, size) => Array.from({ length: Math.ceil(all.length / size) }, (_, i) => all.slice(i * size, (i + 1) * size));
// `git diff --name-status -z`: Map(path -> letter).
const names = (text) => { const all = text.split("\0"), out = new Map(); for (let i = 0; i + 1 < all.length; i += 2) out.set(all[i + 1], all[i][0]); return out; };
const isConflict = (xy) => xy.includes("U") || xy === "AA" || xy === "DD";
const slashes = (path) => String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
const shownLines = (text) => (text.endsWith("\n") ? text.slice(0, -1) : text).split("\n").map((l) => tidy(l.endsWith("\r") ? l.slice(0, -1) : l));

export class Repo {
  // `place()` gives { cwd, on }; `changed(cx)` runs when there is something new to draw. `seen(on, root)`
  // gives what was in the files at the last look (see review.js); `idle()` is true while nobody can see this.
  constructor(place, changed, { seen = () => null, idle = () => false } = {}) {
    this.place = place; this.changed = changed; this.seen = seen; this.idle = idle;
    // What is compared: "uncommitted", "new" (since the last look) or "branch"; `want` when a person chose it.
    this.want = null; this.view = "uncommitted"; this.opening = {};
    this.head = null; this.base = null; this.counts = { uncommitted: 0, new: 0, branch: 0 }; this.touched = { now: new Set(), branch: new Set() };
    this.files = []; this.root = null; this.on = null; this.error = null; this.limited = false; this.conflicts = false;
    this.loading = false; this.busy = false; this.cache = new Map();
  }

  start(cx) {
    this.refresh(cx);
    cx.timer.every(500, cx => this.refreshIfDue(cx));
  }

  key() { return JSON.stringify([this.place(), this.want]); }

  // The page was opened, or a person chose what to compare.
  open(cx) { this.want = null; this.opening = {}; this.refresh(cx, true); }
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
    if (!active || this.loading || this.busy || this.idle()) return;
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
      const same = this.root && (on ?? null) === (this.on ?? null) && `${slashes(cwd)}/`.startsWith(`${slashes(this.root)}/`);
      this.context = { key: next, on, dirtyAt: 0 };
      if (!same) { this.root = null; this.files = []; this.cache = new Map(); this.error = null; this.limited = false; this.conflicts = false; }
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
        const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on });
        if (!this.current(context)) return;
        if (top.code === 0 && this.root && this.root !== top.stdout.trim()) { this.root = null; this.files = []; this.cache = new Map(); }
        if (top.code !== 0) { this.root = null; this.files = []; this.error = "Not a git repository"; return; }
        const root = top.stdout.trim(), git = (args) => exec("git", [...READ, ...args], { cwd: root, on });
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
        const entries = status.stdout.split("\0").filter(Boolean).map((entry) => ({ xy: entry.slice(0, 2), path: entry.slice(3) }));
        const staging = new Map(entries.map((e) => [e.path, e.xy])), current = () => this.current(context), found = await this.compare(root, on, entries, git, current);
        if (!found || !current()) return;
        const loaded = await this.load(root, on, found.entries.slice(0, FILES), git, cx, current, found.from, staging);
        if (!loaded || !current()) return;
        for (const file of loaded) file.scope = found.view;
        Object.assign(this, { root, on, files: loaded, limited: found.entries.length > FILES, error: null }, found.facts);
        if (this.opening === opening) this.opening = null;
        // Of every file: a commit takes the ones that are not listed too.
        this.conflicts = entries.some((e) => isConflict(e.xy));
      } catch (e) { if (this.current(context)) this.error = String(e); }
      finally {
        if (this.context === context) this.loading = false;
        this.changed(cx);
      }
    });
  }

  // What there is to review, and which of it to show: { view, entries, from, facts }.
  async compare(root, on, entries, git, current) {
    const ask = async (...args) => { const r = await git(args); return r.code === 0 ? r.stdout.trim() : null; };
    const head = await ask("rev-parse", "--verify", "-q", "HEAD"), untracked = entries.filter((e) => e.xy === "??").map((e) => e.path);
    let base = null;
    if (head && this.based?.head === head && this.based.root === root && Date.now() - this.based.at < 60000) base = this.based.base;
    else if (head) {
      for (const name of STARTS) {
        const at = await ask("merge-base", "HEAD", name);
        if (!at) continue;
        if (at !== head) base = { commit: at, name: name === "origin/HEAD" ? await ask("rev-parse", "--abbrev-ref", name) ?? name : name };
        break;
      }
      this.based = { head, root, at: Date.now(), base };
    }
    if (!current()) return null;
    const since = async (commit) => { const r = await git(["diff", "--name-status", "-z", "--no-renames", commit, "--"]); return r.code === 0 && !cutOff(r.stdout) ? names(r.stdout) : null; };
    const listed = (map) => [...map].map(([path, letter]) => ({ path, xy: letter === "D" || letter === "A" ? `${letter} ` : "M " })).concat(untracked.filter((path) => !map.has(path)).map((path) => ({ path, xy: "??" })));
    const conflicts = new Set(entries.filter((e) => isConflict(e.xy)).map((e) => e.path)), mark = (list) => list.map((e) => conflicts.has(e.path) ? { ...e, xy: "UU" } : e);
    const branch = base ? await since(base.commit) : null, now = new Set(entries.map((e) => e.path));
    const fresh = await this.sinceLook(this.seen(on, root), { git, since, untracked, head });
    if (!current()) return null;
    const lists = { uncommitted: entries, new: mark(fresh?.entries ?? []), branch: branch ? mark(listed(branch)) : [] };
    const counts = { uncommitted: now.size, new: lists.new.length, branch: lists.branch.length };
    // Back with an agent's answer: that comes first. Work it committed is on the branch.
    let view = this.want ?? (this.opening ? null : this.view);
    if (!view || (!this.want && !counts[view])) view = fresh?.given && counts.new ? "new" : counts.uncommitted || !counts.branch ? "uncommitted" : "branch";
    return { view, entries: lists[view], from: view === "branch" && base ? base.commit : view === "new" ? fresh?.head ?? head : head, facts: { view, head, base, counts, rewritten: Boolean(fresh?.rewritten), touched: { now, branch: new Set(lists.branch.map((e) => e.path)) } } };
  }

  // The files that hold something else than at the last look: { entries, head, given, rewritten }, or null without one.
  async sinceLook(seen, { git, since, untracked, head }) {
    if (!seen || !head) return null;
    const changed = await since(seen.head), out = [];
    if (!changed) return null; // Its commit is gone: everything is there to read under the other views.
    const loose = new Set(untracked), gone = new Set([...changed].filter(([path, letter]) => letter === "D" && !loose.has(path)).map(([path]) => path)), known = Object.keys(seen.files);
    const ids = await this.ids(git, known.filter((path) => !gone.has(path)), loose);
    for (const path of known) {
      const was = seen.files[path], is = ids.get(path) ?? "";
      if (is === was) continue;
      if (is === "" && !changed.has(path)) continue; // New then, and gone again.
      out.push({ path, xy: is === "" ? "D " : loose.has(path) ? "??" : "M ", ...is !== "" && was !== "" && { from: was } });
    }
    const had = new Set(known);
    if (seen.given) for (const [path, letter] of [...changed, ...untracked.map((path) => [path, "?"])]) {
      if (had.has(path)) continue;
      had.add(path);
      out.push({ path, xy: loose.has(path) ? "??" : letter === "D" || letter === "A" ? `${letter} ` : "M " });
    }
    const rewritten = seen.head !== head && (await git(["merge-base", "--is-ancestor", seen.head, "HEAD"])).code !== 0;
    return { entries: out, head: seen.head, given: seen.given, rewritten };
  }

  // Git's ids for files on disk: Map(path -> id). A missing or unreadable one is left out.
  async ids(git, paths, loose, write = false) {
    const out = new Map();
    for (const plain of [true, false]) for (const some of batches(paths.filter((path) => loose.has(path) === plain), IDS)) {
      const hash = async (list) => { const r = await git(["hash-object", ...write ? ["-w"] : [], ...plain ? ["--no-filters"] : [], "--", ...list]), ids = r.stdout.split("\n").filter(Boolean); return r.code === 0 && ids.length === list.length ? ids : null; };
      const all = await hash(some);
      if (all) some.forEach((path, i) => out.set(path, all[i]));
      else for (const path of some) { const one = await hash([path]); if (one) out.set(path, one[0]); }
    }
    return out;
  }

  // Keeps what is in these files now in git's own storage, for the next look. Git clears it in time;
  // then the whole change shows again.
  async remember(files) {
    const kept = files.filter((f) => f.id && !f.binary && !f.note), root = this.root, on = this.on;
    if (kept.length) await this.ids((args) => exec("git", args, { cwd: root, on }), kept.map((f) => f.path), new Set(kept.filter((f) => f.loose).map((f) => f.path)), true).catch(() => {});
  }

  // Every file's diff against the commit `from`, or against its own `from`. A file whose diff is the
  // same keeps its object, with its colors and opened code.
  async load(root, on, entries, git, cx, current, from, status) {
    const cache = new Map(), found = new Map();
    let turn = Date.now();
    const breathe = async () => { if (Date.now() - turn > 8) { await cx.sleep(1); turn = Date.now(); } };
    const keep = async (path, source, make) => {
      const old = this.cache.get(path);
      let kept = old;
      if (old?.source !== source) {
        const file = make();
        if (old?.file.opened) { file.opened = old.file.opened; file.full = await this.read(root, on, path); }
        kept = { source, file };
        await breathe();
      }
      cache.set(path, kept);
      found.set(path, kept.file);
    };
    // Without an id nothing says when such a file changes, so it can't be ticked.
    const note = (path, text, id) => keep(path, `${text} ${id ?? ""}`, () => ({ ...newFile(path, "", id), fresh: false, ...!id && { hash: "" }, note: text }));

    // A file with a version of its own to compare with. When git no longer has that version, it is read like the rest.
    const own = new Set();
    for (const some of batches(entries.filter((e) => e.from), READS)) {
      if (!current()) return null;
      await Promise.all(some.map(async ({ path, from }) => {
        const r = await git(["diff", ...DIFF, from, path]);
        if (r.code !== 0 || cutOff(r.stdout)) return;
        const chunk = splitDiff(r.stdout)[0];
        if (!chunk) return;
        own.add(path);
        await keep(path, chunk, () => ({ ...parseFile(chunk), path, from }));
      }));
    }
    const rest = entries.filter((e) => !own.has(e.path));
    const tracked = rest.filter((e) => e.xy !== "??"), hasHead = tracked.length > 0 && Boolean(from);
    if (!current()) return null;
    if (hasHead) {
      const wanted = new Set(rest.map((e) => e.path));
      const diff = async (paths) => {
        const r = await git(["diff", from, ...DIFF, ...paths]);
        if (r.code !== 0 || cutOff(r.stdout)) throw new Error(r.stderr || "too large");
        const chunks = new Map();
        for (const chunk of splitDiff(r.stdout)) { const path = chunkPath(chunk); if (wanted.has(path)) chunks.set(path, [...chunks.get(path) ?? [], chunk]); }
        for (const [path, all] of chunks) await keep(path, all.join(""), () => all.map(parseFile).reduce(replaced));
      };
      try { await diff([]); }
      catch {
        // Too much for one answer (or one file git cannot read): ask for each file alone.
        for (const { path } of tracked) {
          if (!current()) return null;
          try { await diff(["--", `:(literal)${path}`]); } catch { await note(path, UNREADABLE); }
        }
      }
    }
    if (!current()) return null;

    // New files: their text, read again only when git's id for it changed.
    const fresh = rest.filter((e) => e.xy === "??" || (!hasHead && !e.xy.includes("D"))).map((e) => e.path), ids = new Map();
    for (const path of fresh.filter((p) => p.endsWith("/"))) await note(path, "Another repository");
    const texts = fresh.filter((p) => !p.endsWith("/"));
    for (let i = 0; i < texts.length; i += IDS) {
      const some = texts.slice(i, i + IDS), r = await git(["hash-object", "--no-filters", "--", ...some]);
      const out = r.stdout.split("\n").filter(Boolean);
      if (r.code === 0 && out.length === some.length) some.forEach((path, k) => ids.set(path, out[k]));
    }
    for (let i = 0; i < texts.length; i += READS) {
      if (!current()) return null;
      await Promise.all(texts.slice(i, i + READS).map(async (path) => {
        // Removed from git and written again: the removal was read above.
        const removed = found.get(path), id = removed ? undefined : ids.get(path);
        if (id && this.cache.get(path)?.source === id) { await keep(path, id); return; }
        const text = await readTextFile(`${root}/${path}`, { on }).catch(() => null);
        if (text === null) await note(path, UNREADABLE, id);
        else await keep(path, id ?? `${removed?.hash ?? ""} ${text}`, () => removed ? replaced(removed, newFile(path, text)) : id ? newFile(path, text, id) : { ...newFile(path, text), hash: "" });
      }));
    }
    if (!current()) return null;

    const states = new Map();
    for (const { xy, path } of entries) states.set(path, states.has(path) ? " M" : xy);
    const loose = new Set(entries.filter((e) => e.xy === "??").map((e) => e.path));
    for (const [path, xy] of states) {
      const conflict = isConflict(xy);
      if (!found.has(path)) await note(path, conflict ? "Conflict without a text diff" : "No text diff");
      const file = found.get(path);
      file.conflict = conflict;
      file.loose = loose.has(path);
      // Part of it is staged as something else than what is on disk, or all of it is staged.
      const now = status.get(path) ?? "  ";
      file.staged = now[0] !== " " && now[0] !== "?"; file.partly = file.staged && now[1] !== " ";
      file.status = conflict ? "U" : xy.includes("D") ? "D" : xy === "??" || xy.includes("A") ? "A" : "M";
    }
    if (!current()) return null;
    this.cache = cache;
    return [...states.keys()].map((path) => found.get(path)).sort((a, b) => order(a.path, b.path));
  }

  async read(root, on, path) {
    const text = await readTextFile(`${root}/${path}`, { on }).catch(() => null);
    return text === null || text.includes("\0") ? undefined : shownLines(text);
  }

  // Shows the unchanged lines `from` to `to` of a file, read from disk. False when they can't be.
  async openGap(file, from, to) {
    file.full ??= await this.read(this.root, this.on, file.path);
    if (!file.full) return false;
    (file.opened ??= []).push([from, to ?? Infinity]);
    return true;
  }

  // Which of these files no longer hold what is on screen.
  async moved(files) {
    const root = this.root, on = this.on, git = (args) => exec("git", [...READ, ...args], { cwd: root, on }), out = [];
    const loose = files.filter((f) => f.loose), ids = await this.ids(git, loose.map((f) => f.path), new Set(loose.map((f) => f.path)));
    for (const f of loose) if (ids.get(f.path) !== f.id) out.push(f);
    for (const f of files.filter((f) => f.from)) { const r = await git(["diff", ...DIFF, f.from, f.path]), chunk = splitDiff(r.stdout)[0]; if (r.code !== 0 || !chunk || parseFile(chunk).hash !== f.hash) out.push(f); }
    for (const some of batches(files.filter((f) => !f.loose && !f.from), IDS)) {
      const r = await git(["diff", this.head, ...DIFF, "--", ...literal(some.map((f) => f.path))]);
      if (r.code !== 0 || cutOff(r.stdout)) throw new Error(r.stderr.trim() || "the changes are too large to check");
      const now = new Map(splitDiff(r.stdout).map((chunk) => [chunkPath(chunk), parseFile(chunk).hash]));
      for (const f of some) if (now.get(f.path) !== f.hash) out.push(f);
    }
    return out;
  }

  // Commits. Everything as `git add -A` would, or only `files`, as they are on screen.
  // Gives an error text, "" when it can't run now, or null.
  async commit(message, cx, files = null) {
    if (!message || !this.root || this.busy || this.loading || this.conflicts || this.context?.key !== this.key()) return "";
    const root = this.root, on = this.on, git = async (args, options) => {
      const r = await exec("git", args, { cwd: root, on, ...options });
      if (r.code !== 0) throw new Error((r.stderr || r.stdout).trim());
      return r.stdout.trim();
    };
    const slow = { timeout: 600000 }; // Its hooks may run tests.
    this.busy = true;
    try {
      if (!files) { await git(["add", "-A"]); await git(["commit", "-m", message], slow); return null; }
      const paths = files.map((f) => f.path), partly = files.find((f) => f.partly);
      if (partly) throw new Error(`${partly.path} is only partly staged. Stage or unstage all of it first.`);
      if (paths.join(" ").length > 20000) throw new Error("too many files to name one by one. Commit everything instead.");
      const moved = await this.moved(files);
      if (moved.length) throw new Error(`${moved[0].path} changed after you read it.`);
      const now = await this.ids((args) => exec("git", args, { cwd: root, on }), files.filter((f) => f.status !== "D").map((f) => f.path), new Set());
      const loose = files.filter((f) => f.loose).map((f) => f.path);
      if (loose.length) await git(["add", "--", ...literal(loose)]);
      try { await git(["commit", "--only", "-m", message, "--", ...literal(paths)], slow); }
      catch (e) { if (loose.length) await exec("git", ["reset", "-q", "--", ...literal(loose)], { cwd: root, on }); throw e; }
      // An agent, or a hook, may have written in between. The commit is made; say so.
      const made = new Map((await git(["ls-tree", "-r", "-z", "HEAD", "--", ...paths])).split("\0").filter(Boolean).map((l) => [l.slice(l.indexOf("\t") + 1), l.split(/[ \t]/)[2]]));
      const other = files.find((f) => f.status === "D" ? made.has(f.path) : now.has(f.path) && made.get(f.path) !== now.get(f.path));
      return other ? { note: `Committed, but ${other.path} changed while committing. Look at it again.` } : null;
    } catch (e) { return `Commit failed: ${e.message ?? e}`; }
    finally { this.busy = false; this.refresh(cx, true); }
  }

  // Takes a file's change back, or only the change `line` is part of. Git refuses when the lines are not
  // what was on screen. Gives { patch } to put it back with, or { error }.
  async undo(file, line, cx) {
    if (!this.root || this.busy || this.view === "branch" || this.context?.key !== this.key()) return { error: "Try again in a moment." };
    const { root, on } = this, run = (args) => exec("git", args, { cwd: root, on });
    if (file.conflict) return { error: "Resolve the conflict first." };
    if (file.staged) return { error: `${file.path} is staged. Unstage it first.` };
    this.busy = true;
    try {
      if ((await this.moved([file])).length) return { error: `${file.path} changed after you read it.` };
      const where = await run(["rev-parse", "--git-path", `apollo-undo-${Date.now().toString(36)}.patch`]);
      if (where.code !== 0) throw new Error(where.stderr.trim());
      const at = where.stdout.trim(), patch = /^(\/|[a-z]:)/i.test(at) ? at : `${root}/${at}`, whole = ["--binary", ...DIFF.filter((o) => o !== "-U3"), `--output=${patch}`];
      if (line) {
        const text = on ? null : patchOf(file, line);
        if (!text) return { error: "This change can't be undone by itself. Undo the file's changes instead." };
        await writeTextFile(patch, text, null);
      } else {
        const r = await run(file.loose && !file.from ? ["diff", "--no-index", ...whole, "--", "/dev/null", file.path] : file.from ? ["diff", ...whole, file.from, file.path] : ["diff", this.head, ...whole, "--", ...literal([file.path])]);
        if (r.code > 1) throw new Error(r.stderr.trim());
      }
      const r = await run(["apply", "-R", "--whitespace=nowarn", patch]);
      return r.code === 0 ? { patch } : { error: `Nothing was undone: ${file.path} changed after you read it.` };
    } catch (e) { return { error: `Nothing was undone: ${e.message ?? e}` }; }
    finally { this.busy = false; this.refresh(cx, true); }
  }

  // Puts back what `undo` took. Gives an error text, or null.
  async redo(patch, cx) {
    const r = await exec("git", ["apply", "--whitespace=nowarn", patch], { cwd: this.root, on: this.on }).catch((e) => ({ code: 1, stderr: String(e) }));
    this.refresh(cx, true);
    return r.code === 0 ? null : `It can't be put back, because the file changed since. Its change is saved in ${patch}.`;
  }
}
