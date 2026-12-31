// Which worktree of the repository in front Changes and Files show. An agent that works in one with `cd` in its
// own commands does not move the folder of its terminal, so the folder in front alone does not say it.
// Both mods have this file, the same (a test compares them), and share what is read and what is shown.
import { exec } from "apollo";

const all = globalThis[Symbol.for("apollo.worktrees.v1")] ??= { scans: new Map(), shown: new Map() };

// Git lists them, then says of each: changed files, commits of its own, when the last commit was, and its folder.
// A repository inside another one is no change of that, and a bare one is no checkout. Commits are its own when
// neither the main checkout nor a main branch has them.
const TREES = `
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
git rev-parse --show-toplevel || exit 1
L=$(git worktree list --porcelain) || exit 1
printf '%s\\n=\\n' "$L"
first() { printf '%s\\n' "$L" | sed -n "/^\$/q;s/^$1//p"; }
P=$(first 'worktree ') M=$(first 'HEAD ') mains=
for b in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master refs/heads/main refs/heads/master; do
  git rev-parse -q --verify "$b^{commit}" >/dev/null && mains="$mains $b"
done
printf '%s\\n' "$L" | sed -n 's/^worktree //p' | { n=0; while IFS= read -r p; do
  cd "$p" 2>/dev/null && [ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" = true ] && H=$(git rev-parse -q --verify HEAD) || continue
  n=$((n + 1)) files=- own=0 B=$(git symbolic-ref -q HEAD) not=
  [ $n -gt 30 ] || files=$(git status --porcelain=v1 --no-renames --untracked-files=all | grep -vc '/"\\{0,1\\}$')
  for b in $mains; do [ "$b" = "$B" ] || not="$not $b"; done
  [ "$p" = "$P" ] || not="$not $M"
  [ -z "\${not# }" ] || own=$(git rev-list --count "$H" --not $not)
  printf '%s %s %s %s\\n' "$files" "$own" "$(git log --no-show-signature -1 --format=%ct)" "$p"
done; }
`;
const DAY = 86400, PAUSE = 10000, PATIENCE = 1500, IN_USE = 2000;

const slashes = (path) => {
  const p = String(path ?? "").replace(/\\/g, "/").replace(/\/+$/, "");
  return /^[a-z]:/i.test(p) ? p.toLowerCase() : p;
};
export const same = (a, b) => slashes(a) === slashes(b);
const below = (path, root) => `${slashes(path)}/`.startsWith(`${slashes(root)}/`);
const at = (on, path) => JSON.stringify([on ?? null, slashes(path)]);

function readTrees(text) {
  const [head, told = ""] = text.replace(/\r/g, "").split(/^=\n/m), end = head.indexOf("\n"), facts = new Map();
  for (const line of told.split("\n")) {
    const [, files, own, time, path] = /^(\d+|-) (\d+) (\d+) (.+)$/.exec(line) ?? [];
    if (path) facts.set(path, { files: files === "-" ? null : Number(files), commits: Number(own), time: Number(time) });
  }
  const trees = head.slice(end + 1).split("\n\n").map((block, i) => {
    const field = (name) => block.split("\n").find((l) => l === name || l.startsWith(`${name} `))?.slice(name.length + 1);
    const path = field("worktree");
    // A folder that somebody deleted stays in Git's list for a while.
    if (!path || !facts.has(path)) return null;
    return { path, main: i === 0, branch: field("branch")?.replace(/^refs\/heads\//, "") ?? null, head: field("HEAD")?.slice(0, 7) ?? "", ...facts.get(path) };
  }).filter(Boolean);
  return { root: head.slice(0, end), trees };
}

/** Whether there is anything to show, and whether somebody is at it: a merged branch keeps its commits, so old ones don't count. */
const hasChanges = (tree) => tree.files > 0 || tree.commits > 0;
const hasWork = (tree, now = Date.now()) => tree.files > 0 || tree.commits > 0 && now / 1000 - tree.time < DAY;

/** The folder in front if it has changes, else the only other worktree with work, else the folder in front. Who is in
 *  a worktree beside the main checkout went there, and stays. */
function choose(trees, root, now = Date.now()) {
  const main = trees.find((t) => t.main), others = trees.filter((t) => t !== main && hasWork(t, now));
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
  /** The one that a folder is in, or null. */
  within(path) { return (this.scan?.trees ?? []).map((t) => t.path).filter((root) => below(path, root)).sort((a, b) => b.length - a.length)[0] ?? null; }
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

  // The place in front, for all of its folders once its root is known.
  get here() { const { cwd, on } = this.front(); return cwd ? at(on, this.scan?.root ?? cwd) : null; }

  // Before a folder is shown: waits for Git, but not for long.
  async ready(cx) {
    const { cwd, on } = this.front();
    if (!cwd || this.visit !== null && this.visit === this.here) return;
    const until = Date.now() + PATIENCE;
    this.look(cx, this.opening);
    // The copy that asked can close meanwhile, and then nobody says that it is over.
    while (Date.now() < until && this.reading) await Promise.race([this.scan.over, cx.sleep(25)]);
    const now = this.front();
    if (!now.cwd || at(now.on, now.cwd) !== at(on, cwd)) return;
    // What is on screen from here on stays, whatever Git says in the end.
    if (this.reading) { this.late = !this.shown; this.opening = false; } else this.decide();
    this.visit = this.here;
  }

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
      let ours = false;
      try {
        const r = await exec("git", ["-c", "core.fsmonitor=false", "-c", `alias.apollo-trees=!f() {${TREES}\n}; f`, "apollo-trees"], { cwd, on });
        ours = this.visit !== null && this.visit === this.here;
        if (r.code === 0) Object.assign(scan, readTrees(r.stdout));
        else Object.assign(scan, { root: null, trees: [] });
      } catch {} // A machine that is away: what is known stays.
      const end = Date.now();
      scan.next = end + Math.max(PAUSE, Math.min(60000, 5 * (end - started)));
      scan.done = true;
      scan.end();
      // The root is a folder in front too.
      if (scan.root) all.scans.set(at(on, scan.root), scan);
      if (ours) { this.decide(); this.visit = this.here; }
      this.changed(cx);
    });
  }
}
