// Which worktree of the repository in front Changes and Files show. An agent that works in one with `cd` in its
// own commands does not move the folder of its terminal, so the folder in front alone does not say it.
// Both mods have this file, the same (a test compares them), and share what is read and what is shown.
import { exec } from "apollo";

// By machine and root: `trees` as Git told them last, and `choice`, what every panel in front of it shows.
const repos = globalThis[Symbol.for("apollo.worktrees.v2")] ??= new Map();

// Git lists them, then says of each: changed files, commits of its own, when the last commit was, and its folder.
// A repository inside another one is no change of that, and a bare one is no checkout. Commits are its own when
// neither the main checkout nor a main branch has them.
const TREES = `
unset GIT_DIR GIT_WORK_TREE GIT_INDEX_FILE GIT_COMMON_DIR GIT_PREFIX
export LC_ALL=C GIT_OPTIONAL_LOCKS=0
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
const key = (on, path) => JSON.stringify([on ?? null, slashes(path)]);

function readTrees(text) {
  const [head, told = ""] = text.replace(/\r/g, "").split(/^=\n/m), facts = new Map();
  for (const line of told.split("\n")) {
    const [, files, own, time, path] = /^(\d+|-) (\d+) (\d+) (.+)$/.exec(line) ?? [];
    if (path) facts.set(path, { files: files === "-" ? null : Number(files), commits: Number(own), time: Number(time) });
  }
  return head.split("\n\n").map((block, i) => {
    const field = (name) => block.split("\n").find((l) => l === name || l.startsWith(`${name} `))?.slice(name.length + 1);
    const path = field("worktree");
    // A folder that somebody deleted stays in Git's list for a while.
    if (!path || !facts.has(path)) return null;
    return { path, main: i === 0, branch: field("branch")?.replace(/^refs\/heads\//, "") ?? null, head: field("HEAD")?.slice(0, 7) ?? "", ...facts.get(path) };
  }).filter(Boolean);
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

const rootOf = async ({ cwd, on }) => {
  const r = await exec("git", ["rev-parse", "--show-toplevel"], { cwd, on }).catch(() => null);
  return r?.code === 0 ? r.stdout.replace(/\r?\n$/, "") : null;
};

const here = (a, b) => same(a.cwd, b.cwd) && (a.on ?? null) === (b.on ?? null);
// The copy that asked can close meanwhile, and then nobody says that it is over.
async function wait(cx, until, busy, over) { while (busy() && Date.now() < until) await Promise.race([over(), cx.sleep(25)]); }

// A folder in front has a name of its own; everything here goes by the root of its repository, which only Git knows.
export class Worktrees {
  // `front()` gives the folder in front as { cwd, on }; `changed(cx)` runs when there is something new to draw.
  constructor(front, changed = () => {}) {
    this.front = front; this.changed = changed;
    // Where this panel is: { cwd, on, root }. `due`: it was opened ("open") or is there again ("back"), at `since`.
    // `turn`: the folder it asks Git about just now. `seen`: when it was on screen last.
    this.at = null; this.due = null; this.since = 0; this.turn = null; this.seen = Date.now();
  }

  // The repository in front, also while the folder moves inside of it.
  get repo() {
    const { at } = this, { cwd, on } = this.front();
    if (!at?.root || !cwd || (at.on ?? null) !== (on ?? null)) return null;
    const repo = repos.get(key(on, at.root));
    return same(at.cwd, cwd) || below(cwd, at.root) && same(deepest(repo.trees, cwd) ?? at.root, at.root) ? repo : null;
  }

  // The folder to show now. The one in front stays as it is, below its root too, but for who shows the `whole` repository.
  place(whole = false) {
    const front = this.front(), { repo } = this;
    if (!repo) return front;
    return !whole && same(repo.choice.path, repo.root) ? front : { ...front, cwd: repo.choice.path };
  }

  /** Every worktree, the one that is shown marked; empty when there is only one. */
  get trees() {
    const { repo } = this, trees = repo?.trees ?? [];
    return trees.length < 2 ? [] : trees.map((t) => ({ ...t, shown: same(t.path, repo.choice.path), front: same(t.path, repo.root), work: hasWork(t) }));
  }
  /** Whether this folder is one of them: inside another one Git lists it as a change of that. */
  holds(path) { return (this.repo?.trees ?? []).some((t) => same(t.path, path)); }
  /** The one that a folder is in, or null. */
  within(path) { return deepest(this.repo?.trees ?? [], path); }
  /** The name of the worktree that was shown and is gone. */
  get gone() { return this.repo?.gone ?? null; }
  name(path) { return called(this.repo?.trees ?? [], path); }

  /** The person chose one: it stays until it has nothing to show, is gone, or the app starts again. */
  pick(path) { const { repo } = this; if (repo) decide(repo, path, true); }

  /** Changes was opened: what the person didn't choose is chosen again. */
  open() { this.due = "open"; this.since = Date.now(); }
  /** This panel was hidden and is there again, which it sees half a second late: the same, unless another one shows it. */
  back() { if (!this.due) { this.due = "back"; this.since = Date.now() - 600; } }
  /** What Git says is the root of the folder in front: it can have become another repository. */
  found(cwd, root) { if (this.at?.root && same(cwd, this.front().cwd) && same(cwd, this.at.cwd) && !same(root, this.at.root)) this.at = null; }

  // Before a folder is shown. Waits for Git, but not for long.
  async ready(cx) {
    const front = this.front(), { due } = this;
    if (!front.cwd || !due && this.at?.root && here(this.at, front)) { this.turn = null; return; }
    if (!this.turn || !here(this.turn, front) || this.turn.due !== due) {
      this.turn = { ...front, due, since: due ? this.since : Date.now(), asking: true };
      this.turn.work = this.arrive(this.turn, cx);
    }
    await this.turn.work;
  }

  // The only place where a worktree is chosen without a person.
  async arrive(turn, cx) {
    const until = Date.now() + PATIENCE, moved = () => this.turn !== turn || !here(turn, this.front());
    turn.over = new Promise((done) => { turn.end = done; });
    turn.task = cx.spawn(async (cx) => {
      turn.root = await rootOf(turn);
      turn.asking = false;
      turn.end();
      if (!turn.late || this.turn !== turn) return;
      if (here(turn, this.front())) this.enter(turn, cx); else this.turn = null;
      this.changed(cx);
    });
    await wait(cx, until, () => turn.asking, () => turn.over);
    // Somebody went on meanwhile: what counts is that.
    if (moved()) return this.ready(cx);
    // Git is slow: what is on screen from here on stays, whatever it says.
    if (turn.asking) { turn.late = true; return; }
    if (!turn.root) { this.enter(turn, cx); return; }
    const repo = this.of(turn), before = repo.choice;
    if (turn.due === "open" || !before || (turn.due || !this.stays(turn)) && !this.others(repo)) {
      let reading;
      do {
        reading = this.read(repo, cx, true);
        await wait(cx, until, () => busy(reading), () => reading.over);
        // What was asked before the person opened it can be old.
      } while (turn.due === "open" && !busy(reading) && !moved() && reading.started < turn.since);
      if (moved()) return this.ready(cx);
      // What the person chose since then stays, whatever is in there.
      const kept = before?.picked && (before.time >= turn.since || repo.trees.some((t) => same(t.path, before.path) && hasChanges(t)));
      // Another panel or a person may have chosen while this one waited. That Git doesn't have it any more is no choice.
      // A copy that was closed can go on much later, by the answer to another one.
      if (!busy(reading) && Date.now() < until && !kept && (repo.choice === before || repo.choice.instead === before)) decide(repo, choose(repo.trees, repo.root));
    }
    this.enter(turn, cx);
  }

  // Whether the panel is in this repository already.
  stays({ on, root }) { return Boolean(this.at?.root) && here({ cwd: this.at.root, on: this.at.on }, { cwd: root, on }); }

  // From here on the panel is there.
  enter(turn, cx) {
    const stays = this.stays(turn);
    this.at = { cwd: turn.cwd, on: turn.on ?? null, root: turn.root };
    this.turn = null;
    if (this.due === turn.due) this.due = null;
    if (!turn.root) return;
    const repo = this.of(turn);
    // Late, the folder in front is on screen already. Only what a person chose, or another panel shows, comes instead.
    if (!repo.choice || turn.late && !stays && !repo.choice.picked && !this.others(repo)) decide(repo, repo.root);
    // It can be hidden by now.
    if (Date.now() - this.seen < IN_USE) this.look(cx);
  }

  of({ on, root }) {
    const id = key(on, root);
    if (!repos.has(id)) repos.set(id, { root, on: on ?? null, trees: [], choice: null, gone: null, users: new Map(), next: 0, reading: null });
    return repos.get(id);
  }

  // Whether another panel has it on screen.
  others(repo) {
    const now = Date.now();
    for (const [user, time] of repo.users) if (now - time > IN_USE) repo.users.delete(user);
    return [...repo.users.keys()].some((user) => user !== this);
  }

  /** Asks Git again when it is time, or at once. Only for who is on screen. */
  look(cx, now = false) {
    const { at, due, repo, turn } = this, front = this.front();
    this.seen = Date.now();
    // Nobody waits for who shows it to be done with the last folder: it was opened, or the folder moved, maybe into
    // another repository, though what is shown did not.
    if (front.cwd && (due ? !turn || turn.due !== due || !here(turn, front) : at && !here(turn ?? at, front))) cx.spawn(async (cx) => { await this.ready(cx); this.changed(cx); });
    if (!repo) return;
    repo.users.set(this, Date.now());
    this.read(repo, cx, now);
  }

  // Gives the answer that is on its way, or the last one.
  read(repo, cx, now) {
    if (busy(repo.reading) || !now && Date.now() < repo.next) return repo.reading;
    const started = Date.now(), reading = repo.reading = { started, done: false };
    reading.over = new Promise((done) => { reading.end = done; });
    reading.task = cx.spawn(async (cx) => {
      const r = await exec("git", ["-c", "core.fsmonitor=false", "-c", `alias.apollo-trees=!f() {${TREES}\n}; f`, "apollo-trees"], { cwd: repo.root, on: repo.on }).catch(() => null);
      // Of a machine that is away, what is known stays.
      if (r?.code === 0) repo.trees = readTrees(r.stdout);
      const { choice } = repo, end = Date.now();
      if (r?.code === 0 && choice && !same(choice.path, repo.root) && !repo.trees.some((t) => same(t.path, choice.path))) {
        decide(repo, repo.root);
        repo.gone = choice.branch; repo.choice.instead = choice;
      }
      repo.next = end + Math.max(PAUSE, Math.min(60000, 5 * (end - started)));
      reading.done = true;
      reading.end();
      this.changed(cx);
    });
    return reading;
  }
}

const busy = (reading) => Boolean(reading) && !reading.done && !reading.task?.is_done();
const deepest = (trees, path) => trees.map((t) => t.path).filter((root) => below(path, root)).sort((a, b) => b.length - a.length)[0] ?? null;
const called = (trees, path) => trees.find((t) => same(t.path, path))?.branch ?? path.split(/[\\/]/).pop();
function decide(repo, path, picked = false) { repo.choice = { path, picked, time: Date.now(), branch: called(repo.trees, path) }; repo.gone = null; }
