import { test, expect } from "bun:test";
import { readFile } from "node:fs/promises";
import { chunkPath, newFile, order, parseFile, replaced, splitDiff, tidy, unquote } from "../defaults/mods/changes/diff.js";

const source = await readFile(new URL("../defaults/mods/changes/repo.js", import.meta.url), "utf8");
const editorsSource = await readFile(new URL("../defaults/mods/changes/editors.js", import.meta.url), "utf8");
const filesSource = await readFile(new URL("../defaults/mods/files/main.js", import.meta.url), "utf8");

// A timer turn runs every promise continuation that is ready.
const settled = () => new Promise(resolve => setTimeout(resolve));
const held = () => { let release!: () => void; const wait = new Promise<void>(resolve => { release = resolve; }); return { wait, release }; };
const never = new Promise<void>(() => {});
type Answer<T> = T & { wait?: Promise<void>; fail?: boolean };

// The panel on a machine with git repos /repo-a and /repo-b; any other folder is not a repo.
// Each git status in a repo, and each read of a file's diff, takes the next answer queued for it, after its
// wait; without one, a repo has one untracked file (a.txt, b.txt) and a file reads "text".
async function panel(statuses: Record<string, Answer<{ files: string[] }>[]> = {}, reads: Record<string, Answer<{ text: string }>[]> = {}, both = false, startDelay = 50) {
  const at = { cwd: "/repo-a", active: true };
  const directoryEntries = new Set(["a.txt"]);
  const asked: string[] = [], vm = {};
  const last = new Map<string, string[]>();
  let now = 1, made = 0;
  const sleepers: { at: number, wake: () => void }[] = [];
  const watches = new Set<(paths: string[]) => void>();
  const define = (source: string) => new Function("View", "InputState", "spaces", "panes", "focused", "exec", "readTextFile", "watchFolder", "window", "globalThis", "Date", "chunkPath", "newFile", "order", "parseFile", "replaced", "splitDiff", "location", "Worktrees", "Switcher", "layout", "tidy", "unquote", "script", "ScrollHandle", "nextCommand",
    source.replace(/^import .*;\n/gm, "").replace("export default class", "return class").replace("export class Repo", "return class Repo").replace("export function", "function"))(
    class {},
    { new: () => ({ on() {}, value: () => "", set_value() {} }) },
    () => [{ active: true, folder: at.cwd, machine: null }], () => [], () => null,
    async (command: string, args: string[], { cwd }: { cwd: string } = { cwd: "" }) => {
      if (command === "sh") return { code: 0, stdout: [...directoryEntries].map(entry => `f\0${entry}\0`).join(""), stderr: "" };
      const repo = /^\/repo-[ab]/.exec(cwd)?.[0];
      if (!repo) return { code: 128, stdout: "", stderr: "not a git repository" };
      if (args.includes("--show-toplevel")) return { code: 0, stdout: `${repo}\n`, stderr: "" };
      if (args.includes("status")) {
        asked.push(repo);
        const answer = statuses[repo]?.shift() ?? { files: [`${repo.slice(-1)}.txt`] };
        await answer.wait;
        if (answer.fail) return { code: 128, stdout: "", stderr: "fatal: bad object HEAD" };
        last.set(repo, answer.files);
        return { code: 0, stdout: answer.files.map(f => `?? ${f}\0`).join(""), stderr: "" };
      }
      if (args.includes("diff-tree")) {
        const chunks = await Promise.all((last.get(repo) ?? []).map(async f => {
          const read = reads[`${repo}/${f}`]?.shift() ?? { text: "text\n" };
          await read.wait;
          return `diff --git a/${f} b/${f}\nnew file mode 100644\n--- /dev/null\n+++ b/${f}\n@@ -0,0 +1 @@\n+${read.text}`;
        }));
        return { code: 0, stdout: chunks.join(""), stderr: "" };
      }
      if (args.includes("HEAD")) return { code: 128, stdout: "", stderr: "no HEAD" };
      return { code: 0, stdout: "", stderr: "" };
    },
    async (path: string) => {
      const answer = reads[path]?.shift() ?? { text: "text\n" };
      await answer.wait;
      return answer.text;
    },
    () => {
      let deliver!: (paths: string[]) => void;
      const promise = new Promise<string[]>(resolve => { deliver = resolve; watches.add(resolve); });
      return Object.assign(promise, { cancel() { watches.delete(deliver); deliver([]); } });
    },
    () => ({ active: at.active }), vm, { now: () => now }, chunkPath, newFile, order, parseFile, replaced, splitDiff,
    // Which worktree it is has tests of its own.
    () => ({ cwd: at.cwd, on: null }), class { constructor(front: () => any) { this.place = front; } place: () => any; trees = []; ready() {} look() {} found() {} }, class { news = null; }, () => null, tidy, unquote,
    // A snapshot of what the last status said; each one holds other contents.
    async (_name: string, _args: string[], { root }: { root: string }) => {
      const files = last.get(root) ?? [], id = (++made).toString(16).padStart(40, "0"), none = "0".repeat(40);
      return { ok: true, code: null, error: "", out: `\n${id}\n\n\n${"e".repeat(40)}\n\nrefs/heads/main\n${none}\n=\n${files.map(f => `:000000 100644 ${none} ${id} A\t${f}\n`).join("")}=\n=\n=\n=\n=\n=\n=\n=\n.\n` };
    },
    { new: () => ({}) }, () => new Promise(() => {}),
  );
  const Repo = define(source), view = new Repo(() => ({ cwd: at.cwd, on: null }), () => {});
  const ticks: ((cx: unknown) => void)[] = [];
  const cx = {
    focus_handle: () => ({}),
    timer: { every(_interval: number, tick: (cx: unknown) => void) { ticks.push(tick); } },
    sleep(ms: number) { return new Promise<void>(wake => sleepers.push({ at: now + ms, wake })); },
    notify() {},
    spawn(task: (cx: unknown) => Promise<unknown>) {
      let done = false;
      task(cx).finally(() => { done = true; });
      return { is_done: () => done };
    },
  };
  const wait = async (ms: number) => {
    const until = now + ms;
    for (;;) {
      sleepers.sort((a, b) => a.at - b.at);
      const next = sleepers[0];
      if (!next || next.at > until) break;
      now = next.at;
      sleepers.shift()?.wake();
      await settled();
    }
    now = until;
    await settled();
  };
  view.start(cx);
  const files = both ? new (define(filesSource))() : null;
  files?.init({}, cx);
  await settled();
  await wait(startDelay);
  const show = async (cwd: string) => { at.cwd = cwd; view.refresh(cx); await settled(); await wait(50); };
  const edit = async (name = "a.txt") => {
    now++;
    directoryEntries.add(name);
    const listeners = [...watches];
    watches.clear();
    for (const deliver of listeners) deliver([`${at.cwd}/${name}`]);
    await settled();
  };
  return {
    view, files, cx, show, asked, edit, at,
    wait,
    poll: async () => { for (const tick of ticks) tick(cx); await settled(); await wait(50); },
    paths: () => view.files.map((f: { path: string }) => f.path),
    preview: () => view.files.flatMap((f: any) => f.hunks.flatMap((h: any) => h.lines.map((l: any) => l.text))),
  };
}

test("Changes follows a space switch while the last repo's preview never finishes", async () => {
  const h = await panel({}, { "/repo-a/a.txt": [{ text: "", wait: never }] });
  expect(h.view.loading).toBe(true);
  await h.show("/repo-b");
  expect(h.paths()).toEqual(["b.txt"]);
  await h.show("/plain");
  expect(h.paths()).toEqual([]);
  expect(h.view.error).toBe("Not a git repository");
});

test("Changes runs one load at a time in a repo, even when the one it left finishes late", async () => {
  const preview = held(), status = held();
  const h = await panel({ "/repo-b": [{ files: ["b.txt"], wait: status.wait }] }, { "/repo-a/a.txt": [{ text: "text\n", wait: preview.wait }] });
  await h.show("/repo-b");
  preview.release();
  await settled();
  h.view.refresh(h.cx);
  await settled();
  expect(h.asked).toEqual(["/repo-a", "/repo-b"]);
  status.release();
  await settled();
  await h.wait(50);
  expect(h.paths()).toEqual(["b.txt"]);
  expect(h.view.loading).toBe(false);
});

test("Changes keeps the newer list when a load from an earlier visit to the repo finishes last", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: ["old.txt"], wait: first.wait }, { files: ["new.txt"] }] });
  await h.show("/repo-b");
  await h.show("/repo-a");
  expect(h.paths()).toEqual(["new.txt"]);
  first.release();
  await settled();
  await h.wait(50);
  expect(h.paths()).toEqual(["new.txt"]);
  expect(h.view.loading).toBe(false);
});

test("Changes keeps the newer preview when one from an earlier visit to the repo finishes last", async () => {
  const first = held();
  const h = await panel({}, { "/repo-a/a.txt": [{ text: "old\n", wait: first.wait }, { text: "new\n" }] });
  await h.show("/repo-b");
  await h.show("/repo-a");
  expect(h.preview()).toEqual(["new"]);
  first.release();
  await settled();
  expect(h.preview()).toEqual(["new"]);
});

test("Files and Changes use one status and both catch edits during it", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }, { files: ["a.txt"] }] }, {}, true);
  expect(h.asked).toEqual(["/repo-a"]);
  await h.edit();
  await h.edit();
  expect(h.asked).toEqual(["/repo-a"]);
  first.release();
  await settled();
  await h.wait(50);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
  expect(h.paths()).toEqual(["a.txt"]);
  expect(h.files.marks).toEqual({ "/repo-a/a.txt": "A" });
});

test("Files lists a file created between its directory listing and the Git scan", async () => {
  const h = await panel({ "/repo-a": [{ files: ["created.txt"] }] }, {}, true, 0);
  await h.edit("created.txt");
  await h.wait(50);
  await h.poll();
  expect(h.files.entries.get("").map((entry: { name: string }) => entry.name)).toContain("created.txt");
  expect(h.files.marks).toEqual({ "/repo-a/created.txt": "A" });
  expect(h.asked).toEqual(["/repo-a"]);
});

test("Changes backs off a slow poll until five scan lengths after it finished", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }] });
  await h.wait(5000);
  first.release();
  await settled();
  await h.wait(24900);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);
  await h.wait(200);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
});

test("Changes doesn't rescan in a loop when git status keeps failing after an edit", async () => {
  const failing = Array.from({ length: 50 }, () => ({ files: [], fail: true }));
  const h = await panel({ "/repo-a": failing });
  expect(h.view.error).toContain("bad object HEAD");
  const before = h.asked.length;
  await h.edit();
  for (let frame = 0; frame < 60; frame++) {
    h.view.refreshIfDue(h.cx);
    await h.wait(16);
  }
  expect(h.asked.length - before).toBeLessThanOrEqual(1);
});

test("Files and Changes space out watch scans, pause while unfocused and catch up once", async () => {
  const first = held();
  const h = await panel({ "/repo-a": [{ files: [], wait: first.wait }] }, {}, true);
  await h.wait(5000);
  first.release();
  await h.wait(50);
  await h.edit();
  await h.edit();
  await h.wait(5000);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);

  h.at.active = false;
  await h.edit();
  await h.wait(30000);
  await h.poll();
  expect(h.asked).toEqual(["/repo-a"]);

  h.at.active = true;
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
  expect(h.paths()).toEqual(["a.txt"]);
  expect(h.files.marks).toEqual({ "/repo-a/a.txt": "A" });
  await h.poll();
  expect(h.asked).toEqual(["/repo-a", "/repo-a"]);
});

test("an editor in a terminal opens on the machine of the files", async () => {
  let open: { id: string; active?: boolean; machine: string | null; group?: string }[] = [];
  const ran: unknown[][] = [];
  const { openIn } = new Function("exec", "run", "spaces", editorsSource.replace(/^import .*;\n/gm, "").replace(/^export /gm, "") + "\nreturn { openIn };")(
    null, (...call: unknown[]) => ran.push(call), () => structuredClone(open)); // As the app does it, each call has objects of its own.
  const vim = { path: "/usr/bin/vim", term: true, at: (file: string, line: number) => [`+${line}`, file] };
  const opened = async (on: string | null, space?: string) => {
    ran.length = 0;
    expect(await openIn(vim, { root: "/srv/my app", path: "src/a.rs", line: 3, on, space })).toBeNull();
    expect(ran).toHaveLength(1);
    expect(ran[0][1]).toMatchObject({ folder: "/srv/my app", argv: ["/usr/bin/vim", "+3", "/srv/my app/src/a.rs"] });
    return ran[0];
  };
  const local = { id: "a", active: true, machine: null }, other = { id: "b", machine: null }, far = { id: "far/c", machine: "far" };
  open = [local, other, far];
  expect(await opened(null)).toEqual(["tab.new", expect.objectContaining({ space: "a", name: "a.rs" })]);
  expect(await opened(null, "b")).toEqual(["tab.new", expect.objectContaining({ space: "b" })]);
  expect(await opened("far")).toEqual(["tab.new", expect.objectContaining({ space: "far/c" })]);
  open = [other, local, far];
  expect(await opened(null)).toEqual(["tab.new", expect.objectContaining({ space: "a" })]);
  open = [local, other, far];
  expect(await opened("far", "a")).toEqual(["tab.new", expect.objectContaining({ space: "far/c" })]);
  expect(await opened(null, "far/c")).toEqual(["tab.new", expect.objectContaining({ space: "a" })]);
  // The part that the same space has there comes before another space.
  open = [{ ...local, group: "g-1" }, far, { id: "far/d", machine: "far", group: "g-1" }];
  expect(await opened("far")).toEqual(["tab.new", expect.objectContaining({ space: "far/d" })]);
  // No space there yet: it gets one.
  open = [local];
  expect(await opened("far")).toEqual(["space.new", expect.objectContaining({ machine: "far", tab: "a.rs" })]);
  open = [];
  expect(await opened(null)).toEqual(["space.new", expect.objectContaining({ machine: "", tab: "a.rs" })]);
});
