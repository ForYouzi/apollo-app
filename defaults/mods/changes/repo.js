// The changed files of one repository, kept up to date. No drawing here.
import { spaces, panes, focused, exec, readTextFile, watchFolder, window } from "herdr";
import { chunkPath, newFile, order, parseFile, replaced, splitDiff, tidy } from "./diff.js";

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
const DIFF = ["--no-ext-diff", "--no-textconv", "--no-color", "--no-renames", "--no-relative", "--submodule=short", "--src-prefix=a/", "--dst-prefix=b/", "-U3"];
const FILES = 1000, READS = 8, IDS = 100;
// The app keeps the first 8 MiB a command answers and does not say that it cut the rest.
const ANSWER = 8 * 1024 * 1024 - 4;
const cutOff = (text) => text.length > ANSWER / 3 && text.length + (text.match(/[\u0080-\u07ff\ud800-\udfff]/g)?.length ?? 0) + 2 * (text.match(/[\u0800-\ud7ff\ue000-\uffff]/g)?.length ?? 0) >= ANSWER;
const UNREADABLE = "Too large or unreadable to show";
const isConflict = (xy) => xy.includes("U") || xy === "AA" || xy === "DD";
const slashes = (path) => String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
const shownLines = (text) => (text.endsWith("\n") ? text.slice(0, -1) : text).split("\n").map((l) => tidy(l.endsWith("\r") ? l.slice(0, -1) : l));

export class Repo {
  // `place()` gives { cwd, on }; `changed(cx)` runs when there is something new to draw.
  constructor(place, changed) {
    this.place = place; this.changed = changed;
    this.files = []; this.root = null; this.on = null; this.error = null; this.limited = false; this.conflicts = false;
    this.loading = false; this.busy = false; this.cache = new Map();
  }

  start(cx) {
    this.refresh(cx);
    cx.timer.every(500, cx => this.refreshIfDue(cx));
  }

  key() { return JSON.stringify(this.place()); }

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
    if (!active || this.loading || this.busy) return;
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
    if (this.loading || this.busy) return;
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
        const loaded = await this.load(root, on, entries.slice(0, FILES), git, cx, () => this.current(context));
        if (!loaded || !this.current(context)) return;
        this.root = root; this.on = on; this.files = loaded; this.limited = entries.length > FILES; this.error = null;
        // Of every file: a commit takes the ones that are not listed too.
        this.conflicts = entries.some((e) => isConflict(e.xy));
      } catch (e) { if (this.current(context)) this.error = String(e); }
      finally {
        if (this.context === context) this.loading = false;
        this.changed(cx);
      }
    });
  }

  // Every file's diff. A file whose diff is the same keeps its object, with its colors and opened code.
  async load(root, on, entries, git, cx, current) {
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
    const note = (path, text, source = text) => keep(path, source, () => ({ ...newFile(path, ""), fresh: false, hash: source, note: text }));

    const tracked = entries.filter((e) => e.xy !== "??"), hasHead = tracked.length > 0 && (await git(["rev-parse", "--verify", "-q", "HEAD"])).code === 0;
    if (!current()) return null;
    if (hasHead) {
      const diff = async (paths) => {
        const r = await git(["diff", "HEAD", ...DIFF, ...paths]);
        if (r.code !== 0 || cutOff(r.stdout)) throw new Error(r.stderr || "too large");
        const chunks = new Map();
        for (const chunk of splitDiff(r.stdout)) { const path = chunkPath(chunk); chunks.set(path, [...chunks.get(path) ?? [], chunk]); }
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
    const fresh = entries.filter((e) => e.xy === "??" || (!hasHead && !e.xy.includes("D"))).map((e) => e.path), ids = new Map();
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
        else await keep(path, id ?? `${removed?.hash ?? ""} ${text}`, () => removed ? replaced(removed, newFile(path, text)) : newFile(path, text));
      }));
    }
    if (!current()) return null;

    const states = new Map();
    for (const { xy, path } of entries) states.set(path, states.has(path) ? " M" : xy);
    for (const [path, xy] of states) {
      const conflict = isConflict(xy);
      if (!found.has(path)) await note(path, conflict ? "Conflict without a text diff" : "No text diff");
      const file = found.get(path);
      file.conflict = conflict;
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

  // Everything, as `git add -A` and commit. Gives an error text, or null.
  async commit(message, cx) {
    if (!message || !this.root || this.busy || this.loading || this.conflicts || this.context?.key !== this.key()) return "";
    const root = this.root, on = this.on;
    this.busy = true;
    try {
      for (const args of [["add", "-A"], ["commit", "-m", message]]) {
        const r = await exec("git", args, { cwd: root, on });
        if (r.code !== 0) throw new Error((r.stderr || r.stdout).trim());
      }
      return null;
    } catch (e) { return `Commit failed: ${e.message ?? e}`; }
    finally { this.busy = false; this.refresh(cx, true); }
  }
}
