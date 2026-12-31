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

let vm: any, asked: { cwd: string, on: string | null }[], hold: Promise<void> | null, broken: boolean;
beforeEach(() => { vm = {}; asked = []; hold = null; broken = false; });

const exec = async (command: string, args: string[], { cwd, on }: any) => {
  asked.push({ cwd, on });
  await hold;
  if (broken) throw new Error("the machine is away");
  const r = spawnSync(command, args, { cwd, env });
  return { code: r.status, stdout: r.stdout.toString(), stderr: r.stderr.toString() };
};
const load = () => new Function("exec", "globalThis", `${code}\nreturn { Worktrees, readTrees, choose, hasWork, hasChanges, same };`)(exec, vm);

function repository() {
  const top = realpathSync.native(mkdtempSync(join(tmpdir(), "changes trees-"))), dir = join(top, "storefront"); dirs.push(top); mkdirSync(dir);
  const git = (cwd: string, args: string[], more = {}) => execFileSync("git", ["-c", "commit.gpgsign=false", ...args], { cwd, env: { ...env, ...more }, stdio: "pipe" }).toString();
  const write = (path: string, text = "x\n") => { mkdirSync(dirname(path), { recursive: true }); writeFileSync(path, text); };
  git(dir, ["init", "-q", "-b", "main"]); write(join(dir, "a.txt")); mkdirSync(join(dir, "src")); write(join(dir, "src/b.txt")); git(dir, ["add", "-A"]); git(dir, ["commit", "-qm", "start"]);
  return {
    top, dir, git, write,
    tree(name: string, path = join(top, name)) { git(dir, ["worktree", "add", "-q", "-b", name, path]); return path; },
    commit(path: string, days = 0) { write(join(path, `c${Math.random()}.txt`)); git(path, ["add", "-A"]); const date = `${Math.floor(Date.now() / 1000) - days * 86400} +0000`; git(path, ["commit", "-qm", "work"], { GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date }); },
  };
}

// A panel that shows it, as Changes and Files do.
function panel(at: { cwd: string, on?: string | null }, Trees = load().Worktrees) {
  const cx: any = { sleep: (ms: number) => new Promise((done) => setTimeout(done, Math.min(ms, 5))), spawn(task: any) { let over = false; task(cx).finally(() => { over = true; }); return { is_done: () => over }; } };
  let drawn = 0;
  const trees = new Trees(() => ({ cwd: at.cwd, on: at.on ?? null }), () => { drawn++; });
  const again = async () => { trees.look(cx, true); while (trees.reading) await cx.sleep(5); await cx.sleep(5); };
  return { trees, cx, again, show: async () => { await trees.ready(cx); return trees.place().cwd; }, get drawn() { return drawn; } };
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
  const q = panel({ cwd: linked }); is(await q.show(), linked); expect(of(q)).toEqual([["new", 2, 0], ["linked", 0, 1]]);
  // A bare one says by its HEAD which branch is the main one.
  const b = repository(), bare = join(b.top, "bare.git"), dev = join(b.top, "dev"), work = join(b.top, "work");
  b.git(b.dir, ["branch", "-qm", "develop"]); b.git(b.top, ["clone", "-q", "--bare", b.dir, bare]);
  b.git(bare, ["worktree", "add", "-q", dev, "develop"]); b.git(bare, ["worktree", "add", "-q", "-b", "work", work]); b.commit(work);
  const s = panel({ cwd: dev }); is(await s.show(), dev); expect(of(s)).toEqual([["develop", 0, 0], ["work", 0, 1]]);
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
  const p = panel({ cwd: r.dir }), start = Date.now();
  is(await p.show(), r.dir);
  expect(Date.now() - start).toBeLessThan(5000);
  go(); hold = null; while (p.trees.reading) await p.cx.sleep(5); await p.cx.sleep(5);
  is(p.trees.place().cwd, r.dir);
  expect([p.trees.trees.length, p.drawn > 0]).toEqual([2, true]);
  // The same when it is opened again.
  hold = new Promise((done) => { go = done; }); p.trees.open(); is(await p.show(), r.dir);
  go(); hold = null; while (p.trees.reading) await p.cx.sleep(5); await p.cx.sleep(5);
  is(p.trees.place().cwd, r.dir);
  p.trees.open(); is(await p.show(), cart);
});

test("a slow answer is about its own repository, whoever asked and wherever the panels are by then", async () => {
  const r = repository(), cart = r.tree("cart"), o = repository(), other = o.tree("other"); r.write(join(cart, "n.txt")); o.write(join(other, "n.txt"));
  const slow = () => { let go!: () => void; hold = new Promise((done) => { go = done; }); return () => { go(); hold = null; }; };
  const rest = async (...all: any[]) => { for (const p of all) while (p.trees.reading) await p.cx.sleep(5); await all[0].cx.sleep(20); };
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
  changes.trees.place(); files.trees.back(); is(await files.show(), r.dir);
  // It is not any more. Drawing this one doesn't count.
  const now = Date.now; Date.now = () => now() + 5000;
  try { files.trees.place(); files.trees.back(); is(await files.show(), cart); } finally { Date.now = now; }
  // A new copy, long after.
  vm = {}; r.git(cart, ["stash", "-uq"]); const old = panel({ cwd: r.dir }); is(await old.show(), r.dir); r.git(cart, ["stash", "pop", "-q"]);
  Date.now = () => now() + 60000;
  try { const fresh = panel({ cwd: r.dir }); fresh.trees.place(); is(await fresh.show(), cart); } finally { Date.now = now; }
});

test("a late answer moves nothing later either, also below the root", async () => {
  const r = repository(), cart = r.tree("cart"); r.write(join(cart, "n.txt"));
  let go!: () => void; hold = new Promise((done) => { go = done; });
  const p = panel({ cwd: join(r.dir, "src") }); is(await p.show(), join(r.dir, "src"));
  go(); hold = null; while (p.trees.reading) await p.cx.sleep(5); await p.cx.sleep(20);
  // Every poll and every edit comes by here, alone and with others.
  for (let i = 0; i < 3; i++) { is(await p.show(), join(r.dir, "src")); await p.again(); }
  p.trees.open(); is(await p.show(), cart);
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
  expect(asked).toEqual([{ cwd: r.dir, on: "devbox" }]);
  a.trees.look(a.cx); b.trees.look(b.cx);
  expect(asked.length).toBe(1);
  // What is known of a machine stays while it is away.
  broken = true; await a.again();
  expect([asked.length, a.trees.trees.length]).toEqual([2, 2]);
});
