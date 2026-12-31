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
# The main checkout is the first one, or a bare repository, which says by its HEAD what the main branch is.
P=$(printf '%s\\n' "$L" | sed -n '1s/^worktree //p') mains=
M=$(git -C "$P" rev-parse -q --verify HEAD)
for b in refs/heads/main refs/heads/master; do git rev-parse -q --verify "$b^{commit}" >/dev/null && { mains=$b; break; }; done
for b in refs/remotes/origin/HEAD refs/remotes/origin/main refs/remotes/origin/master; do
  git rev-parse -q --verify "$b^{commit}" >/dev/null && mains="$mains $b"
done
printf '%s\\n' "$L" | sed -n 's/^worktree //p' | { n=0; while IFS= read -r p; do
  cd "$p" 2>/dev/null && [ "$(git rev-parse --is-inside-work-tree 2>/dev/null)" = true ] || continue
  # Without a commit yet there is none to count.
  H=$(git rev-parse -q --verify HEAD) time=0
  [ -z "$H" ] || time=$(git log --no-show-signature -1 --format=%ct)
  n=$((n + 1)) files=- own=0 B=$(git symbolic-ref -q HEAD) not=
  [ $n -gt 30 ] || files=$(git status --porcelain=v1 --no-renames --untracked-files=all | grep -vc '/"\\{0,1\\}$')
  for b in $mains; do [ "$b" = "$B" ] || not="$not $b"; done
  [ "$p" = "$P" ] || [ -z "$M" ] || not="$not $M"
  [ -z "$H" ] || [ -z "\${not# }" ] || own=$(git rev-list --count "$H" --not $not)
  printf '%s %s %s %s\\n' "$files" "$own" "$time" "$p"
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

// What is known of a repository belongs to nobody: every panel that is in front of `root` shows `shown.path`, and
// whoever hears an answer writes it down for all. `scans`: by each folder that was asked about, and by the root.
const record = (on, root) => all.shown.get(at(on, root));

function write(on, scan, path, more = {}) {
  const tree = scan.trees.find((t) => same(t.path, path));
  all.shown.set(at(on, scan.root), { users: record(on, scan.root)?.users ?? new Map(), picked: false, gone: null, ...more, path, branch: tree?.branch ?? path.split(/[\\/]/).pop() });
}

// After each answer: what is shown stays, unless it is gone. `late`: a panel had to show the folder in front meanwhile.
function settle(on, scan) {
  const shown = record(on, scan.root);
  if (!shown) write(on, scan, scan.late ? scan.root : choose(scan.trees, scan.root));
  else if (!scan.trees.some((t) => same(t.path, shown.path))) write(on, scan, scan.root, { gone: shown.branch });
}

export class Worktrees {
  // `front()` gives the folder in front as { cwd, on }; `changed(cx)` runs when there is something new to draw.
  constructor(front, changed = () => {}) { this.front = front; this.changed = changed; this.visit = null; this.opening = false; }

  get scan() { const { cwd, on } = this.front(); return cwd ? all.scans.get(at(on, cwd)) : undefined; }
  get shown() { const { scan } = this; return scan?.root ? record(this.front().on, scan.root) : undefined; }

  // The folder to show now. The one in front stays as it is, below its root too.
  place() {
    const front = this.front(), { scan, shown } = this;
    if (!shown) return front;
    if (this.visited) shown.users.set(this, Date.now());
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
  name(path) { return this.scan?.trees.find((t) => same(t.path, path))?.branch ?? path.split(/[\\/]/).pop(); }

  /** The person chose one: it stays until it has nothing to show, is gone, or the app starts again. */
  pick(path) { if (this.shown) write(this.front().on, this.scan, path, { picked: true }); }

  /** Changes was opened: what the person didn't choose is chosen again. */
  open() { this.opening = true; this.visit = null; }
  /** This panel was hidden and is there again. */
  back() { this.visit = null; }

  // Whether this panel has come to the repository in front already. Its root can be known only later, and the folder in
  // front can be another one of it by then.
  get visited() {
    const { cwd, on } = this.front(), { visit } = this;
    if (!cwd || !visit || (visit.on ?? null) !== (on ?? null)) return false;
    return same(visit.cwd, cwd) || Boolean(this.scan?.root) && same(all.scans.get(at(on, visit.cwd))?.root, this.scan.root);
  }
  // Whether another panel has what is shown on screen.
  get used() {
    const users = this.shown?.users ?? new Map(), now = Date.now();
    for (const [user, time] of users) if (now - time > IN_USE) users.delete(user);
    return [...users.keys()].some((user) => user !== this);
  }

  // Before a folder is shown: waits for Git, but not for long. Who comes to it chooses, if nobody else is there.
  async ready(cx) {
    const { cwd, on } = this.front();
    if (!cwd || this.visited) return;
    const until = Date.now() + PATIENCE, choosing = this.opening || Boolean(this.shown) && !this.used;
    this.opening = false;
    this.look(cx, choosing);
    // The copy that asked can close meanwhile, and then nobody says that it is over.
    while (Date.now() < until && this.reading) await Promise.race([this.scan.over, cx.sleep(25)]);
    const now = this.front(), { scan, shown } = this;
    if (!now.cwd || at(now.on, now.cwd) !== at(on, cwd)) return;
    // What is on screen from here on stays, whatever Git says in the end.
    if (this.reading) scan.late = true;
    else if (choosing && shown && !(shown.picked && scan.trees.some((t) => same(t.path, shown.path) && hasChanges(t)))) write(on, scan, choose(scan.trees, scan.root));
    this.visit = { cwd, on };
  }

  get reading() { const { scan } = this; return scan?.task && !scan.done && !scan.task.is_done(); }

  /** Reads them again when it is time, or at once. Only for who is on screen. */
  look(cx, now = false) {
    const { cwd, on } = this.front();
    if (this.visited) this.shown?.users.set(this, Date.now());
    if (!cwd || this.reading || !now && Date.now() < (this.scan?.next ?? 0)) return;
    const key = at(on, cwd), before = all.scans.get(key), started = Date.now(), scan = { root: before?.root ?? null, trees: before?.trees ?? [], done: false, late: false };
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
      // The root is a folder in front too.
      if (scan.root) { all.scans.set(at(on, scan.root), scan); settle(on, scan); }
      scan.done = true;
      scan.end();
      this.changed(cx);
    });
  }
}
