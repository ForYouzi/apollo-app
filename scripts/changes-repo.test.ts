import { afterAll, expect, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { chunkPath, newFile, order, parseFile, replaced, splitDiff, tidy } from "../defaults/mods/changes/diff.js";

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
  const Repo = new Function("spaces", "panes", "focused", "exec", "readTextFile", "watchFolder", "window", "globalThis", "chunkPath", "newFile", "order", "parseFile", "replaced", "splitDiff", "tidy", source)(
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
    () => Object.assign(new Promise(() => {}), { cancel() {} }), () => ({ active: true }), {}, chunkPath, newFile, order, parseFile, replaced, splitDiff, tidy);
  const tasks: Promise<unknown>[] = [];
  const cx = {
    timer: { every() {} }, sleep: () => new Promise<void>((done) => setTimeout(done)),
    spawn(task: (cx: unknown) => Promise<unknown>) { let over = false; const run = task(cx).finally(() => { over = true; }); tasks.push(run); return { is_done: () => over }; },
  };
  const at = { cwd: dir };
  const repo = new Repo(() => ({ cwd: at.cwd, on: null }), () => {});
  const load = async () => { repo.refresh(cx, true); for (let i = 0; i < 400 && (repo.loading || repo.busy); i++) await new Promise((done) => setTimeout(done, 5)); if (repo.error) throw new Error(repo.error); return repo.files; };
  const all = () => repo.files.map((f: any) => [f.path, f.status, f.add, f.del, f.note]);
  return { at, dir, git, write, repo, load, all, asked, reads, refuse, cx, set cut(cut: (args: string[]) => number) { extra.cut = cut; } };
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
