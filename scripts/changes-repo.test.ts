import { afterAll, describe, expect, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { chunkPath, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy } from "../defaults/mods/changes/diff.js";
import { giveSeen, isViewed, readReview, tick } from "../defaults/mods/changes/review.js";

// The panel's git loading, against real repositories.
const dirs: string[] = [];
afterAll(() => { for (const dir of dirs) rmSync(dir, { recursive: true, force: true }); });

const env = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_NOSYSTEM: "1" };
const source = readFileSync(new URL("../defaults/mods/changes/repo.js", import.meta.url), "utf8")
  .replace(/^import .*;\n/gm, "").replace("export class Repo", "return class Repo").replace("export function", "function");

function setup(commit: Record<string, string> | null = { "a.txt": "one\ntwo\nthree\n" }) {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "changes-repo-")));
  dirs.push(dir);
  const git = (...args: string[]) => execFileSync("git", ["-c", "user.name=t", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false", ...args], { cwd: dir, env, stdio: "pipe" }).toString();
  const write = (path: string, text: string) => { mkdirSync(dirname(join(dir, path)), { recursive: true }); writeFileSync(join(dir, path), text); };
  git("init", "-q", "-b", "main");
  if (commit) {
    for (const [path, text] of Object.entries(commit)) write(path, text);
    git("add", "-A"); git("commit", "-qm", "start");
  }
  const asked: string[][] = [], reads: string[] = [], refuse = { diff: (_args: string[]) => false }, extra = { cut: (_args: string[]) => 0 };
  const Repo = new Function("spaces", "panes", "focused", "exec", "readTextFile", "watchFolder", "window", "globalThis", "chunkPath", "newFile", "order", "parseFile", "patchOf", "replaced", "splitDiff", "tidy", "writeTextFile", source)(
    () => [], () => [], () => null,
    async (command: string, args: string[], { cwd }: { cwd: string }) => {
      asked.push(args);
      if (args.includes("diff") && refuse.diff(args)) throw new Error("output exceeds 8 MiB");
      const r = spawnSync(command, args, { cwd, env: { ...env, GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com" }, maxBuffer: 1 << 26 });
      // What the app does with a long answer: it keeps the first 8 MiB and says nothing.
      const cut = args.includes("diff") ? extra.cut(args) : 0;
      return { code: r.status, stdout: cut ? `${r.stdout.toString().slice(0, 40)}${"é".repeat(cut / 2)}` : r.stdout.toString(), stderr: r.stderr.toString() };
    },
    async (path: string) => { reads.push(path); const text = readFileSync(path); if (text.length > 1 << 20) throw new Error("Text file exceeds 1 MiB"); return text.toString(); },
    () => Object.assign(new Promise(() => {}), { cancel() {} }), () => ({ active: true }), {}, chunkPath, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy, async (path: string, text: string) => writeFileSync(path, text));
  const tasks: Promise<unknown>[] = [];
  const cx = {
    timer: { every() {} }, sleep: () => new Promise<void>((done) => setTimeout(done)),
    spawn(task: (cx: unknown) => Promise<unknown>) { let over = false; const run = task(cx).finally(() => { over = true; }); tasks.push(run); return { is_done: () => over }; },
  };
  const at = { cwd: dir };
  const kept = { review: readReview(null) as any };
  const repo = new Repo(() => ({ cwd: at.cwd, on: null }), () => {}, { seen: () => kept.review.seen });
  const load = async () => { repo.refresh(cx, true); for (let i = 0; i < 400 && (repo.loading || repo.busy); i++) await new Promise((done) => setTimeout(done, 5)); if (repo.error) throw new Error(repo.error); return repo.files; };
  const all = () => repo.files.map((f: any) => [f.path, f.status, f.add, f.del, f.note]);
  return { at, kept, dir, git, write, repo, load, all, asked, reads, refuse, cx, set cut(cut: (args: string[]) => number) { extra.cut = cut; } };
}
const texts = (file: any) => file.hunks.flatMap((h: any) => h.lines.map((l: any) => l.kind + l.text));

test("every kind of change is one list: edited, staged, new, deleted, binary, odd names", async () => {
  const h = setup({ "a.txt": "one\ntwo\n", "gone.txt": "x\n", "p.png": "\0a", "moved.txt": "same\nsame\n" });
  h.write("a.txt", "one\n2\n"); h.git("add", "a.txt"); h.write("a.txt", "one\n2\nthree\n");
  h.git("rm", "-q", "gone.txt"); h.git("mv", "moved.txt", "to.txt"); h.write("p.png", "\0b");
  h.write('dir/new "é".txt', "hi\n"); h.write("empty.rs", "");
  await h.load();
  expect(h.all()).toEqual([
    ["empty.rs", "A", 0, 0, undefined], ["a.txt", "M", 2, 1, undefined], ['dir/new "é".txt', "A", 1, 0, undefined], ["gone.txt", "D", 0, 1, undefined],
    ["moved.txt", "D", 0, 2, undefined], ["p.png", "M", 0, 0, undefined], ["to.txt", "A", 2, 0, undefined],
  ]);
  expect(texts(h.repo.files[1])).toEqual([" one", "-two", "+2", "+three"]);
});

test("a repository without a commit shows its files as added", async () => {
  const h = setup(null);
  h.write("staged.txt", "a\n"); h.git("add", "-A"); h.write("staged.txt", "a\nb\n"); h.write("loose.txt", "c\n");
  await h.load();
  expect(h.all()).toEqual([["loose.txt", "A", 1, 0, undefined], ["staged.txt", "A", 2, 0, undefined]]);
});

test("the person's git settings do not change what is read", async () => {
  const h = setup();
  for (const [key, value] of [["diff.noprefix", "true"], ["diff.mnemonicPrefix", "true"], ["color.ui", "always"], ["diff.context", "0"], ["diff.renames", "copies"], ["diff.external", "false"], ["diff.relative", "true"], ["diff.suppressBlankEmpty", "true"]]) h.git("config", key, value);
  h.write("a.txt", "one\ntwo\n3\n");
  await h.load();
  expect(texts(h.repo.files[0])).toEqual([" one", " two", "-three", "+3"]);
});

test("a conflict is marked, and nothing can be committed until it is gone", async () => {
  const h = setup();
  h.git("checkout", "-qb", "other"); h.write("a.txt", "one\nTHEIRS\nthree\n"); h.git("commit", "-qam", "theirs");
  h.git("checkout", "-q", "main"); h.write("a.txt", "one\nOURS\nthree\n"); h.git("commit", "-qam", "ours");
  try { h.git("merge", "other"); } catch {}
  await h.load();
  expect(h.repo.files.map((f: any) => [f.path, f.status])).toEqual([["a.txt", "U"]]);
  expect(h.repo.conflicts).toBe(true);
  expect(await h.repo.commit("no", h.cx)).toBe("");
  expect(h.git("log", "-1", "--format=%s").trim()).toBe("ours");
});

test("a conflict past the files that are listed still stops a commit", async () => {
  const h = setup({ "zz.txt": "a\n" });
  h.git("checkout", "-qb", "other"); h.write("zz.txt", "theirs\n"); h.git("commit", "-qam", "theirs");
  h.git("checkout", "-q", "main"); h.write("zz.txt", "ours\n"); h.git("commit", "-qam", "ours");
  try { h.git("merge", "other"); } catch {}
  for (let i = 0; i < 1001; i++) h.write(`a${i}.txt`, "");
  h.git("add", "a*.txt");
  await h.load();
  expect([h.repo.limited, h.repo.files.length, h.repo.files.some((f: any) => f.conflict)]).toEqual([true, 1000, false]);
  h.asked.length = 0;
  expect(await h.repo.commit("no", h.cx)).toBe("");
  expect(h.asked).toEqual([]);
}, 60000);

test("when the whole diff is too big, each file is asked for alone and one that is still too big says so", async () => {
  const h = setup({ "a.txt": "a\n", "b*.txt": "b\n", "big.txt": "c\n" });
  for (const name of ["a.txt", "b*.txt", "big.txt"]) h.write(name, "new\n");
  h.refuse.diff = (args) => !args.includes("--") || args.at(-1)!.endsWith("big.txt");
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 1, 1, undefined], ["b*.txt", "M", 1, 1, undefined], ["big.txt", "M", 0, 0, "Too large or unreadable to show"]]);
});

test("a diff cut off at the 8 MiB a command may answer is read file by file", async () => {
  const h = setup({ "a.txt": "a\n", "z.txt": "z\n" });
  h.write("a.txt", "é".repeat(1000) + "\n"); h.write("z.txt", "new\n");
  h.cut = (args) => args.includes("--") ? 0 : 1 << 23;
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 1, 1, undefined], ["z.txt", "M", 1, 1, undefined]]);
  h.cut = (args) => !args.includes("--") || args.at(-1)!.endsWith("a.txt") ? 1 << 23 : 0;
  h.write("a.txt", "b\n");
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 0, 0, "Too large or unreadable to show"], ["z.txt", "M", 1, 1, undefined]]);
});

test("a file too large to read, and a repository inside this one, are still listed", async () => {
  const h = setup();
  h.write("huge.txt", "x".repeat((1 << 20) + 1)); h.write("inner/x.txt", "x\n");
  execFileSync("git", ["init", "-q"], { cwd: join(h.dir, "inner"), env });
  await h.load();
  expect(h.all()).toEqual([["inner/", "A", 0, 0, "Another repository"], ["huge.txt", "A", 0, 0, "Too large or unreadable to show"]]);
});

test("files that did not change keep their object and are not read again", async () => {
  const h = setup();
  h.write("a.txt", "one\n2\nthree\n"); h.write("new.txt", "n\n"); h.write("other.txt", "o\n");
  const [a, , other] = await h.load();
  h.write("new.txt", "n\nn\n"); h.reads.length = 0;
  const [a2, fresh, other2] = await h.load();
  expect(a2).toBe(a); expect(other2).toBe(other);
  expect(fresh.add).toBe(2);
  expect(h.reads).toEqual([`${h.dir}/new.txt`]);
});

test("opened code stays open, and is current, after the file is edited", async () => {
  const lines = Array.from({ length: 40 }, (_, i) => `line ${i + 1}`), h = setup({ "a.txt": `${lines.join("\n")}\n` });
  h.write("a.txt", `${lines.with(29, "changed").join("\n")}\n`);
  const [file] = await h.load();
  expect(await h.repo.openGap(file, 1, 26)).toBe(true);
  h.write("a.txt", `${lines.with(29, "changed").with(4, "edited").join("\n")}\n`);
  const [after] = await h.load();
  expect(after).not.toBe(file);
  expect(after.opened).toEqual([[1, 26]]);
  expect(after.full[4]).toBe("edited");
});

test("a commit takes everything, and says why when git refuses", async () => {
  const h = setup();
  h.write("a.txt", "x\n"); h.write("new.txt", "y\n");
  await h.load();
  expect(await h.repo.commit("both", h.cx)).toBe(null);
  expect(h.git("show", "--stat", "--format=%s")).toContain("2 files changed");
  h.write("a.txt", "z\n");
  await h.load();
  h.write(".git/hooks/pre-commit", "#!/bin/sh\necho not today >&2\nexit 1\n");
  execFileSync("chmod", ["+x", join(h.dir, ".git/hooks/pre-commit")]);
  expect(await h.repo.commit("no", h.cx)).toBe("Commit failed: not today");
});

test("reading never writes to the repository", async () => {
  const h = setup();
  h.write("a.txt", "x\n");
  const index = readFileSync(join(h.dir, ".git/index"));
  await h.load();
  expect(readFileSync(join(h.dir, ".git/index"))).toEqual(index);
  expect(h.git("count-objects").trim()).toStartWith("3 objects");
});

test("a file removed from git and written again is one edited file", async () => {
  const h = setup({ "a.txt": "old\nsame\n", "b.txt": "b\n" });
  h.git("rm", "-q", "a.txt"); h.write("a.txt", "new\nsame\n");
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 2, 2, undefined]]);
  expect(texts(h.repo.files[0])).toEqual(["-old", "-same", "+new", "+same"]);
});

test("a file that became a link is one file too, and is not read as new on every refresh", async () => {
  const h = setup();
  rmSync(join(h.dir, "a.txt")); symlinkSync("elsewhere", join(h.dir, "a.txt"));
  const [file, ...rest] = await h.load();
  expect(rest).toEqual([]);
  expect(texts(file)).toEqual(["-one", "-two", "-three", "+elsewhere"]);
  expect((await h.load())[0]).toBe(file);
});

test("a folder in the same repository keeps what is on screen while it loads; another repository does not", async () => {
  const h = setup({ "sub/a.txt": "a\n" }), other = setup();
  h.write("sub/a.txt", "b\n");
  const files = await h.load(), root = h.repo.root;
  h.at.cwd = join(h.dir, "sub");
  h.repo.refresh(h.cx);
  expect([h.repo.root, h.repo.files]).toEqual([root, files]);
  h.at.cwd = other.dir;
  h.repo.refresh(h.cx);
  expect([h.repo.root, h.repo.files]).toEqual([null, []]);
});

test("a load that was left behind leaves the next one's files alone", async () => {
  const h = setup({ "a.txt": "a\n" });
  h.write("a.txt", "b\n"); h.write("inner/x", "x"); execFileSync("git", ["init", "-q"], { cwd: join(h.dir, "inner"), env });
  await h.load();
  const cache = h.repo.cache;
  let calls = 0;
  const git = async (args: string[]) => { const r = spawnSync("git", args, { cwd: h.dir, env }); return { code: r.status, stdout: r.stdout.toString(), stderr: "" }; };
  // Stops being current while the last notes are written.
  expect(await h.repo.load(h.dir, null, [{ xy: " M", path: "a.txt" }, { xy: "DD", path: "lost.txt" }], git, h.cx, () => ++calls < 4)).toBe(null);
  expect(h.repo.cache).toBe(cache);
});

describe("what is new since the last look", () => {
  const give = async (r: any, now = 5) => { await r.repo.remember(r.repo.files); r.kept.review = giveSeen(r.kept.review, r.repo.files, { head: r.repo.head, now, all: r.repo.view !== "new" }); };
  const shown = (r: any) => r.repo.files.map((f: any) => [f.path, ...texts(f)]);

  test("only what the agent did after the comments, also once it committed", async () => {
    const r = setup({ "a.txt": "one\ntwo\nthree\n", "b.txt": "b\n" });
    r.write("a.txt", "one\nTWO\nthree\n"); r.write("new.txt", "n1\n"); r.write("b.txt", "B\n");
    await r.load(); await give(r);
    r.repo.open(r.cx); await r.load();
    expect([r.repo.view, r.repo.counts.new]).toEqual(["uncommitted", 0]);
    r.write("a.txt", "one\nTWO\nTHREE\n"); r.write("new.txt", "n1\nn2\n"); r.write("later.txt", "x\n");
    r.repo.open(r.cx); await r.load();
    expect(r.repo.view).toBe("new");
    expect(shown(r)).toEqual([["a.txt", " one", " TWO", "-three", "+THREE"], ["later.txt", "+x"], ["new.txt", " n1", "+n2"]]);
    r.git("add", "-A"); r.git("commit", "-qm", "agent");
    await r.load();
    expect(shown(r).map((f: string[]) => f[0])).toEqual(["a.txt", "later.txt", "new.txt"]);
    expect(texts(r.repo.files[0])).toEqual([" one", " TWO", "-three", "+THREE"]);
    // Read: it is not new any more.
    r.kept.review = tick(r.kept.review, r.repo.files[0], true, { head: r.repo.head, now: 6 });
    await r.load();
    expect(r.repo.files.map((f: any) => f.path)).toEqual(["later.txt", "new.txt"]);
  });

  test("a removed file, one put back as it was, and one whose old text git lost", async () => {
    const r = setup({ "a.txt": "1\n", "b.txt": "1\n", "c.txt": "1\n" });
    r.write("a.txt", "2\n"); r.write("b.txt", "2\n"); r.write("c.txt", "2\n");
    await r.load(); r.kept.review = giveSeen(r.kept.review, r.repo.files, { head: r.repo.head, now: 5, all: true }); // Never stored.
    rmSync(join(r.dir, "a.txt")); r.write("b.txt", "1\n"); r.write("c.txt", "3\n");
    r.repo.open(r.cx); await r.load();
    expect(r.repo.files.map((f: any) => [f.path, f.status, ...texts(f)])).toEqual([["a.txt", "D", "-1"], ["b.txt", "M"], ["c.txt", "M", "-1", "+3"]]);
  });

  test("history the agent rewrote is said, and a lost commit offers nothing new", async () => {
    const r = setup();
    r.write("a.txt", "one\n"); r.git("commit", "-qam", "second"); r.write("a.txt", "1\n");
    await r.load(); await give(r);
    r.git("commit", "-q", "--amend", "-am", "again"); r.write("a.txt", "2\n");
    r.repo.open(r.cx); await r.load();
    expect([r.repo.view, r.repo.rewritten, texts(r.repo.files[0])]).toEqual(["new", true, ["-1", "+2"]]);
    r.kept.review.seen.head = "0".repeat(39) + "1";
    r.repo.open(r.cx); await r.load();
    expect([r.repo.view, r.repo.counts.new]).toEqual(["uncommitted", 0]);
  });

  test("ticked files alone: others are not called new", async () => {
    const r = setup({ "a.txt": "1\n", "b.txt": "1\n" });
    r.write("a.txt", "2\n"); r.write("b.txt", "2\n");
    await r.load();
    const [a] = r.repo.files; await r.repo.remember([a]); r.kept.review = tick(r.kept.review, a, true, { head: r.repo.head, now: 5 });
    expect(isViewed(r.kept.review, a)).toBe(true);
    r.write("b.txt", "3\n"); await r.load();
    expect([r.repo.view, r.repo.counts.new, isViewed(r.kept.review, r.repo.files[0])]).toEqual(["uncommitted", 0, true]);
    r.write("a.txt", "2\n3\n"); await r.load();
    expect([r.repo.counts.new, isViewed(r.kept.review, r.repo.files[0])]).toEqual([1, false]);
    r.repo.choose("new", r.cx); await r.load();
    expect(texts(r.repo.files[0])).toEqual([" 2", "+3"]);
    // Reading the rest makes the whole file read.
    r.kept.review = tick(r.kept.review, r.repo.files[0], true, { head: r.repo.head, now: 6 });
    r.repo.choose("uncommitted", r.cx); await r.load();
    expect(r.repo.files.map((f: any) => isViewed(r.kept.review, f))).toEqual([true, false]);
  });
});

describe("the whole branch", () => {
  test("shows committed and uncommitted work together, by itself when nothing is uncommitted", async () => {
    const r = setup();
    await r.load(); expect([r.repo.base, r.repo.counts.branch]).toEqual([null, 0]);
    r.git("switch", "-qc", "work"); r.write("a.txt", "one\nTWO\nthree\n"); r.write("b.txt", "b\n"); r.git("add", "-A"); r.git("commit", "-qm", "agent");
    r.repo.open(r.cx); await r.load();
    expect([r.repo.view, r.repo.base.name, r.repo.files.map((f: any) => [f.path, f.status])]).toEqual(["branch", "main", [["a.txt", "M"], ["b.txt", "A"]]]);
    r.write("a.txt", "ONE\nTWO\nthree\n"); r.write("c.txt", "c\n");
    r.repo.open(r.cx); await r.load();
    expect([r.repo.view, r.repo.counts]).toEqual(["uncommitted", { uncommitted: 2, new: 0, branch: 3 }]);
    r.repo.choose("branch", r.cx); await r.load();
    expect(texts(r.repo.files[0])).toEqual(["-one", "-two", "+ONE", "+TWO", " three"]);
    // Its ticks are its own: more is on screen than under Uncommitted.
    const whole = tick(readReview(null), r.repo.files[0], true, { head: r.repo.head, now: 1 });
    r.repo.choose("uncommitted", r.cx); await r.load();
    expect(isViewed(whole, r.repo.files[0])).toBe(false);
  });
});

describe("a tick names what was on screen", () => {
  test("a file that can't be read can't be ticked, unless git can still tell it apart", async () => {
    const r = setup({ "big.txt": "1\n", "a.txt": "1\n" });
    r.write("big.txt", "2\n"); r.write("a.txt", "2\n"); r.write("huge.txt", "x".repeat((1 << 20) + 1));
    r.refuse.diff = (args) => !args.includes("--name-status") && (!args.some((a) => a.startsWith(":(literal)")) || args.includes(":(literal)big.txt"));
    await r.load();
    const [a, big, huge] = r.repo.files;
    expect([a.hash !== "", big.note, big.hash, huge.note, huge.hash !== ""]).toEqual([true, "Too large or unreadable to show", "", "Too large or unreadable to show", true]);
    expect(tick(readReview(null), big, true, { head: r.repo.head, now: 1 })).toEqual(readReview(null));
    const ticked = tick(readReview(null), huge, true, { head: r.repo.head, now: 1 });
    r.write("huge.txt", "y".repeat((1 << 20) + 1)); await r.load();
    expect(isViewed(ticked, r.repo.files[2])).toBe(false);
  });
  test("a change of mode or content on either side takes it away", async () => {
    const r = setup();
    r.write("a.txt", "one\n"); await r.load();
    const ticked = tick(readReview(null), r.repo.files[0], true, { head: r.repo.head, now: 1 });
    r.git("commit", "-qam", "x"); r.write("a.txt", "one\ntwo\n"); await r.load();
    expect(isViewed(ticked, r.repo.files[0])).toBe(false);
  });
});

describe("committing only what was viewed", () => {
  const log = (r: any) => r.git("show", "--name-status", "--format=%s", "HEAD").trim().split("\n").filter(Boolean);
  test("takes those files as they are on screen, and leaves the rest and what is staged alone", async () => {
    const r = setup({ "a.txt": "1\n", "b.txt": "1\n", "gone.txt": "1\n", "s.txt": "1\n", "rm.txt": "1\n" });
    r.write("a.txt", "2\n"); r.write("b.txt", "2\n"); r.write("n [x].txt", "n\n"); r.write("other.txt", "o\n"); r.write("s.txt", "2\n"); r.git("add", "s.txt"); rmSync(join(r.dir, "gone.txt")); r.git("rm", "-q", "rm.txt");
    await r.load();
    const pick = r.repo.files.filter((f: any) => ["a.txt", "n [x].txt", "gone.txt", "rm.txt"].includes(f.path));
    expect(await r.repo.commit("mine", r.cx, pick)).toBe(null);
    expect(log(r)).toEqual(["mine", "M\ta.txt", "D\tgone.txt", "A\tn [x].txt", "D\trm.txt"]);
    expect(r.git("status", "--porcelain").trimEnd().split("\n")).toEqual([" M b.txt", "M  s.txt", "?? other.txt"]);
  });
  test("stops when a file changed after it was read, or is partly staged, and leaves everything as it was", async () => {
    const r = setup({ "a.txt": "1\n", "p.txt": "1\n" });
    r.write("a.txt", "2\n"); r.write("n.txt", "n\n"); r.write("p.txt", "2\n"); r.git("add", "p.txt"); r.write("p.txt", "3\n");
    await r.load();
    const [a, n, p] = r.repo.files, before = r.git("status", "--porcelain");
    r.write("a.txt", "agent\n");
    expect(await r.repo.commit("x", r.cx, [a, n])).toBe("Commit failed: a.txt changed after you read it.");
    await r.load(); expect(await r.repo.commit("x", r.cx, [r.repo.files[2]])).toContain("p.txt is only partly staged");
    r.write("n.txt", "agent\n"); await r.load(); r.write("n.txt", "n\n");
    expect(await r.repo.commit("x", r.cx, [r.repo.files[1]])).toBe("Commit failed: n.txt changed after you read it.");
    expect([r.git("status", "--porcelain"), r.git("log", "--oneline").trim().split("\n").length]).toEqual([before, 1]);
  });
  test("a hook that refuses leaves a new file new", async () => {
    const r = setup();
    r.write("n.txt", "n\n"); r.write(".git/hooks/pre-commit", "#!/bin/sh\necho no >&2; exit 1\n"); execFileSync("chmod", ["+x", join(r.dir, ".git/hooks/pre-commit")]);
    await r.load();
    expect(await r.repo.commit("x", r.cx, r.repo.files)).toBe("Commit failed: no");
    expect(r.git("status", "--porcelain").trim()).toBe("?? n.txt");
  });
});

describe("undo", () => {
  const read = (r: any, path: string) => readFileSync(join(r.dir, path), "utf8");
  test("a file goes back, and comes back byte for byte: edited, new, removed, Windows line ends, no last newline", async () => {
    const first = { "a.txt": "1\n2\n3", "crlf.txt": "x\r\ny\r\n", "gone.txt": "g\n" }, r = setup(first);
    const now = { "a.txt": "1\n2\n4", "crlf.txt": "x\r\nY\r\nz\r\n", "n w.txt": "n\n" } as Record<string, string>;
    for (const [path, text] of Object.entries(now)) r.write(path, text);
    rmSync(join(r.dir, "gone.txt"));
    await r.load();
    for (const path of ["a.txt", "crlf.txt", "gone.txt", "n w.txt"]) {
      await r.load();
      const { patch, error } = await r.repo.undo(r.repo.files.find((f: any) => f.path === path), null, r.cx);
      expect(error).toBe(undefined);
      const back = (first as Record<string, string>)[path];
      if (back === undefined) expect(existsSync(join(r.dir, path))).toBe(false); else expect(read(r, path)).toBe(back);
      expect(await r.repo.redo(patch, r.cx)).toBe(null);
      if (now[path] === undefined) expect(existsSync(join(r.dir, path))).toBe(false); else expect(read(r, path)).toBe(now[path]);
    }
    expect(r.git("status", "--porcelain").includes("apollo-undo")).toBe(false);
  });
  test("one change of several, and the others stay", async () => {
    const r = setup({ "a.txt": "1\n2\n3\n4\n5\n6\n7" });
    r.write("a.txt", "1\nTWO\n3\n4\nnew\n5\n7!"); await r.load();
    const [file] = r.repo.files, line = file.hunks[0].lines.find((l: any) => l.text === "new"), { patch } = await r.repo.undo(file, line, r.cx);
    expect(read(r, "a.txt")).toBe("1\nTWO\n3\n4\n5\n7!");
    expect(await r.repo.redo(patch, r.cx)).toBe(null);
    expect(read(r, "a.txt")).toBe("1\nTWO\n3\n4\nnew\n5\n7!");
    await r.load();
    const two = r.repo.files[0].hunks[0].lines.find((l: any) => l.text === "2");
    await r.repo.undo(r.repo.files[0], two, r.cx); expect(read(r, "a.txt")).toBe("1\n2\n3\n4\nnew\n5\n7!");
    await r.load();
    const last = r.repo.files[0].hunks[0].lines.find((l: any) => l.text === "7!");
    await r.repo.undo(r.repo.files[0], last, r.cx); expect(read(r, "a.txt")).toBe("1\n2\n3\n4\nnew\n5\n6\n7");
  });
  test("nothing is touched once an agent wrote, or when part of it is staged", async () => {
    const r = setup({ "a.txt": "1\n2\n", "s.txt": "1\n" });
    r.write("a.txt", "1\nmine\n"); r.write("s.txt", "2\n"); r.git("add", "s.txt"); await r.load();
    const [a, s] = r.repo.files, line = a.hunks[0].lines.find((l: any) => l.text === "mine");
    r.write("a.txt", "1\nagent\n");
    for (const at of [null, line]) expect((await r.repo.undo(a, at, r.cx)).error).toContain("changed after you read it");
    expect(read(r, "a.txt")).toBe("1\nagent\n");
    await r.load(); expect((await r.repo.undo(r.repo.files[1], null, r.cx)).error).toContain("staged");
    const { patch } = await r.repo.undo(r.repo.files[0], null, r.cx); r.write("a.txt", "other\n");
    expect(await r.repo.redo(patch, r.cx)).toContain("Its change is saved in");
    expect(read(r, "a.txt")).toBe("other\n");
  });
  test("what is new since the last look goes back to that look", async () => {
    const r = setup({ "a.txt": "1\n2\n3\n" });
    r.write("a.txt", "1\nTWO\n3\n"); await r.load(); await r.repo.remember(r.repo.files); r.kept.review = giveSeen(r.kept.review, r.repo.files, { head: r.repo.head, now: 5, all: true });
    r.write("a.txt", "1\nTWO\n3\n4\n"); r.repo.open(r.cx); await r.load();
    expect((await r.repo.undo(r.repo.files[0], null, r.cx)).error).toBe(undefined);
    expect(read(r, "a.txt")).toBe("1\nTWO\n3\n");
  });
});
