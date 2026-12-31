import { afterAll, describe, expect, setDefaultTimeout, test } from "bun:test";
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readdirSync, readFileSync, readlinkSync, realpathSync, renameSync, rmSync, symlinkSync, writeFileSync, writeSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import * as diff from "../defaults/mods/changes/diff.js";
import * as review from "../defaults/mods/changes/review.js";
import { buildRows, chunkPath, findIn, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy, unquote } from "../defaults/mods/changes/diff.js";
import { isViewed, newComment, placeComments, readReview, tick, whereNow } from "../defaults/mods/changes/review.js";

// The panel's git loading, against real repositories.
setDefaultTimeout(60000);
const dirs: string[] = [];
afterAll(() => { for (const dir of dirs) rmSync(dir, { recursive: true, force: true }); });

// Git tells no one's settings here, and keeps its temporary files where a test can count them.
const scratch = realpathSync(mkdtempSync(join(tmpdir(), "changes-tmp-"))); dirs.push(scratch);
const env = { ...process.env, GIT_CONFIG_GLOBAL: process.platform === "win32" ? "NUL" : "/dev/null", GIT_CONFIG_NOSYSTEM: "1", TMPDIR: scratch.replace(/\\/g, "/"), GIT_AUTHOR_NAME: "t", GIT_AUTHOR_EMAIL: "t@example.com", GIT_COMMITTER_NAME: "t", GIT_COMMITTER_EMAIL: "t@example.com" };
const windows = process.platform === "win32";
// Windows takes no quotes, stars or colons in a name.
const odd = windows ? "dir/new é.txt" : 'dir/new "é".txt', star = windows ? "b[1].txt" : "b*.txt", colon = windows ? "(foo)" : ":foo";
const code = (name: string) => readFileSync(new URL(`../defaults/mods/changes/${name}`, import.meta.url), "utf8").replace(/\r/g, "").replace(/^import .*;\n/gm, "").replace(/^export (class|const|async function|function)/gm, "$1");

function setup(commit: Record<string, string> | null = { "a.txt": "one\ntwo\nthree\n" }, name = "changes-repo-") {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), name)));
  dirs.push(dir);
  const git = (...args: string[]) => execFileSync("git", ["-c", "commit.gpgsign=false", ...args], { cwd: dir, env, stdio: "pipe" }).toString();
  const write = (path: string, text: string | Buffer) => { mkdirSync(dirname(join(dir, path)), { recursive: true }); writeFileSync(join(dir, path), text); };
  const read = (path: string) => readFileSync(join(dir, path)).toString("latin1") as string;
  git("init", "-q", "-b", "main"); git("config", "core.autocrlf", "false");
  if (commit) {
    for (const [path, text] of Object.entries(commit)) write(path, text);
    git("add", "-A"); git("commit", "-qm", "start");
  }
  const asked: string[][] = [], refuse = { diff: (_args: string[]) => false }, extra = { cut: (_args: string[]) => 0, path: "", env: {} as Record<string, string>, before: null as null | ((name: string) => void) };
  const exec = async (command: string, args: string[], { cwd }: { cwd: string }) => {
    asked.push(args);
    const script = args.find((a) => a.startsWith("apollo-")), text = args.includes("-p");
    if (script) extra.before?.(script.slice(7));
    if (text && refuse.diff(args)) throw new Error("output exceeds 8 MiB");
    const r = spawnSync(command, args, { cwd, env: extra.path ? { ...env, GIT_EXEC_PATH: extra.path, PATH: `${extra.path}${windows ? ";" : ":"}${process.env.PATH}`, REAL_GIT: execFileSync("which", ["git"]).toString().trim(), HERE: dir, ...extra.env } : { ...env, ...extra.env }, maxBuffer: 1 << 26 });
    // What the app does with a long answer: it keeps the first 8 MiB and says nothing.
    const cut = text ? extra.cut(args) : 0;
    return { code: r.status, stdout: cut ? `${r.stdout.toString().slice(0, 40)}${"é".repeat(cut / 2)}` : r.stdout.toString(), stderr: r.stderr.toString() };
  };
  const script = new Function("exec", `${code("git.js")}\nreturn script`)(exec);
  const given = { spaces: () => [], panes: () => [], focused: () => null, exec, watchFolder: () => Object.assign(new Promise(() => {}), { cancel() {} }), window: () => ({ active: true }), globalThis: {}, chunkPath, newFile, order, parseFile, patchOf, replaced, splitDiff, tidy, unquote, script };
  const Repo = new Function(...Object.keys(given), `${code("repo.js")}\nreturn Repo`)(...Object.values(given));
  const tasks: Promise<unknown>[] = [];
  const cx = {
    timer: { every() {} }, sleep: () => new Promise<void>((done) => setTimeout(done)),
    spawn(task: (cx: unknown) => Promise<unknown>) { let over = false; const run = task(cx).finally(() => { over = true; }); tasks.push(run); return { is_done: () => over }; },
  };
  const at = { cwd: dir }, kept = { review: readReview(null) as any, about: [] as any[] };
  const repo = new Repo(() => ({ cwd: at.cwd, on: null }), () => {}, { seen: () => kept.review.seen, about: () => kept.about });
  const load = async () => { repo.refresh(cx, true); for (let i = 0; i < 4000 && (repo.loading || repo.busy || repo.context?.catchUp); i++) { await new Promise((done) => setTimeout(done, 5)); if (!repo.loading && repo.context?.catchUp) repo.refresh(cx); } if (repo.error) throw new Error(repo.error); return repo.files; };
  const all = () => repo.files.map((f: any) => [f.path, f.status, f.add, f.del, f.note]);
  const file = (path: string) => repo.files.find((f: any) => f.path === path);
  // An agent that acts at one exact moment: when git is asked for something with `when` in it, a shell line runs first.
  const during = (when: string, act: string) => {
    const bin = realpathSync(mkdtempSync(join(tmpdir(), "changes-bin-"))); dirs.push(bin);
    writeFileSync(join(bin, "git"), `#!/bin/sh\n[ "$1" = -c ] || case " $* " in *"${when}"*) if [ ! -e "${bin}/done" ]; then : > "${bin}/done"; (unset GIT_INDEX_FILE GIT_EXEC_PATH GIT_DIR; cd "$HERE" && ${act}); fi;; esac\nexec "$REAL_GIT" "$@"\n`);
    chmodSync(join(bin, "git"), 0o755);
    extra.path = bin;
  };
  const give = (now = 5) => { kept.review = { ...kept.review, seen: { at: now, head: repo.at.head, given: true, tree: repo.at.tree } }; };
  const see = async (file: any, now = 6) => { kept.review = tick(kept.review, file, true); const next = await repo.look(file, () => kept.review.seen, now); if (next) kept.review = { ...kept.review, seen: next }; };
  const open = async () => { repo.open(cx); return load(); };
  const left = () => readdirSync(scratch).filter((n) => n.startsWith("apollo-index"));
  return { at, kept, dir, git, write, read, repo, load, open, all, file, asked, refuse, cx, during, give, see, left, env: extra.env, bin: () => extra.path, set before(f: null | ((name: string) => void)) { extra.before = f; }, set cut(cut: (args: string[]) => number) { extra.cut = cut; } };
}
const texts = (file: any) => file.hunks.flatMap((h: any) => h.lines.map((l: any) => l.kind + l.text));

test("every kind of change is one list: edited, staged, new, deleted, binary, odd names", async () => {
  const h = setup({ "a.txt": "one\ntwo\n", "gone.txt": "x\n", "p.png": "\0a", "moved.txt": "same\nsame\n" });
  h.write("a.txt", "one\n2\n"); h.git("add", "a.txt"); h.write("a.txt", "one\n2\nthree\n");
  h.git("rm", "-q", "gone.txt"); h.git("mv", "moved.txt", "to.txt"); h.write("p.png", "\0b");
  h.write(odd, "hi\n"); h.write("empty.rs", "");
  await h.load();
  expect(h.all()).toEqual([
    ["empty.rs", "A", 0, 0, undefined], ["a.txt", "M", 2, 1, undefined], [odd, "A", 1, 0, undefined], ["gone.txt", "D", 0, 1, undefined],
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
  expect(await h.repo.commit("no", h.cx)).toBe(null);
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
  expect(await h.repo.commit("no", h.cx)).toBe(null);
  expect(h.asked).toEqual([]);
}, 60000);

test("when the whole diff is too big, each file is asked for alone and one that is still too big says so", async () => {
  const h = setup({ "a.txt": "a\n", [star]: "b\n", "big.txt": "c\n" });
  for (const name of ["a.txt", star, "big.txt"]) h.write(name, "new\n");
  h.refuse.diff = (args) => args.at(-1) === "--" || args.at(-1) === "big.txt" || args.length > 14 + 1 && args.filter((a) => a.endsWith(".txt")).length > 1;
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 1, 1, undefined], [star, "M", 1, 1, undefined], ["big.txt", "M", 0, 0, "Too large or unreadable to show"]]);
});

test("a diff cut off at the 8 MiB a command may answer is read file by file", async () => {
  const h = setup({ "a.txt": "a\n", "z.txt": "z\n" });
  h.write("a.txt", "é".repeat(1000) + "\n"); h.write("z.txt", "new\n");
  h.cut = (args) => args.at(-1) !== "--" ? 0 : 1 << 23;
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 1, 1, undefined], ["z.txt", "M", 1, 1, undefined]]);
  h.cut = (args) => args.at(-1) === "--" || args.at(-1) === "a.txt" ? 1 << 23 : 0;
  h.write("a.txt", "b\n");
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 0, 0, "Too large or unreadable to show"], ["z.txt", "M", 1, 1, undefined]]);
});

test("a huge file, and repositories inside this one, are listed but not taken in", async () => {
  const h = setup();
  h.write("huge.bin", Buffer.alloc(21 << 20)); h.write("inner/x.txt", "x\n"); h.write("full/x.txt", "x\n"); h.write("ok.txt", "ok\n");
  for (const name of ["inner", "full"]) execFileSync("git", ["init", "-q"], { cwd: join(h.dir, name), env });
  execFileSync("git", ["add", "-A"], { cwd: join(h.dir, "full"), env }); execFileSync("git", ["commit", "-qm", "x"], { cwd: join(h.dir, "full"), env });
  await h.load();
  expect(h.all().sort()).toEqual([["full/", "A", 0, 0, "Another repository"], ["huge.bin", "A", 0, 0, "Too large or unreadable to show"], ["inner/", "A", 0, 0, "Another repository"], ["ok.txt", "A", 1, 0, undefined]]);
  expect(h.repo.files.filter((f: any) => f.hash).map((f: any) => f.path)).toEqual(["ok.txt"]);
  expect(h.git("count-objects", "-v")).toMatch(/size: [0-9]{1,3}\n/);
}, 60000);

test("files that did not change keep their object and are not read again", async () => {
  const h = setup();
  h.write("a.txt", "one\n2\nthree\n"); h.write("new.txt", "n\n"); h.write("other.txt", "o\n");
  const [a, , other] = await h.load();
  h.write("new.txt", "n\nn\n"); h.asked.length = 0;
  const [a2, fresh, other2] = await h.load();
  expect(a2).toBe(a); expect(other2).toBe(other);
  expect(fresh.add).toBe(2);
  expect(h.asked.filter((a) => a.includes("-p")).length).toBe(1);
  h.asked.length = 0; await h.load();
  expect(h.asked.filter((a) => a.includes("-p"))).toEqual([]);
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
  expect(await h.repo.commit("both", h.cx)).toEqual({});
  expect(h.git("status", "--porcelain")).toBe("");
  expect(h.git("show", "--stat", "--format=%s")).toContain("2 files changed");
  h.write("a.txt", "z\n");
  await h.load();
  h.write(".git/hooks/pre-commit", "#!/bin/sh\necho not today >&2\nexit 1\n");
  chmodSync(join(h.dir, ".git/hooks/pre-commit"), 0o755);
  expect(await h.repo.commit("no", h.cx)).toEqual({ error: "Commit failed: not today" });
  expect(h.left()).toEqual([]);
});

test("reading leaves the index, the refs and the files alone, and writes nothing twice", async () => {
  const h = setup();
  h.write("a.txt", "x\n"); h.write("s.txt", "s\n"); h.git("add", "s.txt"); h.write("s.txt", "s2\n");
  const index = readFileSync(join(h.dir, ".git/index")), refs = h.git("for-each-ref");
  await h.load();
  expect(readFileSync(join(h.dir, ".git/index"))).toEqual(index);
  expect([h.git("for-each-ref"), h.git("status", "--porcelain")]).toEqual([refs, " M a.txt\nAM s.txt\n"]);
  const objects = h.git("count-objects");
  await h.load();
  expect([h.git("count-objects"), h.left()]).toEqual([objects, []]);
});

test("a file removed from git and written again is one edited file", async () => {
  const h = setup({ "a.txt": "old\nsame\n", "b.txt": "b\n" });
  h.git("rm", "-q", "a.txt"); h.write("a.txt", "new\nsame\n");
  await h.load();
  expect(h.all()).toEqual([["a.txt", "M", 1, 1, undefined]]);
  expect(texts(h.repo.files[0])).toEqual(["-old", "+new", " same"]);
});

test.skipIf(windows)("a file that became a link is one file too, and is not read as new on every refresh", async () => {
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
  h.at.cwd = join(root, "sub");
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
  h.write("a.txt", "c\n"); h.write("b.txt", "b\n");
  const found = await h.repo.compare(h.dir, null, () => true);
  expect(await h.repo.load(h.dir, null, found, h.cx, () => false)).toBe(null);
  expect(h.repo.cache).toBe(cache);
});

const shown = (h: any) => h.repo.files.map((f: any) => [f.path, ...texts(f)]);

describe("what is new since the last look", () => {
  test("only what the agent did after the comments, also once it committed", async () => {
    const h = setup({ "a.txt": "one\ntwo\nthree\n", "b.txt": "b\n" });
    h.write("a.txt", "one\nTWO\nthree\n"); h.write("new.txt", "n1\n"); h.write("b.txt", "B\n");
    await h.load(); h.give();
    await h.open();
    expect([h.repo.view, h.repo.counts.new]).toEqual(["uncommitted", 0]);
    h.write("a.txt", "one\nTWO\nTHREE\n"); h.write("new.txt", "n1\nn2\n"); h.write("later.txt", "x\n");
    await h.open();
    expect(h.repo.view).toBe("new");
    expect(shown(h)).toEqual([["a.txt", " one", " TWO", "-three", "+THREE"], ["later.txt", "+x"], ["new.txt", " n1", "+n2"]]);
    h.git("add", "-A"); h.git("commit", "-qm", "agent");
    await h.load();
    expect(shown(h).map((f: string[]) => f[0])).toEqual(["a.txt", "later.txt", "new.txt"]);
    await h.see(h.file("a.txt")); await h.load();
    expect(h.repo.files.map((f: any) => f.path)).toEqual(["later.txt", "new.txt"]);
  });

  test("what was on screen counts, not what an agent wrote while the comments were given", async () => {
    const h = setup();
    h.write("a.txt", "seen\n"); await h.load();
    const { at } = h.repo;
    h.write("a.txt", "written meanwhile\n"); await h.load();
    h.kept.review = { ...h.kept.review, seen: { at: 5, head: at.head, given: true, tree: at.tree } };
    await h.open();
    expect(shown(h)).toEqual([["a.txt", "-seen", "+written meanwhile"]]);
  });

  test("removed, put back, made again, and odd names", async () => {
    const h = setup({ "a.txt": "1\n", "b.txt": "1\n" });
    h.write("a.txt", "2\n"); h.write("b.txt", "2\n"); h.write("-lead.txt", "2\n"); h.write("main", "2\n"); h.write(colon, "2\n");
    await h.load(); h.give();
    rmSync(join(h.dir, "a.txt")); h.write("b.txt", "1\n");
    for (const name of ["-lead.txt", "main", colon]) h.write(name, "2\n3\n");
    await h.open();
    expect(shown(h)).toEqual([[colon, " 2", "+3"], ["main", " 2", "+3"], ["-lead.txt", " 2", "+3"], ["a.txt", "-2"], ["b.txt", "-2", "+1"]]);
    // Undo goes back to the look, not to the last commit.
    for (const path of ["-lead.txt", "main", colon, "a.txt", "b.txt"]) { await h.load(); expect((await h.repo.undo(h.file(path), null, h.cx)).error).toBe(undefined); }
    for (const path of ["-lead.txt", "main", colon, "a.txt", "b.txt"]) expect(h.read(path)).toBe("2\n");
  });

  test("history the agent rewrote is said; a look git no longer has is not offered", async () => {
    const h = setup();
    h.write("a.txt", "one\n"); h.git("commit", "-qam", "second"); h.write("a.txt", "1\n");
    await h.load(); h.give();
    h.git("commit", "-q", "--amend", "-am", "again"); h.write("a.txt", "2\n");
    await h.open();
    expect([h.repo.view, h.repo.rewritten, shown(h)]).toEqual(["new", true, [["a.txt", "-1", "+2"]]]);
    h.kept.review.seen.tree = "1".repeat(40);
    await h.open();
    expect([h.repo.view, h.repo.counts.new, shown(h)]).toEqual(["uncommitted", 0, [["a.txt", "-1", "+2"]]]);
  });

  test("ticked files alone: others are not called new; reading the rest makes the whole file read", async () => {
    const h = setup({ "a.txt": "1\n", "b.txt": "1\n", "c.txt": "1\n" });
    for (const f of ["a.txt", "b.txt", "c.txt"]) h.write(f, "2\n");
    await h.load();
    await Promise.all([h.see(h.file("a.txt")), h.see(h.file("c.txt"))]); await h.load();
    expect(h.repo.files.map((f: any) => isViewed(h.kept.review, f))).toEqual([true, false, true]);
    h.write("b.txt", "3\n"); await h.open();
    expect([h.repo.view, h.repo.counts.new]).toEqual(["uncommitted", 0]);
    h.write("a.txt", "2\n3\n"); await h.load();
    expect([h.repo.counts.new, isViewed(h.kept.review, h.file("a.txt"))]).toEqual([1, false]);
    h.repo.choose("new", h.cx); await h.load();
    expect(shown(h)).toEqual([["a.txt", " 2", "+3"]]);
    await h.see(h.file("a.txt")); await h.load();
    // Nothing is left there: back to all of it.
    expect([h.repo.view, h.repo.files.map((f: any) => isViewed(h.kept.review, f))]).toEqual(["uncommitted", [true, false, true]]);
  });
});

describe("the whole branch", () => {
  test("shows committed and uncommitted work together, by itself when nothing is uncommitted", async () => {
    const h = setup();
    await h.load(); expect([h.repo.base, h.repo.counts.branch]).toEqual([null, 0]);
    h.git("switch", "-qc", "work"); h.write("a.txt", "one\nTWO\nthree\n"); h.write("b.txt", "b\n"); h.git("add", "-A"); h.git("commit", "-qm", "agent");
    await h.open();
    expect([h.repo.view, h.repo.base.name, h.all().map((f: any) => f.slice(0, 2))]).toEqual(["branch", "main", [["a.txt", "M"], ["b.txt", "A"]]]);
    h.write("a.txt", "ONE\nTWO\nthree\n"); h.write("c.txt", "c\n"); h.git("rm", "-q", "--cached", "b.txt"); h.write("b.txt", "again\n");
    await h.open();
    expect([h.repo.view, h.repo.counts]).toEqual(["uncommitted", { uncommitted: 3, new: 0, branch: 3 }]);
    h.repo.choose("branch", h.cx); await h.load();
    expect(shown(h)).toEqual([["a.txt", "-one", "-two", "+ONE", "+TWO", " three"], ["b.txt", "+again"], ["c.txt", "+c"]]);
    // Its ticks are its own: more is on screen than under Uncommitted.
    const whole = tick(readReview(null), h.repo.files[0], true);
    h.repo.choose("uncommitted", h.cx); await h.load();
    expect(isViewed(whole, h.repo.files[0])).toBe(false);
    // The branch was merged meanwhile.
    h.git("add", "-A"); h.git("commit", "-qm", "rest"); h.git("branch", "-f", "main", "HEAD");
    await h.open(); expect([h.repo.base, h.repo.counts.branch]).toEqual([null, 0]);
  });
});

describe("a tick names what was on screen", () => {
  test("any change of content or mode on either side takes it away, and an unreadable file has none", async () => {
    const h = setup({ "a.txt": "1\n", "big.txt": "1\n" });
    h.write("a.txt", "2\n"); h.write("big.txt", "2\n"); h.write("n.sh", "n\n"); h.write("huge.bin", Buffer.alloc(21 << 20));
    h.refuse.diff = (args) => args.at(-1) !== "a.txt" && args.at(-1) !== "n.sh";
    await h.load();
    expect([h.file("big.txt").note, h.file("huge.bin").hash]).toEqual(["Too large or unreadable to show", ""]);
    expect(tick(readReview(null), h.file("huge.bin"), true)).toEqual(readReview(null));
    // Git can still tell this one apart.
    let review = tick(tick(tick(readReview(null), h.file("big.txt"), true), h.file("a.txt"), true), h.file("n.sh"), true);
    expect(["big.txt", "a.txt", "n.sh"].map((f) => isViewed(review, h.file(f)))).toEqual([true, true, true]);
    h.write("big.txt", "3\n"); if (!windows) chmodSync(join(h.dir, "n.sh"), 0o755);
    h.git("add", "a.txt"); h.git("commit", "-qm", "x"); h.write("a.txt", "3\n");
    await h.load();
    expect(["big.txt", "a.txt", "n.sh"].map((f) => isViewed(review, h.file(f)))).toEqual([false, false, windows]);
  });
  test.skipIf(windows)("a link is a link, never what it points to", async () => {
    const h = setup(), secret = join(scratch, "secret.txt");
    writeFileSync(secret, "secret\n"); symlinkSync(secret, join(h.dir, "link"));
    await h.load();
    expect(texts(h.file("link"))).toEqual([`+${secret}`]);
    expect(h.git("cat-file", "--batch-all-objects", "--batch-check", "--buffer").length).toBeGreaterThan(0);
    const ids = h.git("cat-file", "--batch-all-objects", "--batch-check").split("\n").filter((l) => l.includes("blob")).map((l) => h.git("cat-file", "blob", l.split(" ")[0]));
    expect(ids.includes("secret\n")).toBe(false);
    expect((await h.repo.undo(h.file("link"), null, h.cx)).error).toContain("can't be undone here");
    expect(readlinkSync(join(h.dir, "link"))).toBe(secret);
  });
});

describe("what the files with comments hold", () => {
  test("is read from the snapshot, for files in no list too", async () => {
    const h = setup({ "a.txt": "1\n2\n", "b.txt": "b\n" });
    h.kept.about = ["a.txt", "gone.txt", "b.txt"].map((path) => ({ path })); h.write("b.txt", "B\n"); await h.load();
    expect([...h.repo.now].map(([path, { id, lines }]: any) => [path, id.slice(0, 7), lines])).toEqual([["a.txt", "100644,", ["1", "2"]], ["gone.txt", "", null], ["b.txt", "100644,", ["B"]]]);
  });
  test("whether commented code changed since it was given is the same in every view, and true", async () => {
    const long = "x".repeat(2000), h = setup({ "a": `remove me\nkeep\n${long}A\nend\n`, "other": "1\n" }); h.write("a", `keep\n${long}A\nmine\nend\n`); await h.load();
    const line = (text: string) => h.file("a").hunks.flatMap((l: any) => l.lines).find((l: any) => l.text === text);
    const give = async () => { h.kept.about = whereNow(h.repo.files, h.kept.about, h.repo.now).map((c: any) => ({ ...c, given: { to: "Claude", at: 1 } })); h.give(); await h.load(); };
    const judged = async () => { const all: any[] = []; for (const view of ["new", "uncommitted"]) { h.repo.choose(view, h.cx); await h.load(); all.push([...placeComments(h.repo.files, h.kept.about, h.repo.now).get("a").values()].flat().map((p: any) => p.changed)); } expect(all[0]).toEqual(all[1]); return all[0]; };
    // Given at once, before git was asked about the file again.
    h.kept.about = ["remove me", "mine", `${long}A`].map((text, i) => newComment(h.file("a"), line(text), "?", `c${i}`)); await give();
    h.write("other", "2\n"); expect(await judged()).toEqual([false, false, false]);
    h.write("a", `keep\n${long}A\nmine\nend\nmore\n`); expect(await judged()).toEqual([false, false, false]);
    h.write("a", `keep\n${long}B\nmine\nend\n`); expect(await judged()).toEqual([false, false, true]);
    // Changed before it was given, and back to what it was written on afterwards.
    h.write("a", `keep\n${long}A\nyours\nend\n`); await h.load(); await give();
    h.write("a", `keep\n${long}A\nmine\nend\n`); expect((await judged())[1]).toBe(true);
    // No text any more: nothing is claimed.
    h.write("a", "\0\0"); expect(await judged()).toEqual([null, null, null]);
  });
});

// The page's own methods, over a real repository and without a window.
describe("nothing a person wrote is lost", () => {
  const saved = new Map<string, any>(), menus: any[] = [], given = { View: class {}, ...review, ...diff, shared: (k: string) => saved.get(k), setShared: (k: string, v: any) => saved.set(k, v), run() {}, pasteText: async () => {}, highlightCode: async () => [], layout: () => null };
  const Page = new Function(...Object.keys(given), code("main.js").replace("export default class", "return class"))(...Object.values(given)) as any;
  function page(h: any) {
    const p = new Page(), tasks: Promise<unknown>[] = [], none = () => {};
    Object.assign(p, { repo: h.repo, handle: { focus: none }, input: { set_value(v: string) { p.message = v; } }, words: { value: () => "reworded" }, drafts: new Map(), edits: new Map(), folds: new Map(), messages: new Map(), index: new Map(), rows: [], hits: [], at: null, review: readReview(null), message: "", width: 1300, scroll: { top: () => ({ index: 0, offset: 0 }), scroll_to: none, scroll_to_item: none } });
    p.shownKey = p.key;
    const cx: any = { spawn(f: any) { tasks.push(f(cx)); }, notify: none, sleep: async () => {} };
    return { p, cx, done: () => Promise.all(tasks) };
  }
  const start = async () => { const h = setup({ "f": "old\n" }); h.write("f", "new\n"); await h.load(); const file = h.file("f"); return { h, file, ...page(h), comment: newComment(file, file.hunks[0].lines[1], "body", "c") }; };
  test("no mark is kept for a file while another folder is in front, or while that is not known", async () => {
    const { h, p, cx, file, done } = await start(); p.build = () => {}; p.color = () => {};
    h.at.cwd = tmpdir(); p.view(file, cx); await done(); expect(saved.get(p.key)).toBeUndefined();
    h.at.cwd = h.dir; p.trees = h.repo.trees = { waiting: true }; p.view(file, cx); expect([p.held, saved.get(p.key)]).toEqual([true, undefined]);
    p.trees = h.repo.trees = null; p.view(file, cx); await done(); expect(p.held).toBe(false); expect(Object.keys(saved.get(p.key).viewed)).toEqual(["f"]);
  });
  test("a comment reworded while its file was committed", async () => {
    const { h, p, cx, comment } = await start(), old = { ...comment, given: { to: "Claude", at: 1 } };
    saved.set(p.key, { ...readReview(null), comments: [old] }); p.target = { key: p.key, saved: old };
    h.git("commit", "-qam", "agent"); await h.load(); p.tidy(); p.keep(cx);
    expect(saved.get(p.key).comments).toEqual([expect.objectContaining({ id: "c", body: "reworded" })]); expect(saved.get(p.key).comments[0].given).toBe(undefined);
  });
  test("new words for a given comment, left unsaved while its file is committed", async () => {
    const { h, p, comment } = await start(), old = { ...comment, given: { to: "Claude", at: 1 } };
    saved.set(p.key, { ...readReview(null), comments: [old] }); p.edits.set("c", "new words"); h.kept.about = [old]; h.git("commit", "-qam", "agent"); await h.load(); p.tidy();
    expect(readReview(saved.get(p.key)).comments).toHaveLength(1); p.edits.clear(); p.tidy(); expect(saved.get(p.key)).toBe(null);
  });
  test("ticking an agent's committed answer is not resolving its comment", async () => {
    const { h, p, cx, comment, done } = await start(); saved.set(p.key, { ...readReview(null), comments: [comment] }); p.review = readReview(saved.get(p.key)); p.build = () => {}; p.color = () => {};
    p.paste = async () => null; p.give({ address: "t1", names: { short: "Claude" } }, cx); await done(); h.write("f", "newer\n"); h.git("commit", "-qam", "agent"); h.kept.review = saved.get(p.key); h.kept.about = h.kept.review.comments;
    await h.open(); p.view(h.file("f"), cx); await done(); h.kept.review = saved.get(p.key); await h.open(); expect(h.repo.counts.new).toBe(0); p.tidy(); expect(saved.get(p.key).comments).toHaveLength(1);
    // Committed just as it was given: then it is over.
    // Neither is a long time, nor a comment of an older version that does not know what it was given on.
    for (const c of [{ ...comment, given: { to: "Claude", at: 1 } }, { ...comment, spot: undefined, given: { to: "Claude", at: 1 } }]) { saved.set(p.key, { ...readReview(null), comments: [c] }); p.tidy(); expect(saved.get(p.key).comments).toHaveLength(1); }
    const again = await start(); saved.set(again.p.key, { ...readReview(null), comments: [{ ...again.comment, given: { to: "Claude", at: Date.now() } }] }); again.h.kept.about = saved.get(again.p.key).comments; again.h.git("commit", "-qam", "agent"); await again.h.load(); again.p.tidy(); expect(saved.get(again.p.key)).toBe(null);
  });
  test("a commented file that git leaves out now is not called unchanged", async () => {
    const { h, p, comment } = await start(); h.write("g", "review\n"); await h.load(); const file = h.file("g"), c = { ...comment, ...newComment(file, file.hunks[0].lines[0], "?", "c"), given: { to: "Claude", at: 1 } }; h.kept.about = [c]; h.give();
    h.write(".git/info/exclude", "g\n"); h.write("g", "different\n"); h.write("f", "newer\n"); h.repo.choose("new", h.cx); await h.load(); p.review = { ...h.kept.review, comments: [c] }; p.build();
    expect([h.repo.view, p.rows.filter((r: any) => r.file.path === "g" && r.type === "note").map((r: any) => r.text)]).toEqual(["new", [expect.stringContaining("can't be compared")]]);
  });
  test("a tick taken away while git still works leaves no trace", async () => {
    const { h, p, cx, file, done } = await start(); h.write("g", "g\n"); await h.load(); p.review = readReview(null); saved.delete(p.key);
    p.build = () => {}; p.color = () => {}; p.view(h.file("g"), cx); await done(); p.view(file, cx); p.view(file, cx); await done();
    expect([Object.keys(saved.get(p.key).viewed), saved.get(p.key).seen.paths]).toEqual([["g"], ["g"]]);
  });
  test("a draft that is deleted and put back is a draft again", async () => {
    const { p, cx, comment } = await start(); p.drafts.set(p.key, [{ ...comment, draft: true }]);
    p.drop(p.drafts.get(p.key)[0], cx); expect(p.drafts.get(p.key)).toEqual([]); p.putBack(cx);
    expect([p.drafts.get(p.key).length, readReview(saved.get(p.key)).comments.length]).toEqual([1, 0]);
  });
  test("words typed while a commit runs", async () => {
    const { h, p, cx, done } = await start(); let end: any;
    h.repo.commit = () => new Promise((then) => { end = then; }); p.offer = { at: h.repo.at };
    p.message = "first"; p.commit(cx); p.message = "typing next"; end({}); await done(); expect(p.message).toBe("typing next");
    p.commit(cx); end({}); await Promise.resolve(); await done(); expect(p.message).toBe("");
  });
  test("found on the removed side, a comment goes on the removed line", async () => {
    const { h, p, cx, file } = await start(); saved.set("changes.split", true); p.query = "old"; p.hits = findIn(h.repo.files, "old"); p.hit = 0;
    p.build(); p.rows = buildRows(h.repo.files, { folded: () => false, opened: () => false, after: () => [], split: true }); p.build = () => {};
    p.index = new Map(p.rows.flatMap((r: any, i: number) => [[r.key, i], ...r.also ? [[r.also, i]] : []])); p.showHit(cx);
    expect([p.at, p.picking.line.text, p.picking.key]).toEqual(["o1:f", "old", "o1:f"]);
    expect(file).toBeTruthy(); delete p.build; p.review = readReview(null); p.build(); expect([p.at, p.picking.line.text]).toEqual(["o1:f", "old"]);
    p.go(p.index.get("n1:f"), cx); expect(p.picking.line.text).toBe("new");
  });
  test("a menu does what it shows, also when another one was opened after it", () => {
    const { openMenu, pickMenu } = new Function("openOverlay", "globalThis", `${code("menu.js")}\nreturn { openMenu, pickMenu }`)((o: any) => menus.push(o.props), {}), did: string[] = [];
    for (const name of ["first", "second"]) openMenu(["-", { label: name, act: () => did.push(name) }]);
    pickMenu(`${menus[0].id}-1`); pickMenu(`${menus[0].id}-1`); pickMenu(`${menus[1].id}-1`); expect(did).toEqual(["first", "second"]);
  });
});

describe("committing", () => {
  const log = (h: any) => h.git("show", "--name-status", "--format=%s", "HEAD").trim().split("\n").filter(Boolean);
  const count = (h: any) => h.git("log", "--oneline").trim().split("\n").length;
  test("only what was viewed goes in; the rest, and what is staged, stays", async () => {
    const h = setup({ "a.txt": "1\n", "b.txt": "1\n", "gone.txt": "1\n", "s.txt": "1\n", "rm.txt": "1\n" });
    h.write("a.txt", "2\n"); h.write("b.txt", "2\n"); h.write("n [x].txt", "n\n"); h.write("other.txt", "o\n"); h.write("s.txt", "2\n"); h.git("add", "s.txt"); rmSync(join(h.dir, "gone.txt")); h.git("rm", "-q", "rm.txt");
    await h.load();
    expect(await h.repo.commit("mine", h.cx, ["a.txt", "n [x].txt", "gone.txt", "rm.txt"])).toEqual({});
    expect(log(h)).toEqual(["mine", "M\ta.txt", "D\tgone.txt", "A\tn [x].txt", "D\trm.txt"]);
    expect(h.git("status", "--porcelain").trimEnd().split("\n")).toEqual([" M b.txt", "M  s.txt", "?? other.txt"]);
    expect(h.left()).toEqual([]);
  });
  test("odd names, a first commit, and a mode alone", async () => {
    const h = setup(null), names = [colon, "-lead", "sp ace", ...windows ? [] : ['q"uote', "tab\tname"], "é.txt"];
    for (const n of names) h.write(n, "x\n");
    h.write("rest", "x\n"); h.git("add", "rest");
    await h.load();
    expect(await h.repo.commit("first", h.cx, names)).toEqual({});
    expect(h.git("ls-tree", "--name-only", "-z", "HEAD").split("\0").filter(Boolean).sort()).toEqual([...names].sort());
    expect(h.git("status", "--porcelain")).toBe("A  rest\n");
    if (windows) return;
    chmodSync(join(h.dir, "sp ace"), 0o755); await h.load();
    expect(await h.repo.commit("mode", h.cx, ["sp ace"])).toEqual({});
    expect(h.git("ls-tree", "HEAD", "sp ace")).toStartWith("100755");
  });
  for (const how of ["some", "all"]) test(`what an agent writes after the page was drawn is not committed (${how})`, async () => {
    const h = setup({ "a.txt": "1\n" });
    h.write("a.txt", "seen\n"); h.write("n.txt", "seen\n"); await h.load();
    h.write("a.txt", "agent\n"); h.write("later.txt", "agent\n");
    if (!windows) h.during(" commit ", "echo agent2 > n.txt");
    expect(await h.repo.commit("x", h.cx, how === "some" ? ["a.txt", "n.txt"] : null)).toEqual({});
    expect([h.git("show", "HEAD:a.txt"), h.git("show", "HEAD:n.txt"), h.read("a.txt")]).toEqual(["seen\n", "seen\n", "agent\n"]);
    expect(h.git("status", "--porcelain")).toBe(windows ? " M a.txt\n?? later.txt\n" : " M a.txt\n M n.txt\n?? later.txt\n");
  });
  test("a version that is staged and not on screen is not lost", async () => {
    const h = setup({ "p.txt": "1\n", "n.txt": "1\n" });
    h.write("p.txt", "2\n"); h.write("n.txt", "2\n"); await h.load();
    h.write("p.txt", "staged\n"); h.git("add", "p.txt"); h.write("p.txt", "2\n");
    expect((await h.repo.commit("x", h.cx, ["p.txt"])).error).toContain("p.txt has a staged version");
    expect([h.git("show", ":p.txt"), count(h)]).toEqual(["staged\n", 1]);
    if (windows) return;
    // While the commit is made nobody can stage: git says that the index is locked.
    await h.load(); h.during(" commit ", "echo staged > n.txt; $REAL_GIT add n.txt || echo refused > refused.txt");
    expect(await h.repo.commit("y", h.cx, ["n.txt"])).toEqual({});
    expect([h.git("show", "HEAD:n.txt"), h.git("show", ":n.txt"), h.read("n.txt"), h.read("refused.txt")]).toEqual(["2\n", "2\n", "staged\n", "refused\n"]);
  });
  test("not while a merge or rebase is open, nor on another commit than the one on screen", async () => {
    const h = setup();
    h.git("checkout", "-qb", "other"); h.write("b.txt", "b\n"); h.git("add", "-A"); h.git("commit", "-qm", "b"); h.git("checkout", "-q", "main"); h.write("c.txt", "c\n"); h.git("add", "-A"); h.git("commit", "-qm", "c");
    h.git("merge", "--no-commit", "--no-ff", "other"); h.write("a.txt", "x\n"); await h.load();
    for (const paths of [null, ["a.txt"]]) { expect((await h.repo.commit("x", h.cx, paths)).error).toContain("merge or rebase"); await h.load(); }
    h.git("merge", "--abort"); h.write("a.txt", "x\n"); await h.load();
    h.git("commit", "-q", "--allow-empty", "-m", "agent");
    expect((await h.repo.commit("x", h.cx, ["a.txt"])).error).toContain("something was committed");
    await h.load();
    // One that takes no lock, between the last look and the commit: ours is taken back, not theirs.
    if (!windows) { h.during(" commit ", '$REAL_GIT update-ref HEAD "$($REAL_GIT commit-tree -p HEAD -m agent2 HEAD^{tree})"'); expect((await h.repo.commit("x", h.cx, ["a.txt"])).error).toContain("something was committed"); }
    expect([h.git("log", "-1", "--format=%s").trim(), h.git("status", "--porcelain")]).toEqual([windows ? "agent" : "agent2", " M a.txt\n"]);
  });
  test("a conflict that appears after the page was drawn stops it", async () => {
    const h = setup();
    h.git("checkout", "-qb", "other"); h.write("a.txt", "theirs\n"); h.git("commit", "-qam", "theirs"); h.git("checkout", "-q", "main"); h.write("a.txt", "ours\n"); h.git("commit", "-qam", "ours"); h.write("n.txt", "n\n");
    await h.load(); try { h.git("merge", "other"); } catch {}
    expect((await h.repo.commit("x", h.cx, null)).error).toStartWith("Commit failed: ");
    expect(h.git("log", "-1", "--format=%s").trim()).toBe("ours");
  });
  test("a hook that refuses changes nothing; one that edits is said", async () => {
    const h = setup();
    h.write("n.txt", "n\n"); h.write(".git/hooks/pre-commit", "#!/bin/sh\necho no >&2; exit 1\n"); chmodSync(join(h.dir, ".git/hooks/pre-commit"), 0o755);
    await h.load();
    expect(await h.repo.commit("x", h.cx, ["n.txt"])).toEqual({ error: "Commit failed: no" });
    expect(h.git("status", "--porcelain")).toBe("?? n.txt\n");
    h.write(".git/hooks/pre-commit", "#!/bin/sh\necho fixed > n.txt; git add n.txt\n"); await h.load();
    expect((await h.repo.commit("x", h.cx, ["n.txt"])).note).toContain("hook");
    expect([h.git("show", "HEAD:n.txt"), h.git("status", "--porcelain")]).toEqual(["fixed\n", ""]);
  });
});

describe("undo", () => {
  test("a file goes back, and comes back byte for byte", async () => {
    const first = { "a.txt": "1\n2\n3", "crlf.txt": "x\r\ny\r\n", "gone.txt": "g\n", "raw.bin": "a" } as Record<string, string>, h = setup(first);
    const now = { "a.txt": "1\n2\n4", "crlf.txt": "x\r\nY\r\nz\r\n", "raw.bin": "\xff\xfe\x00b", "dir/n w.txt": "n\n" } as Record<string, string>;
    for (const [path, text] of Object.entries(now)) h.write(path, Buffer.from(text, "latin1"));
    rmSync(join(h.dir, "gone.txt"));
    for (const path of ["a.txt", "crlf.txt", "gone.txt", "raw.bin", "dir/n w.txt"]) {
      await h.load();
      const { undone, error } = await h.repo.undo(h.file(path), null, h.cx);
      expect([path, error]).toEqual([path, undefined]);
      if (first[path] === undefined) expect(existsSync(join(h.dir, path))).toBe(false); else expect(h.read(path)).toBe(first[path]);
      expect(await h.repo.redo(undone, h.cx)).toBe(null);
      if (now[path] === undefined) expect(existsSync(join(h.dir, path))).toBe(false); else expect(h.read(path)).toBe(now[path]);
    }
    expect(h.git("status", "--porcelain").includes("undo")).toBe(false);
    expect(h.left()).toEqual([]);
  });
  test("line ends that git converts come back as they were; one change keeps the others", async () => {
    const h = setup({ "a.txt": "1\n2\n3\n4\n5\n" }); h.git("config", "core.autocrlf", "true");
    h.write("a.txt", "1\r\nTWO\r\n3\r\n4\r\nFIVE\r\n"); h.write("lf.txt", "a\nb\n"); h.write("mixed.txt", "a\r\nb\n"); h.git("add", "-N", "lf.txt"); h.git("reset", "-q");
    await h.load();
    const line = h.file("a.txt").hunks[0].lines.find((l: any) => l.text === "TWO"), { undone, error } = await h.repo.undo(h.file("a.txt"), line, h.cx);
    expect([error, h.read("a.txt")]).toEqual([undefined, "1\r\n2\r\n3\r\n4\r\nFIVE\r\n"]);
    expect([await h.repo.redo(undone, h.cx), h.read("a.txt")]).toEqual([null, "1\r\nTWO\r\n3\r\n4\r\nFIVE\r\n"]);
    for (const [path, text] of [["lf.txt", "a\nb\n"]]) { await h.load(); const u = await h.repo.undo(h.file(path), null, h.cx); expect([u.error, existsSync(join(h.dir, path))]).toEqual([undefined, false]); expect([await h.repo.redo(u.undone, h.cx), h.read(path)]).toEqual([null, text]); }
  });
  test("one change of several, and the others stay", async () => {
    const h = setup({ "a.txt": "1\n2\n3\n4\n5\n6\n7" }), one = async (text: string) => { await h.load(); const file = h.file("a.txt"); return h.repo.undo(file, file.hunks[0].lines.find((l: any) => l.text === text), h.cx); };
    h.write("a.txt", "1\nTWO\n3\n4\nnew\n5\n7!");
    const { undone } = await one("new"); expect(h.read("a.txt")).toBe("1\nTWO\n3\n4\n5\n7!");
    expect(await h.repo.redo(undone, h.cx)).toBe(null); expect(h.read("a.txt")).toBe("1\nTWO\n3\n4\nnew\n5\n7!");
    await one("2"); expect(h.read("a.txt")).toBe("1\n2\n3\n4\nnew\n5\n7!");
    await one("7!"); expect(h.read("a.txt")).toBe("1\n2\n3\n4\nnew\n5\n6\n7");
  });
  test("nothing is touched once an agent wrote, staged or committed", async () => {
    const h = setup({ "a.txt": "1\n2\n", "s.txt": "1\n", "c.txt": "1\n" });
    h.write("a.txt", "1\nmine\n"); h.write("s.txt", "2\n"); h.write("c.txt", "2\n"); await h.load();
    const a = h.file("a.txt"), s = h.file("s.txt"), c = h.file("c.txt"), at = h.repo.at, line = a.hunks[0].lines.find((l: any) => l.text === "mine");
    h.write("a.txt", "1\nagent\n"); h.git("add", "s.txt");
    for (const l of [null, line]) expect((await h.repo.undo(a, l, h.cx, at)).error).toContain("changed after you read it");
    expect((await h.repo.undo(s, null, h.cx, at)).error).toContain("staged");
    h.git("commit", "-q", "-m", "agent", "c.txt");
    expect((await h.repo.undo(c, null, h.cx, at)).error).toContain("something was committed");
    expect([h.read("a.txt"), h.read("s.txt"), h.read("c.txt")]).toEqual(["1\nagent\n", "2\n", "2\n"]);
    await h.load(); const { undone } = await h.repo.undo(h.file("a.txt"), null, h.cx); h.write("a.txt", "other\n");
    expect(await h.repo.redo(undone, h.cx)).toContain("What it was is saved in");
    expect(h.read("a.txt")).toBe("other\n");
    expect(readFileSync(join(h.dir, undone.folder, "now"), "utf8")).toBe("1\nagent\n");
  });
  test.skipIf(windows)("an agent that writes in the very middle keeps its file, and yours is saved", async () => {
    for (const when of ["hash-object --path", "cat-file blob"]) {
      const h = setup({ "a.txt": "1\n" });
      h.write("a.txt", "mine\n"); await h.load(); h.during(when, "echo agent > a.txt");
      const { error } = await h.repo.undo(h.file("a.txt"), null, h.cx);
      expect(error).toContain("saved in");
      expect(h.read("a.txt")).toBe("agent\n");
      expect(readFileSync(join(h.dir, /saved in (.+)\.$/.exec(error)![1], "now"), "utf8")).toBe("mine\n");
    }
  });
  test.skipIf(windows)("modes and permissions are kept, and links and folders refused", async () => {
    const h = setup({ "run.sh": "1\n", "a.txt": "1\n" });
    chmodSync(join(h.dir, "run.sh"), 0o755); h.write("a.txt", "2\n"); chmodSync(join(h.dir, "a.txt"), 0o600); await h.load();
    const u = await h.repo.undo(h.file("run.sh"), null, h.cx); expect([u.error, lstatSync(join(h.dir, "run.sh")).mode & 0o111]).toEqual([undefined, 0]);
    expect([await h.repo.redo(u.undone, h.cx), lstatSync(join(h.dir, "run.sh")).mode & 0o111]).toEqual([null, 0o111]);
    await h.load(); await h.repo.undo(h.file("a.txt"), null, h.cx); expect(lstatSync(join(h.dir, "a.txt")).mode & 0o777).toBe(0o600);
    h.write("a.txt", "2\n"); await h.load(); rmSync(join(h.dir, "a.txt")); symlinkSync("run.sh", join(h.dir, "a.txt"));
    expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toContain("changed after you read it");
    expect(readlinkSync(join(h.dir, "a.txt"))).toBe("run.sh");
  });
});

test.skipIf(windows)("a repository whose name ends in a space is not its neighbor, and a linked worktree has its own work", async () => {
  const h = setup({ "a.txt": "1\n" }), odd = `${h.dir} `; dirs.push(odd);
  execFileSync("git", ["clone", "-q", h.dir, odd], { env }); writeFileSync(join(odd, "a.txt"), "odd\n");
  h.at.cwd = odd; await h.load();
  expect([h.repo.root, shown(h)]).toEqual([odd, [["a.txt", "-1", "+odd"]]]);
  const tree = join(scratch, "linked"); h.git("worktree", "add", "-q", tree); writeFileSync(join(tree, "a.txt"), "linked\n"); mkdirSync(join(tree, "sub"));
  h.at.cwd = join(tree, "sub"); await h.load();
  expect(shown(h)).toEqual([["a.txt", "-1", "+linked"]]);
  const { undone, error } = await h.repo.undo(h.file("a.txt"), null, h.cx);
  expect([error, readFileSync(join(tree, "a.txt"), "utf8")]).toEqual([undefined, "1\n"]);
  expect(await h.repo.redo(undone, h.cx)).toBe(null);
});

test("a worktree inside the folder is another one, also while it loads and when Files chose it", async () => {
  const h = setup({ "a.txt": "1\n" }), inside = join(h.dir, ".trees/cart"); h.git("worktree", "add", "-q", "-b", "cart", inside);
  // By the long name, as Git answers: the temporary folder of Windows can have a short one.
  const plain = (path: string | null) => path && realpathSync.native(path).replace(/\\/g, "/"), roots = [inside, h.dir];
  h.repo.trees = { look() {}, ready() {}, open() {}, found() {}, holds: (path: string) => plain(path) === plain(inside), within: (path: string) => roots.map(plain).find((root) => `${plain(path)}/`.startsWith(`${root}/`)) ?? null };
  writeFileSync(join(h.dir, "a.txt"), "main\n"); writeFileSync(join(inside, "a.txt"), "cart\n"); mkdirSync(join(h.dir, "sub"));
  await h.load();
  // The worktree itself is no change of the main checkout.
  expect([plain(h.repo.root), shown(h), h.repo.at.left]).toEqual([plain(h.dir), [["a.txt", "-1", "+main"]], 0]);
  // Below the root nothing changes on screen while Git answers.
  h.at.cwd = join(h.dir, "sub"); h.repo.refresh(h.cx); if (!windows) expect(h.repo.root).toBe(h.dir); await h.load();
  // Files chose the other: what is on screen is about this one, so nothing is committed.
  h.at.cwd = inside;
  expect(await h.repo.commit("x", h.cx)).toEqual({ error: "Nothing was committed: this shows another folder by now. Look at its changes first." });
  h.repo.refreshIfDue(h.cx);
  expect([h.repo.root, h.repo.at, h.repo.files]).toEqual([null, null, []]);
  await h.load(); expect([plain(h.repo.root), shown(h)]).toEqual([plain(inside), [["a.txt", "-1", "+cart"]]]);
  expect(await h.repo.commit("in cart", h.cx)).toEqual({});
  expect([h.git("log", "-1", "--format=%s", "cart").trim(), h.git("log", "-1", "--format=%s", "main").trim()]).toEqual(["in cart", "start"]);
});

test("what is on screen belongs to the folder it was read from, and with another one in front nothing is done to it", async () => {
  const h = setup({ "a.txt": "1\n" }), inside = join(h.dir, ".trees/cart"); h.git("worktree", "add", "-q", "-b", "cart", inside);
  const Worktrees = new Function("exec", "globalThis", `${code("worktrees.js")}\nreturn Worktrees`)(async (command: string, args: string[], { cwd }: any) => { const r = spawnSync(command, args, { cwd, env }); return { code: r.status, stdout: r.stdout.toString() }; }, {});
  h.repo.trees = new Worktrees(() => ({ cwd: h.at.cwd, on: null })); h.repo.place = () => h.repo.trees.place();
  writeFileSync(join(h.dir, "a.txt"), "main\n"); await h.load();
  const file = h.file("a.txt"), { at } = h.repo; expect(at).not.toBeNull();
  h.at.cwd = inside;
  // Before anything is drawn, and after.
  for (const drawn of [false, true]) {
    if (drawn) { h.repo.follow(h.cx); expect([h.repo.root, h.repo.at, h.repo.files]).toEqual([null, null, []]); }
    expect((await h.repo.undo(file, null, h.cx, at)).error).toStartWith("Nothing was undone: this shows another folder by now.");
    expect(await h.repo.look(file, () => null, 1)).toBeNull();
    expect(readFileSync(join(h.dir, "a.txt"), "utf8")).toBe("main\n");
  }
  await h.load(); h.at.cwd = h.dir; await h.load(); await h.load();
  // Opened again, it can become another one: nothing is done until that is known.
  h.repo.trees.open(); expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toStartWith("Nothing was undone");
  await h.load(); expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toBeUndefined();
  // Opened while a commit runs its hooks: that is decided all the same.
  writeFileSync(join(h.dir, "a.txt"), "main\n"); await h.load();
  h.repo.busy = true; h.repo.open(h.cx); expect(h.repo.trees.waiting).toBe(true);
  h.repo.refreshIfDue(h.cx); for (let i = 0; i < 400 && h.repo.trees.waiting; i++) await new Promise((done) => setTimeout(done, 5));
  expect(h.repo.trees.waiting).toBe(false); h.repo.busy = false;
  // Of another folder nothing is left, the counts neither.
  await h.load(); expect(h.repo.counts.uncommitted).toBe(1);
  h.at.cwd = tmpdir(); h.repo.refresh(h.cx); expect([h.repo.counts, h.repo.base]).toEqual([{ uncommitted: 0, new: 0, branch: 0 }, null]);
});

test("the whole branch of a worktree starts at the main checkout, whatever its branch is called", async () => {
  const h = setup({ "a.txt": "1\n" }), cart = join(scratch, "cart-of-develop"); h.git("branch", "-qm", "develop"); h.git("worktree", "add", "-q", "-b", "cart", cart);
  writeFileSync(join(cart, "a.txt"), "cart\n"); execFileSync("git", ["-c", "commit.gpgsign=false", "commit", "-qam", "work"], { cwd: cart, env });
  h.at.cwd = cart; await h.load();
  expect([h.repo.view, h.repo.counts.branch, h.repo.base.name, shown(h)]).toEqual(["branch", 1, "develop", [["a.txt", "-1", "+cart"]]]);
});

// Things a second reviewer broke. An agent works at the worst moment, or the repository is an unusual one.
describe("nothing is lost, and nothing false is said", () => {
  const status = (h: any) => h.git("status", "--porcelain"), folder = (h: any, u: any) => join(h.dir, u.folder), hook = (h: any, name: string, text: string) => { h.write(`.git/hooks/${name}`, `#!/bin/sh\n${text}\n`); chmodSync(join(h.dir, `.git/hooks/${name}`), 0o755); };
  test("a snapshot is of one moment", async () => {
    const h = setup({ "f": "1\n" });
    if (!windows) {
      h.during("symbolic-ref -q HEAD", "echo f > .gitignore && $REAL_GIT rm -q --cached f && $REAL_GIT add .gitignore && $REAL_GIT commit -qm agent");
      await h.load(); expect(h.all()).toEqual([]);
    }
    // A conflict that came and went between two questions is not text to commit.
    const m = setup(); m.git("checkout", "-qb", "other"); m.write("a.txt", "theirs\n"); m.git("commit", "-qam", "t"); m.git("checkout", "-q", "main"); m.write("a.txt", "ours\n"); m.git("commit", "-qam", "o");
    m.before = (name) => { if (name === "snap") try { m.git("merge", "other"); } catch {} };
    await m.load(); m.before = null; m.git("merge", "--abort");
    expect([m.repo.conflicts, m.file("a.txt")?.conflict]).toEqual([true, true]);
    expect(await m.repo.commit("x", m.cx)).toBe(null);
  });
  test("one file git can't read is said, and the others are as they are on disk, not as they were staged", async () => {
    const h = setup({ "a": "base\n", ".gitattributes": "bad filter=test\n" });
    h.write("a", "staged\n"); h.git("add", "a"); h.write("a", "working\n"); h.write("bad", "x\n"); h.git("config", "filter.test.clean", "false"); h.git("config", "filter.test.required", "true");
    await h.load();
    expect([texts(h.file("a")), h.file("bad").note]).toEqual([["-base", "+working"], "Too large or unreadable to show"]);
    expect((await h.repo.commit("x", h.cx)).note).toContain("1 file git could not take in");
    expect([h.git("show", "HEAD:a"), h.git("show", ":a")]).toEqual(["working\n", "working\n"]);
  });
  test("temporary files stay out of the repository", async () => {
    const h = setup(); h.write("a.txt", "2\n"); h.env.TMPDIR = h.dir.replace(/\\/g, "/");
    await h.load(); expect(h.all().map((f: any) => f[0])).toEqual(["a.txt"]);
    expect(await h.repo.commit("x", h.cx)).toEqual({}); expect(status(h)).toBe("");
    h.git("config", "core.splitIndex", "true"); h.git("update-index", "--split-index");
    const shared = () => readdirSync(join(h.dir, ".git")).filter((n) => /^(sharedindex|apollo-index)/.test(n)).length, n = shared();
    for (const text of ["3\n", "4\n", "5\n"]) { h.write("a.txt", text); h.write("n.txt", text); await h.load(); }
    expect(shared()).toBe(n);
  });
  test.skipIf(windows)("a huge file is left out whatever its name", async () => {
    const h = setup(); h.write("huge\nfile", Buffer.alloc(21 << 20)); h.write("huge", "small\n"); await h.load();
    expect(h.file("huge").note).toBe(undefined); expect(h.file("huge\nfile").note).toContain("unreadable");
    await h.repo.commit("x", h.cx); expect(h.git("ls-tree", "-z", "--name-only", "HEAD").split("\0")).toEqual(["a.txt", "huge", ""]);
  });
  test("a commit: another branch, a locked index, a file and a folder of one name", async () => {
    const h = setup({ "a.txt": "1\n", "x": "1\n" }); h.write("a.txt", "2\n"); await h.load(); h.git("checkout", "-qb", "other");
    expect((await h.repo.commit("x", h.cx)).error).toContain("another branch");
    await h.load(); h.write(".git/index.lock", ""); expect((await h.repo.commit("x", h.cx)).error).toContain("Git is busy");
    expect(existsSync(join(h.dir, ".git/index.lock"))).toBe(true); rmSync(join(h.dir, ".git/index.lock"));
    expect(h.git("log", "--format=%s").trim()).toBe("start");
    h.write("x", "staged\n"); h.git("add", "x"); rmSync(join(h.dir, "x")); h.write("x/a", "a\n"); h.write("x/b", "b\n"); await h.load();
    for (const paths of [["x/a"], ["x"]]) { expect((await h.repo.commit("x", h.cx, paths)).error).toContain("Tick both sides"); await h.load(); }
    expect(h.git("show", ":x")).toBe("staged\n");
    expect(await h.repo.commit("x", h.cx, ["x", "x/a", "x/b"])).toEqual(expect.objectContaining({ error: expect.stringContaining("staged version") }));
    await h.load(); expect(await h.repo.commit("x", h.cx)).toEqual({}); expect(status(h)).toBe("");
  }, 60000);
  test("committing everything takes a file staged earlier, but not over one staged since", async () => {
    const h = setup(); h.write("a.txt", "staged\n"); h.git("add", "a.txt"); h.write("a.txt", "shown\n"); await h.load(); const { at } = h.repo;
    h.write("a.txt", "later\n"); h.git("add", "a.txt"); h.write("a.txt", "shown\n");
    expect((await h.repo.commit("x", h.cx, null, at)).error).toContain("a.txt has a staged version"); expect(h.git("show", ":a.txt")).toBe("later\n");
    await h.load(); expect(await h.repo.commit("x", h.cx)).toEqual({}); expect([h.git("show", "HEAD:a.txt"), status(h)]).toEqual(["shown\n", ""]);
  });
  test.skipIf(windows)("hooks: one that commits too, and one that takes more along", async () => {
    const h = setup({ "a.txt": "1\n", "other": "1\n" }); h.write("a.txt", "2\n"); await h.load();
    hook(h, "post-commit", "unset GIT_INDEX_FILE; $(command -v git) update-ref HEAD $(git commit-tree -p HEAD -m agent HEAD^{tree})");
    expect(await h.repo.commit("mine", h.cx)).toEqual({}); expect(h.git("log", "--format=%s").trim().split("\n")).toEqual(["agent", "mine", "start"]);
    rmSync(join(h.dir, ".git/hooks/post-commit"));
    h.write("a.txt", "3\n"); h.write("other", "onlystaged\n"); h.git("add", "other"); h.write("other", "working\n"); await h.load(); hook(h, "pre-commit", "git add other");
    expect((await h.repo.commit("x", h.cx, ["a.txt"])).note).toContain("hook"); expect([h.git("show", ":other"), h.read("other")]).toEqual(["onlystaged\n", "working\n"]);
  });
  test.skipIf(windows)("undo: the folder is renamed, the file is written, or a folder takes its name", async () => {
    let h = setup({ "d/a": "1\n" }); h.write("d/a", "shown\n"); await h.load(); h.write("d/a", "later\n"); h.during("hash-object --path", "mv d renamed");
    expect((await h.repo.undo(h.file("d/a"), null, h.cx)).error).toContain("changed after you read it"); expect(h.read("renamed/a")).toBe("later\n");
    h = setup(); h.write("a.txt", "shown\n"); await h.load(); h.write("a.txt", "newer\n"); h.during("hash-object --path", "echo latest > a.txt");
    const { error } = await h.repo.undo(h.file("a.txt"), null, h.cx); expect(h.read("a.txt")).toBe("latest\n");
    expect(readFileSync(join(h.dir, /saved in (.+)\.$/.exec(error)![1], "now"), "utf8")).toBe("newer\n");
    h = setup(); h.write("a.txt", "shown\n"); await h.load(); h.during("cat-file blob", "mkdir a.txt");
    expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toContain("saved in"); expect(readdirSync(join(h.dir, "a.txt"))).toEqual([]);
    h = setup(); h.write("a.txt", "shown\n"); await h.load(); h.during("cat-file blob", "$REAL_GIT add a.txt || echo refused > r");
    expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toBe(undefined); expect([h.read("r"), h.read("a.txt")]).toEqual(["refused\n", "one\ntwo\nthree\n"]);
  });
  test.skipIf(windows)("undo where files can't be linked, and never through a link", async () => {
    const h = setup({ "a.txt": "1\n", "d/a": "1\n" }); h.write("a.txt", "shown\n"); await h.load(); h.during("no such thing", ":");
    for (const tool of ["link", "ln"]) { writeFileSync(join(h.bin(), tool), "#!/bin/sh\nexit 1\n"); chmodSync(join(h.bin(), tool), 0o755); }
    expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toContain("can't link files"); expect(h.read("a.txt")).toBe("shown\n");
    const far = realpathSync(mkdtempSync(join(tmpdir(), "changes-far-"))); dirs.push(far); writeFileSync(join(far, "a"), "2\n");
    h.write("d/a", "2\n"); await h.load(); renameSync(join(h.dir, "d"), join(h.dir, "was")); symlinkSync(far, join(h.dir, "d"));
    expect((await h.repo.undo(h.file("d/a"), null, h.cx)).error).toContain("can't be undone here"); expect(readFileSync(join(far, "a"), "utf8")).toBe("2\n");
  });
  test.skipIf(windows)("undo: filters, a file that can't be written, and modes git ignores", async () => {
    let h = setup({ "a": "base\n", ".gitattributes": "a filter=one\n" }); h.git("config", "filter.one.clean", "sed -n 1p"); h.write("a", "shown\n"); await h.load(); h.write("a", "shown\nnewer\n");
    expect((await h.repo.undo(h.file("a"), null, h.cx)).error).toContain("git does not show"); expect(h.read("a")).toBe("shown\nnewer\n");
    h = setup(); h.write("a.txt", "2\n"); chmodSync(join(h.dir, "a.txt"), 0o444); await h.load();
    const u = await h.repo.undo(h.file("a.txt"), null, h.cx); expect([u.error, h.read("a.txt"), lstatSync(join(h.dir, "a.txt")).mode & 0o777]).toEqual([undefined, "one\ntwo\nthree\n", 0o444]);
    h = setup(); h.git("config", "core.filemode", "false"); h.write("a.txt", "2\n"); chmodSync(join(h.dir, "a.txt"), 0o755); await h.load();
    await h.repo.undo(h.file("a.txt"), null, h.cx); expect(lstatSync(join(h.dir, "a.txt")).mode & 0o777).toBe(0o755);
  });
  test("put back: only over what undo left, with nothing thrown away", async () => {
    const h = setup(), undo = async () => { h.write("a.txt", "mine\n"); await h.load(); return (await h.repo.undo(h.file("a.txt"), null, h.cx)).undone; };
    if (!windows) for (const mode of [0o755, 0o600]) { const u = await undo(); chmodSync(join(h.dir, "a.txt"), mode); expect(await h.repo.redo(u, h.cx)).toContain("changed since"); expect(lstatSync(join(h.dir, "a.txt")).mode & 0o777).toBe(mode); chmodSync(join(h.dir, "a.txt"), 0o644); }
    let u = await undo(); expect(await h.repo.redo(u, h.cx)).toBe(null); expect([h.read("a.txt"), readFileSync(join(folder(h, u), "was"), "utf8")]).toEqual(["mine\n", "one\ntwo\nthree\n"]);
    u = await undo(); rmSync(join(folder(h, u), "mine")); expect(await h.repo.redo(u, h.cx)).toContain("not there any more"); expect(h.read("a.txt")).toBe("one\ntwo\nthree\n");
    h.write("n.txt", "n\n"); await h.load(); u = (await h.repo.undo(h.file("n.txt"), null, h.cx)).undone; rmSync(folder(h, u), { recursive: true }); expect(await h.repo.redo(u, h.cx)).toContain("not there any more");
    // Committed as it is now: that is not what undo left.
    rmSync(join(h.dir, "a.txt")); await h.load(); u = (await h.repo.undo(h.file("a.txt"), null, h.cx)).undone; h.write("a.txt", "4\n"); h.git("commit", "-qam", "agent"); h.write("a.txt", "one\ntwo\nthree\n");
    expect(await h.repo.redo(u, h.cx)).toContain("changed since"); expect(existsSync(join(h.dir, "a.txt"))).toBe(true);
  });
  test("the last look: comments given while a file is ticked, the time it says, and one git threw away", async () => {
    const h = setup({ "a": "1\n", "b": "1\n" }); h.write("a", "2\n"); h.write("b", "2\n"); await h.load(); await h.see(h.file("a"), 60);
    h.write("a", "3\n"); await h.load(); await h.see(h.file("b"), 180); expect(h.kept.review.seen.at).toBe(60);
    h.before = (name) => { if (name === "set") { h.before = null; h.give(200); } }; await h.see(h.file("a"), 210); expect(h.kept.review.seen.tree).toBe(h.repo.at.tree);
    expect(h.kept.review.seen).toEqual(expect.objectContaining({ at: 200, given: true })); h.write("b", "3\n"); await h.open(); expect(h.repo.counts.new).toBe(1);
    h.kept.review = { ...h.kept.review, seen: { at: 5, head: null, given: false, tree: "1".repeat(40), paths: ["a"] } }; await h.open(); await h.see(h.file("a"), 300); h.write("a", "9\n"); await h.open();
    expect(h.repo.counts.new).toBe(1);
  });
  test("a file that is only left out now is not called deleted", async () => {
    const h = setup(); h.write("big", "before\n"); h.write("log", "x\n"); h.write("gone", "x\n"); await h.load(); h.give();
    h.write("big", Buffer.alloc(21 << 20)); h.write(".git/info/exclude", "log\n"); rmSync(join(h.dir, "gone")); h.repo.choose("new", h.cx); await h.load();
    expect(h.all()).toEqual([["big", "A", 0, 0, "Too large or unreadable to show"], ["gone", "D", 0, 1, undefined]]);
  });
  test("a branch with a bracket in its name, one checked out during the commit, and one before an undo", async () => {
    const h = setup(); h.git("checkout", "-qb", "work]x"); h.write("a.txt", "2\n"); await h.load();
    if (!windows) {
      hook(h, "post-commit", "git update-ref HEAD $(git commit-tree -p HEAD -m agent HEAD^{tree})");
      expect(await h.repo.commit("mine", h.cx)).toEqual({}); expect(h.git("log", "--format=%s").trim().split("\n")).toEqual(["agent", "mine", "start"]); rmSync(join(h.dir, ".git/hooks/post-commit"));
      h.write("a.txt", "3\n"); await h.load(); h.during(" commit ", "$REAL_GIT symbolic-ref HEAD refs/heads/main && $REAL_GIT update-ref HEAD work]x");
      expect((await h.repo.commit("there", h.cx)).note).toContain("It went to main"); h.write("a.txt", "4\n"); await h.load();
    }
    const file = h.file("a.txt"), { at } = h.repo; h.git("checkout", "-qb", "later");
    expect((await h.repo.undo(file, null, h.cx, at)).error).toContain("another branch"); expect(h.read("a.txt")).not.toBe("one\ntwo\nthree\n");
  });
  test("a file staged under the name of a folder is not pushed out", async () => {
    for (const paths of [["x/a"], null]) {
      const h = setup(); h.write("x/a", "a\n"); h.write("n", "n\n"); await h.load(); const { at } = h.repo;
      rmSync(join(h.dir, "x"), { recursive: true }); h.write("x", "only staged\n"); h.git("add", "x"); rmSync(join(h.dir, "x")); h.write("x/a", "a\n");
      expect((await h.repo.commit("x", h.cx, paths, at)).error).toContain("staged version"); expect(h.git("show", ":x")).toBe("only staged\n");
    }
    if (windows) return;
    const h = setup({ "a": "1\n" }); h.write("a", "2\n"); h.write("x", "new stage\n"); h.git("add", "x"); rmSync(join(h.dir, "x")); h.write("x/a", "a\n"); await h.load(); hook(h, "pre-commit", "git add x/a");
    expect((await h.repo.commit("x", h.cx, ["a"])).note).toContain("hook"); expect(h.git("show", ":x")).toBe("new stage\n"); expect(h.git("show", ":a")).toBe("2\n");
  });
  test.skipIf(windows)("a snapshot taken while someone commits or merges", async () => {
    const h = setup({ "f": "1\n" }); hook(h, "post-commit", "touch started; sleep 1"); h.write(".gitignore", "f\nstarted\n"); h.git("add", ".gitignore"); h.git("rm", "-q", "--cached", "f");
    const lock = join(h.dir, ".git/index.lock"); // As a commit of only some files does it: HEAD first, then the index.
    writeFileSync(lock, ""); setTimeout(() => rmSync(lock), 0); await h.load(); expect(h.file("f").status).toBe("D"); rmSync(join(h.dir, ".git/hooks/post-commit"));
    const m = setup(); m.git("checkout", "-qb", "other"); m.write("a.txt", "theirs\n"); m.git("commit", "-qam", "t"); m.git("checkout", "-q", "main"); m.write("a.txt", "ours\n"); m.git("commit", "-qam", "o"); m.write("n", "n\n");
    m.during(" add -A ", "$REAL_GIT merge -q other"); await m.load(); expect([m.repo.conflicts, m.file("a.txt").conflict]).toEqual([true, true]);
  });
  test("a file called =, with a conflict, huge, ignored or commented on", async () => {
    const h = setup({ "=": "1\n" }); h.git("checkout", "-qb", "other"); h.write("=", "theirs\n"); h.git("commit", "-qam", "t"); h.git("checkout", "-q", "main"); h.write("=", "ours\n"); h.git("commit", "-qam", "o"); try { h.git("merge", "other"); } catch {}
    await h.load(); expect([h.repo.conflicts, h.all().length]).toEqual([true, 1]); h.git("merge", "--abort");
    const names = ["=2", "log", "small", ...windows ? [] : ["f\nx"]]; for (const n of names) h.write(n, "code\n"); await h.load();
    h.kept.about = names.map((n, i) => ({ ...newComment(h.file(n), h.file(n).hunks[0].lines[0], "?", `c${i}`), given: { to: "Claude", at: 1 } })); h.give();
    for (const n of names) h.write(n, Buffer.alloc(21 << 20)); h.write("log", "code\n"); h.write(".git/info/exclude", "log\n"); await h.open();
    expect(h.all().every((f: any) => f[1] !== "D")).toBe(true); expect(h.repo.counts.new).toBe(names.length - 1);
    for (const [path, placed] of placeComments(h.repo.files, h.kept.about, h.repo.now)) expect([path, [...placed.values()].flat().map((p: any) => p.changed)]).toEqual([path, [null]]);
    for (const n of names) expect(h.repo.touched.now.has(n)).toBe(true);
  });
  test("what was asked for earlier is not listed when it is over", async () => {
    const h = setup(); h.write("n", "n\n"); h.before = (name) => { if (name === "snap") { h.git("add", "n"); h.git("commit", "-qm", "agent"); } }; await h.load(); h.before = null; expect(h.all()).toEqual([]);
    h.write("a.txt", "staged\n"); h.git("add", "a.txt"); h.write("a.txt", "one\ntwo\nthree\n"); await h.load(); expect(h.all()).toEqual([["a.txt", "M", 0, 0, expect.stringContaining("Staged")]]);
  });
  test("a comment on a deleted file, and one between two changes that git would join", async () => {
    const h = setup({ "gone": "x\n", "a": "1\n2\ncode\n4\n5\n" }); h.git("config", "diff.interHunkContext", "3"); rmSync(join(h.dir, "gone")); h.write("a", "1\n2\ncode\n4\n5\n6\n"); await h.load();
    const on = (path: string, text: string) => ({ ...newComment(h.file(path), h.file(path).hunks[0].lines.find((l: any) => l.text === text), "?", path), given: { to: "Claude", at: 1 } }); h.kept.about = [on("gone", "x"), on("a", "code")]; h.give();
    const judged = async () => { await h.open(); const placed = placeComments(h.repo.files, h.kept.about, h.repo.now); return ["gone", "a"].map((p) => [...placed.get(p).values()].flat()[0].changed); };
    h.write("n", "n\n"); h.write("a", "1\ntwo\ncode\nfour\n5\n6\n"); expect(await judged()).toEqual([false, false]);
    h.write("gone", "back\n"); expect((await judged())[0]).toBe(true);
  });
  test.skipIf(windows)("stopped in the middle of an undo, the file is back", async () => {
    const h = setup(); h.write("a.txt", "mine\n"); await h.load(); h.during("hash-object --path", "ps -o ppid= -p $(ps -o ppid= -p $$) | xargs kill -TERM"); expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toBeTruthy();
    expect(h.read("a.txt")).toBe("mine\n"); expect(existsSync(join(h.dir, ".git/index.lock"))).toBe(false);
  });
  test.skipIf(windows)("a merge that is over again, and a stash, while a snapshot is made", async () => {
    const m = setup(); m.git("checkout", "-qb", "other"); m.write("a.txt", "theirs\n"); m.git("commit", "-qam", "t"); m.git("checkout", "-q", "main"); m.write("a.txt", "ours\n"); m.git("commit", "-qam", "o"); m.write("n", "n\n");
    m.during(" add -A ", "$REAL_GIT merge -q other; (sleep 0.3; $REAL_GIT merge --abort) > /dev/null 2>&1 &"); await m.load(); for (let i = 0; i < 5 && m.repo.conflicts; i++) { await new Promise((done) => setTimeout(done, 300)); await m.load(); }
    expect([m.repo.conflicts, m.all().map((f: any) => f[0])]).toEqual([false, ["n"]]);
    const h = setup(); h.write("local.conf", "1\n"); h.git("add", "local.conf"); h.write(".gitignore", "local.conf\n"); h.write("a.txt", "2\n");
    h.during(" add -A ", "$REAL_GIT stash push -q -u && echo local.conf > .gitignore && echo mine > local.conf"); await h.load(); expect(h.all().map((f: any) => f[0])).toEqual([".gitignore"]);
  });
  test("an editor that still has the file open does not change what is put back", async () => {
    const h = setup(); h.git("config", "core.autocrlf", "true"); h.write("a.txt", "original\r\n"); await h.load(); const fd = openSync(join(h.dir, "a.txt"), "r+");
    const { undone, error } = await h.repo.undo(h.file("a.txt"), null, h.cx); if (windows && error) { closeSync(fd); return; } // There an open file can't be moved.
    writeSync(fd, "later!!!\r\n", 0); closeSync(fd); expect(await h.repo.redo(undone, h.cx)).toBe(null);
    expect([h.read("a.txt"), readFileSync(join(folder(h, undone), windows ? "mine" : "now"), "utf8")]).toEqual(["original\r\n", windows ? "original\r\n" : "later!!!\r\n"]);
  });
  test("a comment on another repository's commit", async () => {
    const h = setup(), inner = setup(); h.git("-c", "protocol.file.allow=always", "submodule", "add", "-q", inner.dir.replace(/\\/g, "/"), "sub"); h.git("commit", "-qm", "sub");
    const move = () => execFileSync("git", ["commit", "-q", "--allow-empty", "-m", "x"], { cwd: join(h.dir, "sub"), env }); move(); await h.load();
    const file = h.file("sub"), line = file.hunks[0].lines.find((l: any) => l.kind === "+"); h.kept.about = [{ ...newComment(file, line, "?", "c"), given: { to: "Claude", at: 1 } }]; h.give();
    const judged = async () => { h.write("n", `${Math.random()}`); await h.open(); return [...placeComments(h.repo.files, h.kept.about, h.repo.now).get("sub").values()].flat()[0].changed; };
    expect(await judged()).toBe(false); move(); expect(await judged()).toBe(true);
  }, 30000);
  test("ticking a file that replaced a folder does not tick what was in it", async () => {
    const h = setup({ "d/a": "1\n", "d/b": "1\n", "f": "1\n" }); h.write("f", "2\n"); await h.load(); h.give(); rmSync(join(h.dir, "d"), { recursive: true }); h.write("d", "d\n"); await h.open();
    const count = h.repo.counts.new, next = await h.repo.look(h.file("d"), () => h.kept.review.seen, 9); expect([count, next.error]).toEqual([3, expect.stringContaining("same name")]);
  });
  test.skipIf(windows)("files taken away and written again while a snapshot is made, with the index as it was", async () => {
    const h = setup({ ".gitattributes": "b filter=pause\n", "z": "z\n" }), filter = join(h.dir, ".git/filter");
    h.write(".git/filter", `#!/bin/sh\nif [ -z "$ACTING" ] && [ ! -e .git/ran ]; then case "$GIT_INDEX_FILE" in *apollo-index*) (unset GIT_DIR GIT_INDEX_FILE GIT_PREFIX; export ACTING=1; git stash push -q -u; echo new > c) > .git/ran 2>&1;; esac; fi\ncat\n`);
    chmodSync(filter, 0o755); h.git("config", "filter.pause.clean", ".git/filter"); for (const n of ["a", "b", "c"]) h.write(n, "untracked\n");
    await h.load(); expect(h.all().map((f: any) => f[0])).toEqual(["c"]); expect(texts(h.file("c"))).toEqual(["+new"]);
  });
  test.skipIf(windows)("a file put back while a snapshot is made is not deleted by the commit", async () => {
    const h = setup({ "a": "base\n", "b": "base\n", "c": "base\n", ".gitattributes": "b filter=pause\n" }); rmSync(join(h.dir, "a")); h.write("b", "edited\n"); h.write("c", "before\n");
    h.write(".git/filter", `#!/bin/sh\ncase "$GIT_INDEX_FILE" in *apollo-index*) if [ ! -e .git/ran ]; then : > .git/ran; (unset GIT_DIR GIT_INDEX_FILE GIT_PREFIX; git show HEAD:a > a; echo after > c); fi;; esac\ncat\n`);
    chmodSync(join(h.dir, ".git/filter"), 0o755); h.git("config", "filter.pause.clean", ".git/filter"); await h.load(); expect(h.all().map((f: any) => f[0])).toEqual(["b", "c"]);
    expect(await h.repo.commit("x", h.cx)).toEqual({}); expect([h.git("show", "HEAD:a"), h.git("show", "HEAD:c"), status(h)]).toEqual(["base\n", "after\n", ""]);
    // Also when git ignores it now, and with a line break in its name.
    for (const name of ["x.log", "-x.log", "-é.log", " é .log", "line\nname.log", "line\x01name.log", `"100%d" \\n\\\\ é\t.log`]) {
      const m = setup({ [name]: "x\n" }); m.write(".gitignore", "*.log\n"); m.git("add", ".gitignore"); m.git("commit", "-qm", "ignore"); renameSync(join(m.dir, name), join(m.dir, ".git/aside"));
      m.env.NAME = name; m.during("diff-files --raw", 'mv .git/aside "./$NAME"'); await m.load(); expect(m.all()).toEqual([]);
    }
  });
  test("a file written all the time, and a folder that became another repository, do not hold a snapshot up", async () => {
    const h = setup({ "a.txt": "1\n", "d/x": "x\n" }); rmSync(join(h.dir, "d"), { recursive: true }); h.write("d/y", "y\n"); h.write("a.txt", "2\n");
    execFileSync("git", ["init", "-q"], { cwd: join(h.dir, "d"), env }); await h.load(); expect(h.repo.waiting).toBe(null); expect(h.file("a.txt")).toBeTruthy();
    if (windows) return;
    h.during("never", ":"); const git = join(h.bin(), "git");
    writeFileSync(git, readFileSync(git, "utf8").replace("exec ", `if [ "$1" = diff-files ]; then echo more >> "$HERE/a.txt"; fi\nexec `)); await h.load(); expect(h.repo.waiting).toBe(null); expect(h.file("a.txt").add).toBeGreaterThan(1);
  });
  test("while git is locked or never still, what is on screen stays, and an empty page says why", async () => {
    const h = setup(), lock = join(h.dir, ".git/index.lock"); h.write("a.txt", "2\n"); writeFileSync(lock, ""); await h.load();
    expect([h.repo.root, h.repo.waiting]).toEqual([null, expect.stringContaining("index.lock")]);
    rmSync(lock); await h.load(); expect([h.repo.waiting, h.all().length]).toEqual([null, 1]); const tree = h.repo.at.tree;
    writeFileSync(lock, ""); h.write("a.txt", "3\n"); await h.load(); expect([h.repo.at.tree, texts(h.file("a.txt")).at(-1)]).toEqual([tree, "+2"]); rmSync(lock);
    if (windows) return;
    const m = setup(); m.write("b", "b\n"); m.during("never", ":"); const git = join(m.bin(), "git");
    writeFileSync(git, readFileSync(git, "utf8").replace("exec ", `if [ "$1" = add ] && [ "$2" = -A ]; then (unset GIT_INDEX_FILE GIT_EXEC_PATH GIT_DIR; cd "$HERE" && echo x >> a.txt && "$REAL_GIT" add a.txt); fi\nexec `)); await m.load();
    expect([m.repo.root, m.repo.waiting]).toEqual([null, expect.stringContaining("Git is at work")]);
  });
  test.skipIf(windows)("something written into the file while an undo looks at it is not taken for what was on screen", async () => {
    const h = setup({ "a.txt": "old\n" }); h.write("a.txt", "mine\n"); await h.load(); h.during("never", ":"); const git = join(h.bin(), "git"), fd = openSync(join(h.dir, "a.txt"), "r+");
    writeFileSync(git, readFileSync(git, "utf8").replace("exec ", `[ "$1" = -c ] || case " $* " in *" hash-object --path"*) "$REAL_GIT" "$@"; for f in "$HERE"/.git/apollo-undo/*/now; do echo later > "$f"; done; exit 0;; esac\nexec `));
    expect((await h.repo.undo(h.file("a.txt"), null, h.cx)).error).toContain("changed after you read it"); closeSync(fd); expect(h.read("a.txt")).toBe("later\n");
  });
  test("each view lists a file once, and says which files it has no room for", async () => {
    const h = setup({ "a": "trunk\n", "z": "z\n" }); h.git("checkout", "-qb", "topic"); h.write("a", "branch\n"); h.git("commit", "-qam", "b"); h.write("a", "stage\n"); h.git("add", "a"); h.write("a", "branch\n");
    await h.open(); expect(h.all().map((f: any) => f[0])).toEqual(["a"]); h.repo.choose("branch", h.cx); await h.load(); expect([h.all(), h.repo.counts.branch]).toEqual([[["a", "M", 1, 1, undefined]], 1]);
    h.write("z", "2\n"); await h.open(); const f = h.file("z"), c = { ...newComment(f, f.hunks[0].lines[1], "?", "c"), given: { to: "Claude", at: 1 } }; h.kept.about = [c]; h.give();
    for (let i = 0; i < 1000; i++) h.write(`f${i}`, "n\n"); h.write("z", "3\n"); h.git("add", "-A"); h.git("commit", "-qm", "agent");
    for (const view of ["new", "branch"]) { h.repo.choose(view, h.cx); await h.load(); expect([h.repo.view, h.file("z"), h.repo.listed.has("z")]).toEqual([view, undefined, true]); }
  });
  test("more files with comments than can be asked about, and one called constructor", async () => {
    const h = setup(), names = Array.from({ length: 101 }, (_, i) => `n${i}`); for (const n of names) h.write(n, "x\n"); h.write("constructor", "1\n"); await h.load();
    expect(review.wasViewed(readReview(null), h.file("constructor"))).toBe(false);
    h.kept.about = names.map((n) => ({ ...newComment(h.file(n), h.file(n).hunks[0].lines[0], "?", n), given: { to: "Claude", at: 1 } })); h.give(); h.write(".git/info/exclude", "n100\n"); h.write("constructor", "2\n"); await h.open();
    expect([...placeComments(h.repo.files, h.kept.about, h.repo.now).get("n100").values()].flat()[0].changed).toBe(null); expect(h.repo.touched.now.has("n100")).toBe(true);
    await h.see(h.file("constructor")); expect(h.kept.review.seen.tree).toBeTruthy();
  });
});
