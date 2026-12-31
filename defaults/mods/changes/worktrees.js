// Which worktree of the repository in front Changes and Files show. An agent that works in one with `cd` in its
// own commands does not move the folder of its terminal, so the folder in front alone does not say it.
// Both mods have this file, the same (a test compares them), and share what is read and what is shown.
import { exec } from "apollo";

const all = globalThis[Symbol.for("apollo.worktrees.v1")] ??= { scans: new Map(), shown: new Map() };

// Git lists them, then says of each: changed files, commits of its own, when the last commit was, and its folder.
// A repository inside another one is no change of that. The base is the one of `SNAP` in git.js.
const TREES = `
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
git rev-parse --show-toplevel || exit 1
L=$(git worktree list --porcelain) || exit 1
printf '%s\\n=\\n' "$L"
printf '%s\\n' "$L" | sed -n 's/^worktree //p' | { n=0; while IFS= read -r p; do
  cd "$p" 2>/dev/null && H=$(git rev-parse -q --verify HEAD) || continue
  n=$((n + 1)) files=- own=0
  [ $n -gt 30 ] || files=$(git status --porcelain=v1 --no-renames --untracked-files=all | grep -vc '/"\\{0,1\\}$')
  for b in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master refs/heads/main refs/heads/master; do
    b=$(git merge-base "$H" "$b" 2>/dev/null) || continue
    own=$(git rev-list --count "$b..$H"); break
  done
  printf '%s %s %s %s\\n' "$files" "$own" "$(git log -1 --format=%ct)" "$p"
done; }
`;
const DAY = 86400, PAUSE = 10000, PATIENCE = 1500, IN_USE = 2000;

const slashes = (path) => {
  const p = String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
  return /^[a-z]:/i.test(p) ? p.toLowerCase() : p;
};
export const same = (a, b) => slashes(a) === slashes(b);
const at = (on, path) => JSON.stringify([on ?? null, slashes(path)]);

function readTrees(text) {
  const [head, told = ""] = text.replace(/\r/g, "").split(/^=\n/m), end = head.indexOf("\n"), facts = new Map();
  for (const line of told.split("\n")) {
    const [, files, own, time, path] = /^(\d+|-) (\d+) (\d+) (.+)$/.exec(line) ?? [];
    if (path) facts.set(path, { files: files === "-" ? null : Number(files), commits: Number(own), time: Number(time) });
  }
  const trees = head.slice(end + 1).split("\n\n").map((block) => {
    const field = (name) => block.split("\n").find((l) => l === name || l.startsWith(`${name} `))?.slice(name.length + 1);
    const path = field("worktree");
    // A folder that somebody deleted stays in Git's list for a while.
    if (!path || !facts.has(path)) return null;
    return { path, branch: field("branch")?.replace(/^refs\/heads\//, "") ?? null, head: field("HEAD")?.slice(0, 7) ?? "", ...facts.get(path) };
  }).filter(Boolean);
  return { root: head.slice(0, end), trees };
}

/** Whether there is anything to show, and whether somebody is at it: a merged branch keeps its commits, so old ones don't count. */
const hasChanges = (tree) => tree.files > 0 || tree.commits > 0;
const hasWork = (tree, now = Date.now()) => tree.files > 0 || tree.commits > 0 && now / 1000 - tree.time < DAY;

/** The folder in front if it has changes, else the only other worktree with work, else the folder in front. Who is in
 *  a worktree beside the main checkout went there, and stays. */
function choose(trees, root, now = Date.now()) {
  const [main] = trees, others = trees.filter((t) => t !== main && hasWork(t, now));
  return !main || !same(main.path, root) || hasChanges(main) || others.length !== 1 ? root : others[0].path;
}

export class Worktrees {
  // `front()` gives the folder in front as { cwd, on }; `changed(cx)` runs when there is something new to draw.
  constructor(front, changed = () => {}) { this.front = front; this.changed = changed; this.visit = null; this.opening = false; this.late = false; }

  get scan() { const { cwd, on } = this.front(); return cwd ? all.scans.get(at(on, cwd)) : undefined; }
  get shown() { const { scan } = this; return scan?.root ? all.shown.get(at(this.front().on, scan.root)) : undefined; }

  // The folder to show now. The one in front stays as it is, below its root too.
  place() {
    const front = this.front(), { scan, shown } = this;
    if (!shown) return front;
    shown.used = Date.now();
    return same(shown.path, scan.root) ? front : { ...front, cwd: shown.path };
  }

  /** Every worktree, the one that is shown marked; empty when there is only one. */
  get trees() {
    const trees = this.scan?.trees ?? [], path = this.shown?.path;
    return trees.length < 2 ? [] : trees.map((t) => ({ ...t, shown: same(t.path, path), front: same(t.path, this.scan.root), work: hasWork(t) }));
  }
  /** Whether this folder is one of them: inside another one Git lists it as a change of that. */
  holds(path) { return (this.scan?.trees ?? []).some((t) => same(t.path, path)); }
  /** The name of the worktree that was shown and is gone. */
  get gone() { return this.shown?.gone ?? null; }

  /** The person chose one: it stays until it has nothing to show, is gone, or the app starts again. */
  pick(path) { const { shown } = this; if (shown) Object.assign(shown, { path, picked: true, gone: null, branch: this.name(path) }); }

  name(path) { const tree = this.scan?.trees.find((t) => same(t.path, path)); return tree?.branch ?? path.split(/[\\/]/).pop(); }

  /** Changes was opened: what the person didn't choose is chosen again. */
  open() { this.opening = true; this.visit = null; }

  decide() {
    const { scan, shown } = this, { on } = this.front();
    if (!scan?.root) return;
    const tree = shown && scan.trees.find((t) => same(t.path, shown.path)), fresh = this.opening || shown && this.visit === null && Date.now() - shown.used > IN_USE;
    this.opening = false;
    if (tree && (shown.picked ? !fresh || hasChanges(tree) : !fresh)) return;
    // Something is on screen by now, which stays; and one that is gone gives way to nothing that somebody has to look for.
    const path = this.late || shown && !tree && !fresh ? scan.root : choose(scan.trees, scan.root);
    this.late = false;
    all.shown.set(at(on, scan.root), { path, picked: false, used: Date.now(), branch: this.name(path), gone: shown && !tree ? shown.branch : null });
  }

  // Before a folder is shown: waits for Git, but not for long.
  async ready(cx) {
    const { cwd, on } = this.front(), visit = cwd && at(on, cwd);
    if (!cwd || visit === this.visit) return;
    const until = Date.now() + PATIENCE, asked = this.opening;
    this.look(cx, asked);
    // The copy that asked can close meanwhile, and then nobody says that it is over.
    while (Date.now() < until && this.reading) await Promise.race([this.scan.over, cx.sleep(25)]);
    if (!this.same(visit)) return;
    this.late = Boolean(this.reading) && !this.shown;
    if (!this.reading) this.decide();
    this.visit = visit;
  }

  same(visit) { const { cwd, on } = this.front(); return Boolean(cwd) && at(on, cwd) === visit; }
  get reading() { const { scan } = this; return scan?.task && !scan.done && !scan.task.is_done(); }

  /** Reads them again when it is time, or at once. Only for who is on screen. */
  look(cx, now = false) {
    const { cwd, on } = this.front(), { shown } = this;
    if (shown) shown.used = Date.now();
    if (!cwd || this.reading || !now && Date.now() < (this.scan?.next ?? 0)) return;
    const key = at(on, cwd), before = all.scans.get(key), started = Date.now(), scan = { root: before?.root ?? null, trees: before?.trees ?? [], done: false };
    scan.over = new Promise((done) => { scan.end = done; });
    all.scans.set(key, scan);
    scan.task = cx.spawn(async (cx) => {
      try {
        const r = await exec("git", ["-c", "core.fsmonitor=false", "-c", `alias.apollo-trees=!f() {${TREES}\n}; f`, "apollo-trees"], { cwd, on });
        if (r.code === 0) Object.assign(scan, readTrees(r.stdout));
        else Object.assign(scan, { root: null, trees: [] });
      } catch {} // A machine that is away: what is known stays.
      const end = Date.now();
      scan.next = end + Math.max(PAUSE, Math.min(60000, 5 * (end - started)));
      scan.done = true;
      scan.end();
      // The root is a folder in front too.
      if (scan.root) all.scans.set(at(on, scan.root), scan);
      if (this.visit !== null && this.same(this.visit)) this.decide();
      this.changed(cx);
    });
  }
}
