import { afterAll, beforeEach, expect, setDefaultTimeout, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";

// Which worktree Changes and Files show, against real repositories.
setDefaultTimeout(60000);
const file = (mod: string, name = "worktrees") => readFileSync(new URL(`../defaults/mods/${mod}/${name}.js`, import.meta.url), "utf8");
const code = file("changes").replace(/\r/g, "").replace(/^import .*;\n/gm, "").replace(/^export /gm, "");
const windows = process.platform === "win32", dirs: string[] = [];
afterAll(() => { for (const dir of dirs) rmSync(dir, { recursive: true, force: true }); });
const env = { ...process.env, GIT_CONFIG_GLOBAL: windows ? "NUL" : "/dev/null", GIT_CONFIG_NOSYSTEM: "1", GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com" };
// By the long name: the temporary folder of Windows can have a short one, and Git answers with the long one.
const plain = (path: string) => path.replace(/\\/g, "/").toLowerCase();

let vm: any, asked: { cwd: string, on: string | null }[], hold: Promise<void> | null, listed: Promise<void> | null, slow: boolean, broken: boolean;
beforeEach(() => { vm = {}; asked = []; hold = null; listed = null; slow = false; broken = false; });

// How long this computer needs for a program is none of the time that a panel waits: a busy one would fail these tests.
let spent = 0;
const timed = <T>(work: () => T): T => { const start = performance.now(); try { return work(); } finally { spent += performance.now() - start; } };
const clock = { now: () => Date.now() - spent };

const exec = async (command: string, args: string[], { cwd, on }: any) => {
  // Where the root is comes first, and is no work.
  if (args[0] !== "rev-parse") asked.push({ cwd, on });
  // What the list says is of the moment it was asked for.
  const run = () => timed(() => spawnSync(command, args, { cwd, env })), before = args[0] === "rev-parse" ? null : run(), wait = listed;
  await hold;
  if (before) await wait;
  if (before && slow) await new Promise((done) => setTimeout(done, 2500));
  if (broken) throw new Error("the machine is away");
  const r = before ?? run();
  return { code: r.status, stdout: r.stdout.toString(), stderr: r.stderr.toString() };
};
const load = () => new Function("exec", "globalThis", "Date", `${code}\nreturn { Worktrees, readTrees, choose, hasWork, hasChanges, same };`)(exec, vm, clock);

function repository() {
  const top = realpathSync.native(mkdtempSync(join(tmpdir(), "changes trees-"))), dir = join(top, "storefront"); dirs.push(top); mkdirSync(dir);
  const git = (cwd: string, args: string[], more = {}) => timed(() => execFileSync("git", ["-c", "commit.gpgsign=false", ...args], { cwd, env: { ...env, ...more }, stdio: "pipe" })).toString();
  const write = (path: string, text = "x\n") => { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text); };
  git(dir, ["init", "-q", "-b", "main"]); write(join(dir, "a.txt")); mkdirSync(join(dir, "src")); write(join(dir, "src/b.txt")); git(dir, ["add", "-A"]); git(dir, ["commit", "-qm", "start"]);
  return {
    top, dir, git, write,
    tree(name: string, path = join(top, name)) { git(dir, ["worktree", "add", "-q", "-b", name, path]); return path; },
    commit(path: string, days = 0) { write(join(path, `c${Math.random()}.txt`)); git(path, ["add", "-A"]); const date = `${Math.floor(Date.now() / 1000) - days * 86400} +0000`; git(path, ["commit", "-qm", "work"], { GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date }); },
  };
}

// A panel that shows it, as Changes and Files do.
function panel(at: { cwd: string, on?: string | null, since?: number }, Trees = load().Worktrees) {
  const cx: any = { sleep: (ms: number) => new Promise((done) => setTimeout(done, Math.min(ms, 5))), spawn(task: any) { let over = false; task(cx).finally(() => { over = true; }); return { is_done: () => over }; } };
  let drawn = 0;
  const trees = new Trees(() => ({ cwd: at.cwd, on: at.on ?? null, since: at.since }), () => { drawn++; });
  // Until Git said everything that was asked.
  const rest = async () => { while (trees.turn || trees.repo?.reading && !trees.repo.reading.done) await cx.sleep(5); await cx.sleep(5); };
  const again = async () => { trees.look(cx, true); await rest(); };
  return { trees, cx, again, rest, show: async () => { await trees.ready(cx); return trees.place().cwd; }, get drawn() { return drawn; } };
}
const is = (path: string, other: string) => expect(plain(path)).toBe(plain(other));

test("both mods have the same files", () => { for (const name of ["worktrees", "switcher"]) expect(file("files", name)).toBe(file("changes", name)); });

test("the folder in front stays while nobody works elsewhere, and below its root too", async () => {
  const r = repository(), p = panel({ cwd: join(r.dir, "src") });
  is(await p.show(), join(r.dir, "src"));
  expect(p.trees.trees).toEqual([]);
  r.tree("idle"); await p.again();
  is(p.trees.place().cwd, join(r.dir, "src"));
  expect(p.trees.trees.map((t: any) => [t.branch, t.shown, t.front, t.work, t.files, t.commits])).toEqual([["main", true, true, false, 0, 0], ["idle", false, false, false, 0, 0]]);
});

test("the only other worktree with work opens: files that changed, or commits of today", async () => {
  for (const how of ["files", "commits"]) {
    const r = repository(), cart = r.tree("cart"); r.tree("idle");
    if (how === "files") r.write(join(cart, "new.txt")); else r.commit(cart);
    const p = panel({ cwd: r.dir });
    is(await p.show(), cart);
    expect(p.trees.trees.find((t: any) => t.shown)).toMatchObject({ branch: "cart", work: true, files: how === "files" ? 1 : 0, commits: how === "files" ? 0 : 1 });
  }
});

test("changes in front come first, and of several others none is guessed", async () => {
  const r = repository(), cart = r.tree("cart"), login = r.tree("login"); r.write(join(cart, "n.txt")); r.commit(login);
  is(await panel({ cwd: r.dir }).show(), r.dir);
  vm = {}; r.git(r.dir, ["worktree", "remove", "--force", login]); r.write(join(r.dir, "mine.txt"));
  is(await panel({ cwd: r.dir }).show(), r.dir);
});

test("old commits open nothing by themselves", async () => {
  const r = repository(), old = r.tree("old"); r.commit(old, 3);
  const p = panel({ cwd: r.dir });
  is(await p.show(), r.dir);
  expect(p.trees.trees[1]).toMatchObject({ branch: "old", commits: 1, work: false });
});

test("nothing moves while it is on screen; opened again, only what the person chose stays", async () => {
  const r = repository(), cart = r.tree("cart"), login = r.tree("login"), p = panel({ cwd: r.dir });
  is(await p.show(), r.dir);
  r.write(join(cart, "n.txt")); await p.again();
  is(p.trees.place().cwd, r.dir);
  p.trees.open(); is(await p.show(), cart);
  // Chosen, though it has less to say than the other.
  r.commit(login, 3); await p.again(); p.trees.pick(login);
  is(p.trees.place().cwd, login);
  p.trees.open(); is(await p.show(), login);
  // One without anything is shown when it is chosen, and not again.
  p.trees.pick(r.dir); await p.again(); is(p.trees.place().cwd, r.dir);
  p.trees.open(); is(await p.show(), cart);
});

test("commits are its own when neither the main checkout nor a main branch has them", async () => {
  // Another name than main, and nothing of it is pushed anywhere.
  const r = repository(), of = (p: any) => Object.fromEntries(p.trees.trees.map((t: any) => [t.branch, [t.commits, t.work]]));
  r.git(r.dir, ["branch", "-qm", "develop"]); const cart = r.tree("cart"); r.commit(cart);
  const p = panel({ cwd: r.dir }); is(await p.show(), cart);
  expect(of(p)).toEqual({ develop: [0, false], cart: [1, true] });
  // Main is ahead of what is pushed: a worktree that starts there has none of its own.
  const o = repository(); o.git(o.dir, ["update-ref", "refs/remotes/origin/main", "HEAD"]); o.commit(o.dir); o.tree("clean");
  const q = panel({ cwd: o.dir }); is(await q.show(), o.dir);
  expect(of(q)).toEqual({ main: [1, true], clean: [0, false] });
});

test("the main branch is one, and a checkout without a commit has none", async () => {
  const of = (p: any) => p.trees.trees.map((t: any) => [t.branch, t.files, t.commits]);
  // An old master beside main says nothing.
  const r = repository(), cart = r.tree("cart"); r.git(r.dir, ["branch", "master"]); r.commit(r.dir); r.write(join(cart, "n.txt"));
  const p = panel({ cwd: r.dir }); is(await p.show(), cart); expect(of(p)).toEqual([["main", 0, 0], ["cart", 1, 0]]);
  // Nothing is committed in the main checkout yet.
  const u = repository(), linked = u.tree("linked"); u.git(u.dir, ["checkout", "-q", "--orphan", "new"]); u.commit(linked);
  const q = panel({ cwd: linked }); is(await q.show(), linked); await q.again(); expect(of(q)).toEqual([["new", 2, 0], ["linked", 0, 1]]);
  // A bare one says by its HEAD which branch is the main one.
  const b = repository(), bare = join(b.top, "bare.git"), dev = join(b.top, "dev"), work = join(b.top, "work");
  b.git(b.dir, ["branch", "-qm", "develop"]); b.git(b.top, ["clone", "-q", "--bare", b.dir, bare]);
  b.git(bare, ["worktree", "add", "-q", dev, "develop"]); b.git(bare, ["worktree", "add", "-q", "-b", "work", work]); b.commit(work);
  const s = panel({ cwd: dev }); is(await s.show(), dev); await s.again(); expect(of(s)).toEqual([["develop", 0, 0], ["work", 0, 1]]);
});

test("a signature that Git shows is no part of the answer", async () => {
  const r = repository(), cart = r.tree("cart"), key = join(r.top, "key"); r.write(join(cart, "n.txt"));
  if (spawnSync("ssh-keygen", ["-q", "-t", "ed25519", "-N", "", "-f", key]).status !== 0) return;
  r.git(r.dir, ["config", "gpg.format", "ssh"]); r.git(r.dir, ["config", "user.signingkey", `${key}.pub`]); r.git(r.dir, ["config", "log.showSignature", "true"]);
  r.git(cart, ["add", "-A"]); r.git(cart, ["-c", "commit.gpgsign=true", "commit", "-qm", "signed"]);
  const p = panel({ cwd: r.dir }); is(await p.show(), cart);
  expect(p.trees.trees.map((t: any) => [t.branch, t.commits])).toEqual([["main", 0], ["cart", 1]]);
});

test("a bare repository is no checkout", async () => {
  const r = repository(), bare = join(r.top, "bare.git"), one = join(r.top, "one"), two = join(r.top, "two");
  r.git(r.top, ["clone", "-q", "--bare", r.dir, bare]); r.git(bare, ["worktree", "add", "-q", "-b", "one", one]);
  const p = panel({ cwd: one }); is(await p.show(), one); expect(p.trees.trees).toEqual([]);
  r.git(bare, ["worktree", "add", "-q", "-b", "two", two]); r.write(join(two, "n.txt")); await p.again();
  // Who is in one of them went there.
  p.trees.open(); is(await p.show(), one);
  expect(p.trees.trees.map((t: any) => [t.branch, t.work])).toEqual([["one", false], ["two", true]]);
});

test("one choice counts for both, and another repository has its own", async () => {
  const r = repository(), other = repository(), cart = r.tree("cart"), at = { cwd: r.dir };
  const changes = panel(at), files = panel(at);
  await changes.show(); await files.show();
  changes.trees.pick(cart);
  is(files.trees.place().cwd, cart);
  at.cwd = other.dir; is(await changes.show(), other.dir);
  at.cwd = r.dir; r.write(join(cart, "n.txt")); is(await changes.show(), cart);
  // Who goes into another worktree is there.
  const login = r.tree("login"); at.cwd = login; is(await files.show(), login);
});

test("a worktree that is removed gives way to the folder in front, and says so", async () => {
  const r = repository(), cart = r.tree("cart"), p = panel({ cwd: r.dir }); r.write(join(cart, "n.txt"));
  is(await p.show(), cart); p.trees.pick(cart);
  for (const how of ["by git", "by hand"]) {
    if (how === "by git") r.git(r.dir, ["worktree", "remove", "--force", cart]); else rmSync(r.tree("cart2", cart), { recursive: true });
    await p.again();
    is(p.trees.place().cwd, r.dir);
    if (how === "by git") expect(p.trees.gone).toBe("cart");
    expect(p.trees.trees).toEqual([]);
  }
  p.trees.open(); await p.show();
  expect(p.trees.gone).toBeNull();
  // The page is about the root by then, though it was opened from a folder below it.
  const at = { cwd: join(r.dir, "src") }, page = panel(at), again = r.tree("again"); r.write(join(again, "n.txt"));
  page.trees.open(); is(await page.show(), again);
  at.cwd = r.dir; is(page.trees.place().cwd, again);
  r.git(r.dir, ["worktree", "remove", "--force", again]); await page.again();
  is(page.trees.place().cwd, r.dir); expect(page.trees.gone).toBe("again");
});

test("a worktree inside the repository's folder is no change of it", async () => {
  const r = repository(), inside = r.tree("inside", join(r.dir, ".work trees/a b")); r.write(join(inside, "n.txt"));
  const p = panel({ cwd: r.dir });
  is(await p.show(), inside);
  expect(p.trees.trees.map((t: any) => [t.branch, t.files])).toEqual([["main", 0], ["inside", 1]]);
  expect([inside, `${r.dir}/.work trees/a b/`, r.dir, join(r.dir, "src")].map((path) => p.trees.holds(path))).toEqual([true, true, true, false]);
  expect([join(inside, "sub"), join(r.dir, "src"), "/elsewhere"].map((path) => p.trees.within(path)).map((path: any) => path && plain(path))).toEqual([plain(inside), plain(r.dir), null]);
});

test("a branch that is not there, a new repository, and a folder that is none", async () => {
  const r = repository(), cart = r.tree("cart"); r.write(join(cart, "n.txt")); r.git(cart, ["checkout", "-q", "--detach"]);
  const p = panel({ cwd: r.dir }); await p.show();
  expect(p.trees.trees[1]).toMatchObject({ branch: null, head: r.git(cart, ["rev-parse", "HEAD"]).slice(0, 7), files: 1 });
  const none = realpathSync.native(mkdtempSync(join(tmpdir(), "none-"))); dirs.push(none);
  const q = panel({ cwd: none }); is(await q.show(), none); expect(q.trees.trees).toEqual([]);
  r.git(none, ["init", "-q"]); await q.again(); is(q.trees.place().cwd, none);
});

test("a slow Git does not hold the panel, and then moves nothing", async () => {
  const r = repository(), cart = r.tree("cart"); r.write(join(cart, "n.txt"));
  let go!: () => void; hold = new Promise((done) => { go = done; });
  const p = panel({ cwd: r.dir }), start = clock.now();
  is(await p.show(), r.dir);
  expect(clock.now() - start).toBeLessThan(5000);
  go(); hold = null; await p.rest();
  is(p.trees.place().cwd, r.dir);
  expect([p.trees.trees.length, p.drawn > 0]).toEqual([2, true]);
  // The same when it is opened again.
  hold = new Promise((done) => { go = done; }); p.trees.open(); is(await p.show(), r.dir);
  go(); hold = null; await p.rest();
  is(p.trees.place().cwd, r.dir);
  p.trees.open(); is(await p.show(), cart);
});

test("a slow answer is about its own repository, whoever asked and wherever the panels are by then", async () => {
  const r = repository(), cart = r.tree("cart"), o = repository(), other = o.tree("other"); r.write(join(cart, "n.txt")); o.write(join(other, "n.txt"));
  const slow = () => { let go!: () => void; hold = new Promise((done) => { go = done; }); return () => { go(); hold = null; }; };
  const rest = async (...all: any[]) => { for (const p of all) await p.rest(); };
  // Both wait for the first; the one that did not ask goes on to the second, where nothing is late.
  let go = slow(); const one = { cwd: r.dir }, two = { cwd: r.dir }, a = panel(one), b = panel(two);
  await Promise.all([a.show(), b.show()]); go(); await rest(a, b);
  two.cwd = o.dir; is(await b.show(), other);
  // One that goes on before the first is over.
  vm = {}; go = slow(); const at = { cwd: r.dir }, c = panel(at), d = panel({ cwd: r.dir }); await Promise.all([c.show(), d.show()]);
  at.cwd = o.dir; go(); is(await c.show(), other); await rest(c, d);
  // And the one that stayed has its row, on what it showed.
  is(d.trees.place().cwd, r.dir); expect(d.trees.trees.map((t: any) => [t.branch, t.shown])).toEqual([["main", true], ["cart", false]]);
});

test("a panel that comes back chooses again, unless another one shows it", async () => {
  const r = repository(), cart = r.tree("cart"), files = panel({ cwd: r.dir }), changes = panel({ cwd: r.dir });
  is(await files.show(), r.dir); is(await changes.show(), r.dir);
  r.write(join(cart, "n.txt")); await files.again();
  // The other one is on screen: nothing moves under it.
  changes.trees.look(changes.cx); files.trees.back(); is(await files.show(), r.dir);
  // It is not any more. Drawing this one doesn't count.
  const now = Date.now; Date.now = () => now() + 5000;
  try { files.trees.look(files.cx); files.trees.back(); is(await files.show(), cart); } finally { Date.now = now; }
  // A new copy, long after.
  vm = {}; r.git(cart, ["stash", "-uq"]); const old = panel({ cwd: r.dir }); is(await old.show(), r.dir); r.git(cart, ["stash", "pop", "-q"]);
  Date.now = () => now() + 60000;
  try { const fresh = panel({ cwd: r.dir }); fresh.trees.place(); is(await fresh.show(), cart); } finally { Date.now = now; }
});

test("a late answer moves nothing later either, also below the root", async () => {
  const r = repository(), cart = r.tree("cart"); r.write(join(cart, "n.txt"));
  let go!: () => void; hold = new Promise((done) => { go = done; });
  const p = panel({ cwd: join(r.dir, "src") }); is(await p.show(), join(r.dir, "src"));
  go(); hold = null; await p.rest();
  // Every poll and every edit comes by here, alone and with others.
  for (let i = 0; i < 3; i++) { is(await p.show(), join(r.dir, "src")); await p.again(); }
  p.trees.open(); is(await p.show(), cart);
});

test("a page opened again from a folder below the root follows the rules at once, and not at the next poll", async () => {
  const r = repository(), cart = r.tree("cart"), at = { cwd: r.dir }, p = panel(at);
  is(await p.show(), r.dir); r.write(join(cart, "n.txt"));
  at.cwd = join(r.dir, "src"); p.trees.open(); is(await p.show(), cart);
  for (let i = 0; i < 3; i++) { await p.again(); is(await p.show(), cart); }
  // What was chosen is about the repository, whatever the folder is called.
  p.trees.pick(r.dir); at.cwd = r.dir; is(await p.show(), r.dir); at.cwd = join(r.dir, "src"); is(await p.show(), at.cwd);
  is(p.trees.place(true).cwd, r.dir);
});

test("a panel that comes back in another folder of the repository chooses again", async () => {
  const r = repository(), cart = r.tree("cart"), at = { cwd: r.dir }, p = panel(at);
  is(await p.show(), r.dir); r.write(join(cart, "n.txt"));
  at.cwd = join(r.dir, "src"); p.trees.back(); is(await p.show(), cart);
});

test("opened after the shown one was removed, or while the person picks another one", async () => {
  const r = repository(), cart = r.tree("cart"), login = r.tree("login"), p = panel({ cwd: r.dir }); r.write(join(cart, "n.txt"));
  is(await p.show(), cart); r.git(r.dir, ["worktree", "remove", "--force", cart]); r.write(join(login, "n.txt"));
  p.trees.open(); is(await p.show(), login);
  p.trees.open(); const opening = p.show(); p.trees.pick(r.dir); is(await opening, r.dir);
});

// Git answers where the root is at once, and is slow with the list.
const slowList = async (then: () => Promise<void>) => { slow = true; try { await then(); } finally { slow = false; } };
test("a slow list: it loads until that is decided, and the folder in front stays", async () => {
  const r = repository(), o = repository(), cart = r.tree("cart"), at = { cwd: r.dir }, p = panel(at); r.write(join(cart, "n.txt"));
  is(await p.show(), cart);
  // The work is in the main checkout by now, and what was chosen for the last visit says nothing.
  at.cwd = o.dir; await p.show(); r.git(cart, ["stash", "-uq"]); r.write(join(r.dir, "mine.txt"));
  const now = Date.now; Date.now = () => now() + 5000;
  try {
    at.cwd = r.dir;
    await slowList(async () => {
      const shown = p.show(); expect(p.trees.waiting).toBe(true); await p.cx.sleep(5); expect(p.trees.waiting).toBe(true);
      is(await shown, r.dir); expect(p.trees.waiting).toBe(false); await p.rest();
      is(p.trees.place().cwd, r.dir);
      // What the person chose is theirs, also then.
      p.trees.pick(cart); at.cwd = o.dir; await p.show(); Date.now = () => now() + 10000; r.write(join(cart, "n.txt")); at.cwd = r.dir; is(await p.show(), cart); await p.rest(); is(p.trees.place().cwd, cart);
    });
  } finally { Date.now = now; }
});

test("a panel that Git was too slow for shows the same as the other one when it is there again", async () => {
  const r = repository(), cart = r.tree("cart"), changes = panel({ cwd: r.dir }), files = panel({ cwd: r.dir }); r.write(join(cart, "n.txt"));
  is(await changes.show(), cart); changes.trees.pick(cart);
  let go!: () => void; hold = new Promise((done) => { go = done; });
  is(await files.show(), r.dir); go(); hold = null; await files.rest(); is(files.trees.place().cwd, r.dir);
  files.trees.back(); is(await files.show(), cart);
});

test("who works in a worktree is shown it first, whatever was chosen before the person came to them", async () => {
  const r = repository(), o = repository(), cart = r.tree("cart"), login = r.tree("login"), at: any = { cwd: cart, since: 0 }, p = panel(at); r.write(join(login, "n.txt")); r.write(join(cart, "n.txt"));
  is(await p.show(), cart); expect(p.trees.title).toBe("storefront");
  // Chosen for this agent: it stays while they are the current one, also when the page is opened again.
  p.trees.pick(login); is(p.trees.place().cwd, login); p.trees.open(); is(await p.show(), login);
  // Another agent, and back.
  await p.cx.sleep(5); Object.assign(at, { cwd: o.dir, since: clock.now() }); is(await p.show(), o.dir);
  await p.cx.sleep(5); Object.assign(at, { cwd: cart, since: clock.now() }); is(await p.show(), cart);
  // Another agent in the same worktree is another one too.
  p.trees.pick(login); await p.cx.sleep(5); at.since = clock.now(); expect(p.trees.waiting).toBe(true); is(await p.show(), cart); expect(p.trees.waiting).toBe(false);
  // In the main checkout, what was chosen for the repository comes back.
  Object.assign(at, { cwd: r.dir, since: clock.now() }); await p.show(); p.trees.pick(login);
  await p.cx.sleep(5); Object.assign(at, { cwd: o.dir, since: clock.now() }); await p.show(); Object.assign(at, { cwd: join(r.dir, "src"), since: clock.now() }); is(await p.show(), login);
});

test("the current agent is the one with the focus, by where its program is now", () => {
  const state: any = { spaces: [{ active: true, folder: "/space", machine: null }], panes: [{ pane: "p1", terminal: "t1", cwd: "/works" }, { pane: "p2", mod: "changes", props: { root: "/seen", on: "box" } }, { pane: "p3", mod: "board" }], terminals: [{ address: "t1", cwd: "/began" }, { address: "box/t2", cwd: "/began", names: { cwd: "/there" } }] };
  const { location, folders } = new Function("spaces", "panes", "focused", "terminals", "exec", "globalThis", `${code}\nreturn { location, folders };`)(() => state.spaces, () => state.panes, () => state.focused, () => state.terminals, exec, vm);
  const at = (focused: any) => { state.focused = focused; const { cwd, on, who } = location(); return [cwd, on, who]; };
  expect(at({ pane: "p1", terminal: "t1", shown: null, cwd: "/began" })).toEqual(["/works", null, "t1"]);
  // A helper that is shown in its pane, or over the tab.
  expect(at({ pane: "p1", terminal: "t1", shown: "box/t2", cwd: "/began" })).toEqual(["/there", "box", "box/t2"]);
  expect(at({ pane: null, terminal: "box/t2", shown: null, cwd: "/there" })).toEqual(["/there", "box", "box/t2"]);
  expect(at({ pane: "p2", terminal: null, shown: null, cwd: null })).toEqual(["/seen", "box", "p2"]);
  expect(at({ pane: "p3", terminal: null, shown: null, cwd: null })).toEqual(["/space", null, "p3"]);
  expect(at(null)).toEqual(["/space", null, null]);
  expect(folders()).toEqual([{ address: "t1", cwd: "/works" }, { address: "box/t2", cwd: "/there" }]);
  // Before anything is known of it, and one without a pane.
  state.terminals = [{ address: "t9", cwd: "/began", names: { cwd: "" } }, { address: "t8", cwd: "/began", names: { cwd: "" }, foreground: { cwd: "/now" } }];
  expect(folders().map((t: any) => t.cwd)).toEqual(["/began", "/now"]);
  // Since when: until it is another one.
  state.focused = { pane: "p1", terminal: "t1" }; const { since } = location(); expect(location().since).toBe(since); expect(since).toBeGreaterThan(0);
});

test("a worktree below the main checkout is known as another one, wherever the folder in front is", async () => {
  const r = repository(), inside = r.tree("inside", join(r.dir, ".trees/inside")), at = { cwd: r.dir }, p = panel(at); r.write(join(r.dir, "mine.txt"));
  is(await p.show(), r.dir);
  at.cwd = join(inside, "sub");
  is(p.trees.within(at.cwd), inside); expect(p.trees.waiting).toBe(true);
});

test("opened after work began, though Files is still busy with what was before", async () => {
  const r = repository(), cart = r.tree("cart"), at = { cwd: r.dir }, files = panel(at), changes = panel(at);
  let go!: () => void; listed = new Promise((done) => { go = done; });
  const first = files.show(); await files.cx.sleep(5); while (!asked.length) await new Promise((done) => setTimeout(done, 2));
  await new Promise((done) => setTimeout(done, 5)); r.write(join(cart, "n.txt")); changes.trees.open(); const opened = changes.show(); while (!changes.trees.turn?.root) await new Promise((done) => setTimeout(done, 2)); await new Promise((done) => setTimeout(done, 5)); go(); listed = null;
  await first; is(await opened, cart); is(files.trees.place().cwd, cart);
});

test("two panels that come back together choose again", async () => {
  const r = repository(), cart = r.tree("cart"), o = repository(), at = { cwd: r.dir }, a = panel(at), b = panel(at);
  is(await a.show(), r.dir); is(await b.show(), r.dir);
  at.cwd = o.dir; await Promise.all([a.show(), b.show()]); r.write(join(cart, "n.txt"));
  const now = Date.now; Date.now = () => now() + 60000;
  try {
    at.cwd = r.dir;
    // Both are drawn before either of them asks.
    a.trees.place(); b.trees.place();
    const both = await Promise.all([a.show(), b.show()]);
    for (const p of [a, b]) is(p.trees.place().cwd, cart);
    is(both[1], cart);
  } finally { Date.now = now; }
});

test("Git is asked once for both, on the machine of the folder, and not again before it is time", async () => {
  const r = repository(), at = { cwd: r.dir, on: "devbox" }; r.tree("cart");
  const { Worktrees } = load(), a = panel(at, Worktrees), b = panel(at, load().Worktrees);
  await Promise.all([a.show(), b.show()]);
  expect(asked.map(({ cwd, on }) => [plain(cwd), on])).toEqual([[plain(r.dir), "devbox"]]);
  a.trees.look(a.cx); b.trees.look(b.cx);
  expect(asked.length).toBe(1);
  // What is known of a machine stays while it is away.
  broken = true; await a.again();
  expect([asked.length, a.trees.trees.length]).toEqual([2, 2]);
});

// The same rules in any order, on a clock and a Git of its own: two panels that ask as Repo and Files do, and a
// person and an agent who do what they like. `WORKTREE_ORDERS` tries more; a failure names its seed.
async function anyOrder(seed: number, steps = 40) {
  let state = seed * 2654435761 >>> 0, now = 1.7e12, order = 0;
  const random = () => { state = state + 0x6d2b79f5 >>> 0; let t = Math.imul(state ^ state >>> 15, 1 | state); t = t + Math.imul(t ^ t >>> 7, 61 | t) ^ t; return ((t ^ t >>> 14) >>> 0) / 4294967296; };
  const chance = (p: number) => random() < p, one = <T>(all: T[]): T => all[Math.floor(random() * all.length)];
  const LOADING = "…", timers: { at: number, order: number, go: () => void }[] = [], shared = {}, log: string[] = [];
  const after = (ms: number) => new Promise<void>((go) => { timers.push({ at: now + ms, order: order++, go }); });
  const calm = async () => { for (let i = 0; i < 40; i++) await null; };
  const fail = (what: string): never => { throw new Error(`seed ${seed}: ${what}\n${log.slice(-25).join("\n")}`); };

  // Git: what is there now, and how long an answer takes.
  type Tree = { path: string, files: number, commits: number, time: number };
  const day = 86400, seconds = () => Math.floor(now / 1000);
  const tree = (path: string): Tree => ({ path, files: 0, commits: 0, time: seconds() - 9 * day });
  const world = new Map<string, Tree[]>([["/a", [tree("/a"), tree("/a-cart"), tree("/a/.trees/login")]], ["/b", [tree("/b"), tree("/b-one")]], ["/a/nested", [tree("/a/nested")]]]);
  const inside = (path: string) => [...world].flatMap(([repo, trees]) => trees.map((t) => ({ repo, t }))).filter(({ t }) => `${path}/`.startsWith(`${t.path}/`)).sort((a, b) => b.t.path.length - a.t.path.length)[0];
  const removed = new Set<string>(); // A folder below another one is still what was shown when it is gone.
  let slow = "", late = 0, runs: { repo: string, at: number }[] = [];
  const git = async (copy: any, args: string[], cwd: string) => {
    const found = inside(cwd), scan = args[0] !== "rev-parse";
    if (scan && found) runs.push({ repo: found.repo, at: now });
    const trees = found && world.get(found.repo)!;
    const out = !found ? "" : scan ? `${trees!.map((t) => `worktree ${t.path}\nHEAD 1234567890\nbranch refs/heads/${t.path.split("/").pop()}\n`).join("\n")}\n=\n${trees!.map((t) => `${t.files} ${t.commits} ${t.time} ${t.path}\n`).join("")}` : `${found.t.path}\n${found.t === trees![0] ? `${found.repo}/.git` : `${found.repo}/.git/worktrees/${found.t.path.split("/").pop()}`}\n`;
    await after(slow === "both" || slow === (scan ? "list" : "root") ? 100 + random() * 6000 : 5 + random() * 60);
    if (copy.closed) await new Promise(() => {});
    return { code: found ? 0 : 128, stdout: out, stderr: "" };
  };

  // A panel, as Repo and Files are one: refresh, ready, place; every half second a tick, every ten a poll.
  const front = { cwd: "/a", on: null, since: now };
  const open = (name: string, page = false) => {
    const copy: any = { name, page, closed: false, hidden: false, away: false, pin: { ...front }, visit: { at: now, shown: undefined } };
    const cx: any = {
      sleep: async (ms: number) => { await after(ms); if (copy.closed) await new Promise(() => {}); },
      spawn(task: any) { let over = false; task(cx).then(() => { over = true; }, (e: any) => { over = true; copy.error = e; }); return { is_done: () => over || copy.closed }; },
    };
    const { Worktrees } = new Function("exec", "globalThis", "Date", `${code}\nreturn { Worktrees };`)((_: string, args: string[], { cwd }: any) => git(copy, args, cwd), shared, { now: () => now });
    copy.cx = cx; copy.trees = new Worktrees(page ? () => copy.pin : () => ({ ...front }));
    const place = () => copy.trees.place(page), key = () => JSON.stringify(place());
    copy.screen = () => { if (copy.trees.waiting) return LOADING; const { cwd } = place(); return [...removed].find((path) => `${cwd}/`.startsWith(`${path}/`)) ?? inside(cwd)?.t.path ?? null; };
    copy.refresh = (force = false) => {
      const { cwd } = place(), next = key();
      if (next !== copy.context?.key) { copy.context = { key: next }; copy.loading = false; }
      const context = copy.context, current = () => copy.context === context && key() === context.key;
      if (copy.loading) { context.again ||= force; return; }
      context.again = false; context.poll = now + 10000; copy.loading = true;
      cx.spawn(async () => {
        try {
          await copy.trees.ready(cx);
          if (!current()) return;
          const top = await git(copy, ["rev-parse"], cwd);
          if (current() && top.code === 0) copy.trees.found(cwd, top.stdout.split("\n")[0]);
        } finally { if (copy.context === context) copy.loading = false; }
      });
    };
    // Drawn at once when it is there again, and seen by the next tick else.
    copy.unfold = () => { if (copy.away && !copy.hidden) { copy.context.again = true; if (!page) copy.trees.back(); } copy.away = copy.hidden; };
    copy.tick = () => {
      copy.unfold();
      if (copy.hidden) return;
      copy.trees.look(cx);
      if (key() !== copy.context.key || !copy.loading && (copy.context.again || now >= copy.context.poll)) copy.refresh();
    };
    copy.refresh();
    cx.spawn(async () => { for (;;) { await cx.sleep(500); copy.tick(); } });
    return copy;
  };
  const panels = [open("files"), open("changes", chance(0.5))];
  const seen = () => panels.filter((p) => !p.hidden), about = (p: any) => inside((p.page ? p.pin : front).cwd);

  const picked = new Map<string, string>(), pickedAt = new Map<string, number>(), unsure = new Set<string>(), something = (path?: string) => { const t = path && inside(path)?.t; return Boolean(t && t.path === path && (t.files || t.commits)); };
  // What must hold at every moment: a visit starts with what a person did, shows that it loads until it is decided, and what
  // it shows then stays, whatever Git says later.
  const last = { pick: "", picked: 0, open: "", opened: 0 }, SOON = 1500 + 600, lost = new Map<any, number>();
  let idle = 0;
  // Opened, and hidden or elsewhere before that was decided: it is decided now.
  const resumed = () => { if (panels[1].trees.due === "open") Object.assign(last, { open: about(panels[1])?.t.path, opened: now }); };
  const visit = (p: any) => { p.visit = { at: now, shown: undefined }; };
  const check = () => {
    for (const p of panels) {
      if (p.error) fail(`${p.name} threw ${p.error}`);
      if (p.hidden) { lost.delete(p); continue; }
      const is = p.screen(), { visit } = p, was = visit.shown, at = about(p), root = at?.t.path;
      if (is !== p.before) { log.push(`${((now - 1.7e12) / 1000).toFixed(1)}   ${p.name}: ${p.before} -> ${is}`); p.before = is; }
      if (is === LOADING) {
        // A folder that turns out to be in another repository, below the one that was shown, is a visit of its own.
        if (was !== undefined && inside(was!)?.repo === at?.repo) fail(`${p.name} loads again after it showed ${was}`);
        if (now - visit.at > SOON && was === undefined) fail(`${p.name} only loads`);
        continue;
      }
      // Another repository below the shown one is known as that when Git says so, and then it is a visit of its own.
      if (at && p.trees.at?.root && inside(p.trees.at.root)?.repo !== at.repo && `${at.t.path}/`.startsWith(`${p.trees.at.root}/`)) { visit.shown = undefined; continue; }
      visit.shown = is;
      if (was !== undefined && is !== was) {
        const chose = last.pick === is && last.picked === now, opened = last.open === root && now - last.opened <= SOON;
        if (!chose && !opened && !removed.has(was) && inside(was!)?.repo === at?.repo) fail(`${p.name} moved from ${was} to ${is} by itself`);
      }
      // A removed one is left soon; a slow Git is asked less often.
      if (at && is && removed.has(is)) {
        if (!lost.has(p)) lost.set(p, now);
        else if (now - lost.get(p)! > (now < late + 40000 || slow ? 60000 : 16000)) fail(`${p.name} still shows ${is}`);
      } else lost.delete(p);
    }
  };
  const run = async (ms: number) => {
    const end = now + ms;
    for (;;) {
      await calm(); check();
      const next = timers.sort((a, b) => a.at - b.at || a.order - b.order)[0];
      if (!next || next.at > end) break;
      timers.shift(); now = Math.max(now, next.at); next.go();
    }
    now = end;
  };
  // The rules in the issue's words. `picked` is what the person chose last in this repository.
  // A panel arrived where the chosen one has nothing just now: whether it chose again depends on the other panel and on Git.
  const arrives = (path: string) => { const root = inside(path)?.t.path; if (root && picked.has(root) && !something(picked.get(root))) unsure.add(root); };
  const ruled = (root: string, repo: string, since: number) => {
    const trees = world.get(repo)!, own = trees.find((t) => t.path === root)!;
    // Who works beside the main checkout is shown that, unless the person chose since they came to them.
    if (own !== trees[0] && pickedAt.get(root)! < since) picked.delete(root);
    const choice = trees.find((t) => t.path === picked.get(root)), others = trees.filter((t) => t !== trees[0] && (t.files || t.commits && seconds() - t.time < day));
    if (choice && (choice.files || choice.commits)) return choice.path;
    if (own.files || own.commits || own !== trees[0]) return root;
    return others.length === 1 ? others[0].path : root;
  };
  const event = (what: string) => { log.push(`${((now - 1.7e12) / 1000).toFixed(1)} ${what} | ${panels.map((p) => `${p.name}${p.page ? "*" : ""}${p.hidden ? "-" : ""}=${p.trees.place(p.page).cwd}`).join(" ")}`); };

  await run(chance(0.5) ? 3000 : random() * 300);
  for (let i = 0; i < steps; i++) {
    const kind = random(), files = panels[0], changes = panels[1];
    if (kind < 0.2) { // An agent works.
      const t = one([...world.values()].flat()), how = one(["files", "clean", "commit", "old"]);
      if (how === "files") t.files = 1 + Math.floor(random() * 5); else if (how === "clean") t.files = t.commits = 0; else { t.files = 0; t.commits++; t.time = seconds() - (how === "old" ? 3 * day : 0); }
      event(`${how} in ${t.path}`);
      for (const p of panels) if (p.trees.waiting) arrives(about(p)?.t.path ?? "");
    } else if (kind < 0.27) { // A worktree goes, or comes.
      const trees = world.get(one(["/a", "/b"]))!, in_front = [front.cwd, changes.pin.cwd].map((path) => inside(path)?.t), gone = trees.slice(1).filter((t) => !in_front.includes(t));
      if (gone.length && chance(0.6)) { const t = one(gone); trees.splice(trees.indexOf(t), 1); removed.add(t.path); for (const [root, path] of picked) if (path === t.path) picked.delete(root); event(`remove ${t.path}`); }
      else { const path = `${trees[0].path}-t${i}`; trees.push({ ...tree(path), files: chance(0.5) ? 1 : 0 }); event(`add ${path}`); }
    } else if (kind < 0.42) { // The folder in front moves. Inside of one worktree that is no reason for anything.
      const all = [...world.values()].flat().map((t) => t.path), before = inside(front.cwd)?.t;
      // The person goes to another agent, from the page too, which gives way; or the agent itself goes there.
      const other = chance(0.6); if (other && changes.page) changes.hidden = true;
      front.cwd = chance(0.4) ? `${inside(front.cwd)?.t.path ?? "/a"}${one(["", "/src", "/lib/deep"])}` : chance(0.08) ? "/nowhere" : `${one(all)}${one(["", "", "/src"])}`;
      if (other) front.since = now;
      event(`cd ${front.cwd}${other ? " with another agent" : ""}`); arrives(front.cwd);
      // One that still loads starts over, and so does one that Git didn't say yet what is one worktree.
      for (const p of panels) if (!p.page && (other || inside(front.cwd)?.t !== before || p.screen() === LOADING)) visit(p);
      if (!changes.page) resumed();
    } else if (kind < 0.57) { // Changes is opened.
      const sure = !slow && chance(0.7);
      if (sure) await run(Math.max(300, late - now)); // No answer from before.
      changes.hidden = false; changes.unfold(); if (changes.page) changes.pin = { ...front };
      const at = about(changes), want = at && ruled(at.t.path, at.repo, (changes.page ? changes.pin : front).since), known = at && !(unsure.has(at.t.path) && something(picked.get(at.t.path)));
      if (at && sure && !something(picked.get(at.t.path))) { picked.delete(at.t.path); unsure.delete(at.t.path); }
      if (!sure) arrives(front.cwd);
      event("open"); changes.trees.open(); changes.refresh(true); visit(changes); Object.assign(last, { open: at?.t.path, opened: now });
      if (sure && at) { await run(2400); if (known && changes.screen() !== want) fail(`opened on ${changes.screen()}, not on ${want}`); }
    } else if (kind < 0.67) { // The person picks one.
      const p = one(seen().length ? seen() : panels), all = p.hidden ? [] : p.trees.trees;
      if (all.length) { const t = one(all) as any, root = p.trees.repo.root; if (inside(t.path)?.t.path === t.path && about(p)?.t.path === root) { event(`pick ${t.path} in ${p.name}`); p.trees.pick(t.path); p.refresh(true); Object.assign(last, { pick: t.path, picked: now }); picked.set(root, t.path); pickedAt.set(root, now); unsure.delete(root); if (p.screen() !== t.path) fail(`picked ${t.path}, shows ${p.screen()}`); } }
    } else if (kind < 0.8) { const p = one(panels); p.hidden = !p.hidden; event(`${p.hidden ? "hide" : "show"} ${p.name}`); if (!p.hidden) {
        // The page is about the agent that is the current one by now.
        if (p.page && (p.pin.since !== front.since || p.pin.cwd !== front.cwd)) { p.pin = { ...front }; p.trees.open(); }
        resumed(); p.tick(); visit(p);
      } arrives(front.cwd); }
    else if (kind < 0.85) { const p = one(panels), n = panels.indexOf(p); p.closed = true; panels[n] = open(p.name, p.page); event(`new copy of ${p.name}`); arrives(front.cwd); }
    else if (kind < 0.92) { slow = slow ? "" : one(["root", "list", "both"]); late = now + 9000; event(slow ? `slow ${slow}` : "fast"); }
    else { // Nothing happens, for long.
      await run(Math.max(slow ? 9000 : 3500, late - now)); const from = now, asked = runs.length, visible = seen().length; event("quiet"); await run(40000);
      const mine = runs.slice(asked);
      if (!visible && mine.length) fail(`Git ran ${mine.length} times for nobody`);
      for (const repo of world.keys()) { const n = mine.filter((r) => r.repo === repo).length; if (n > 2 * (now - from) / 10000 + 2) fail(`Git ran ${n} times in ${repo}`); }
      const [a, b] = panels; idle++;
      if (!a.hidden && !b.hidden && about(a)?.t === about(b)?.t && a.screen() !== b.screen() && ![a, b].some((p) => p.trees.at?.over)) fail(`${a.screen()} and ${b.screen()} at once`);
      for (const p of seen()) for (const t of p.trees.trees) { const is = inside(t.path)?.t; if (!slow && is?.path === t.path && is.files !== t.files) fail(`${p.name} says ${t.files} files in ${t.path}, there are ${is.files}`); }
    }
    await run(chance(0.3) ? random() * 100 : chance(0.5) ? random() * 3000 : random() * 15000);
  }
  for (const p of panels) p.closed = true;
  return idle;
}
test("in any order nothing moves by itself, and an opened page follows the rules", async () => {
  let idle = 0;
  const from = Number(process.env.WORKTREE_SEED ?? 1), orders = Number(process.env.WORKTREE_ORDERS ?? 150);
  for (let seed = from; seed < from + orders; seed++) idle += await anyOrder(seed);
  expect(idle).toBeGreaterThanOrEqual(orders > 10 ? orders : 0);
}, 600000);
