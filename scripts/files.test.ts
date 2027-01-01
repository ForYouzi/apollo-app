import { test, expect } from "bun:test";
import { readFile, mkdtemp, mkdir, writeFile, rm, symlink } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const source = await readFile(new URL("../defaults/mods/files/main.js", import.meta.url), "utf8");
const directorySource = "const PER_FOLDER = 500;" + source.slice(source.indexOf("async function remoteDirectory("), source.indexOf("\nexport default class"));
const loadDirectory = (exec: Function, platform: string, settings = {}, apc?: Function) => new Function("exec", "window", "settings", "apc", `${directorySource}; return directory;`)(exec, () => ({ platform }), () => settings, apc);
const directory = loadDirectory(
  async (command: string, args: string[]) => {
    // Hidden like the app's spawns: a visible console would give PowerShell UTF-8 and hide code page bugs.
    const p = Bun.spawn([command, ...args], { stdout: "pipe", stderr: "pipe", windowsHide: true });
    const [code, stdout, stderr] = await Promise.all([p.exited, new Response(p.stdout).text(), new Response(p.stderr).text()]);
    return { code, stdout, stderr };
  },
  process.platform === "win32" ? "windows" : process.platform,
);

test("Files previews guest files under / without constructing a UNC path", async () => {
  const reads: string[] = [];
  const Files = new Function("View", "readTextFile", `${source.replace(/^import .*;$/gm, "").replace("export default class", "class")}; return Files;`)(
    class {}, async (path: string) => { reads.push(path); return null; },
  );
  const files = new Files();
  files.root = "/";
  files.current = () => true;
  let pending: Promise<void> | undefined;
  files.show("etc/hosts", { spawn: (f: (cx: { notify(): void }) => Promise<void>) => { pending = f({ notify() {} }); } });
  await pending;
  expect(reads).toEqual(["/etc/hosts"]);
});

test("Files lists a folder on another machine through apollo-core, never with a shell there", async () => {
  const calls: string[][] = [];
  let answer: any = { code: 0, stdout: JSON.stringify({ path: "/srv/a b", truncated: false, entries: [
    { name: ".git", kind: "folder" }, { name: "src", kind: "folder" }, { name: "中文 (1).txt", kind: "file" },
    { name: "now", kind: "link", to: "src", to_kind: "folder" }, { name: "gone", kind: "link", to: "nowhere", to_kind: "missing" }, { name: "sock", kind: "other" }, { name: "?" }, { name: "a\ufffd", kind: "folder", unreadable: true },
  ] }), stderr: "" };
  const list = loadDirectory(() => { throw new Error("a shell"); }, "windows", {}, async (args: string[]) => { calls.push(args); return answer; });
  const path = "C:\\O’Brien's $folder";
  expect(await list(path, "winvm")).toEqual([{ name: "src", dir: true }, { name: "中文 (1).txt", dir: false }, { name: "now", dir: true }, { name: "gone", dir: false }, { name: "sock", dir: false }, { name: "?", dir: false }, { name: "a\ufffd", dir: true, unreadable: true }]);
  expect(calls).toEqual([["file", "ls", "--json", "--on", "winvm", "--limit", "502", "--", path]]);
  for (const [kind, message, said] of [["not_found", "/srv/x isn't there", "Cannot list this folder"], ["unavailable", "winvm is disconnected", "winvm is disconnected"]]) {
    answer = { code: 1, stdout: "", stderr: JSON.stringify({ error: { kind, message } }) };
    await expect(list(path, "winvm")).rejects.toThrow(said);
  }
});

test("Files lists literal folder names, not shell expressions", async () => {
  const root = await mkdtemp(join(process.platform === "linux" ? "/var/tmp" : tmpdir(), "apollo-files-"));
  try {
    for (const name of ["Test Folder (ACME)", "O'Brien $folder; (ACME)", "O’Brien ‘quoted’ ‚low‛"]) {
      const folder = join(root, name);
      await mkdir(join(folder, "child"), { recursive: true });
      await writeFile(join(folder, "hello.txt"), "hello");
      const entries = await directory(folder, null);
      expect(entries.sort((a: { name: string }, b: { name: string }) => a.name.localeCompare(b.name))).toEqual([
        { name: "child", dir: true }, { name: "hello.txt", dir: false },
      ]);
    }
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files preserves Unicode names when listing and expanding folders", async () => {
  const root = await mkdtemp(join(tmpdir(), "apollo-files-unicode-"));
  try {
    const folder = "中文目录 O'Brien (测试)", file = "项目说明.txt", child = "子文件.txt";
    await mkdir(join(root, folder));
    await writeFile(join(root, file), "hello");
    await writeFile(join(root, folder, child), "hello");
    const entries = await directory(root, null);
    expect(entries).toHaveLength(2);
    expect(entries).toContainEqual({ name: folder, dir: true });
    expect(entries).toContainEqual({ name: file, dir: false });
    expect(await directory(join(root, folder), null)).toEqual([{ name: child, dir: false }]);
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files follows directory links one level at a time", async () => {
  const root = await mkdtemp(join(tmpdir(), "apollo-files-links-"));
  try {
    const target = join(root, "versions");
    await mkdir(target);
    for (let minor = 1; minor <= 9; minor++) {
      await mkdir(join(target, `0.${minor}.0`));
    }
    await writeFile(join(target, "0.9.0", "STORY.md"), "story preview");
    await mkdir(join(root, ".hidden"));
    await writeFile(join(root, "ordinary.txt"), "ordinary");
    await symlink("versions", join(root, ".kb"), "dir");
    if (process.platform === "win32") await symlink(target, join(root, "junction"), "junction");
    await symlink(join(root, "ordinary.txt"), join(root, "file-link"), "file");
    await symlink(join(root, "missing"), join(root, "dangling"), "dir");
    // A cycle must be listed without recursively walking it.
    await symlink(target, join(target, "loop"), "dir");

    const entries = await directory(root, null);
    expect(entries).toHaveLength(process.platform === "win32" ? 7 : 6);
    if (process.platform === "win32") expect(entries).toContainEqual({ name: "junction", dir: true });
    expect(entries).toContainEqual({ name: ".kb", dir: true });
    expect(entries).toContainEqual({ name: "versions", dir: true });
    expect(entries).toContainEqual({ name: ".hidden", dir: true });
    expect(entries).toContainEqual({ name: "ordinary.txt", dir: false });
    expect(entries).toContainEqual({ name: "file-link", dir: false });
    expect(entries).toContainEqual({ name: "dangling", dir: false });
    const versions = await directory(join(root, ".kb"), null);
    expect(versions).toHaveLength(10);
    for (let minor = 1; minor <= 9; minor++) {
      expect(versions).toContainEqual({ name: `0.${minor}.0`, dir: true });
    }
    expect(versions).toContainEqual({ name: "loop", dir: true });
    expect(await directory(join(root, ".kb", "0.9.0"), null)).toEqual([{ name: "STORY.md", dir: false }]);
    expect(await readFile(join(root, ".kb", "0.9.0", "STORY.md"), "utf8")).toBe("story preview");
  } finally {
    await rm(root, { recursive: true, force: true });
  }
});

test("Files uses guest shell only for WSL on Windows", async () => {
  for (const [platform, wsl, command] of [
    ["windows", null, "powershell"],
    ["windows", "Ubuntu", "sh"],
    ["linux", null, "sh"],
    ["macos", null, "sh"],
  ]) {
    const calls: [string, string[]][] = [];
    const list = loadDirectory(
      async (name: string, args: string[]) => {
        calls.push([name, args]);
        return { code: 0, stdout: name === "sh" ? "f\0note.txt\0" : '[{"name":"note.txt","dir":false}]', stderr: "" };
      }, platform as string, { wsl },
    );
    const path = "/home/O'Brien [literal]/中文";
    expect(await list(path, null)).toEqual([{ name: "note.txt", dir: false }]);
    expect(calls[0][0]).toBe(command);
    if (command === "sh") expect(calls[0][1].at(-1)).toBe(path);
  }
});

test("Files knows when it is folded away", () => {
  let panes: any[] = [];
  const folded = new Function("panes", `${source.slice(source.indexOf("function folded("), source.indexOf("\nexport default class"))}; return folded;`)(() => panes);
  const files = { id: "files", content: { mod: "files" } }, tab = { id: "main", content: { tab: "active" } };
  const stack = (active: string, more = {}) => ({ id: "panel", children: [{ id: "body", type: "stack", active, children: [files, { id: "log", content: { mod: "log" } }] }], ...more });
  const page = (...children: any[]) => folded({ id: "root", type: "row", children: [tab, ...children] });
  expect([page(files), page({ ...files, hidden: true }), page(stack("files")), page(stack("log")), page(stack("files", { hidden: true }))]).toEqual([false, true, false, true, true]);
  // In two places, one of them to see; and in none, such as in a tab.
  expect([page(stack("log"), files), page()]).toEqual([false, false]);
  // A tab or a pane can have one too, and which copy this is nobody says.
  panes = [{ pane: "p1", mod: "files" }];
  expect(page(stack("log"))).toBe(false);
});

test("Files works from the keyboard and gives it back", async () => {
  let here = true;
  const ran: unknown[] = [], focus: string[] = [], scrolled: number[] = [];
  const Files = new Function("View", "ScrollHandle", "nextCommand", "run", "focused", "window", "spaces", "panes", "readTextFile", "theme", "EditorState", "location", "Worktrees", "Switcher",
    `${source.replace(/^import .*;$/gm, "").replace("export default class", "class")}; return Files;`)(
    class {}, { new: () => ({ scroll_to_item: (i: number) => scrolled.push(i) }) }, () => new Promise(() => {}), (...args: unknown[]) => ran.push(args),
    () => ({ pane: "p1", terminal: "t1" }), () => ({}), () => [], () => [], async () => "text", () => ({}), { new: () => ({ focus: () => focus.push("file"), release() {} }) },
    () => ({}), class { trees = []; }, class { key() { return false; } },
  );
  const files = new Files(), tasks: Promise<void>[] = [], cx: any = { notify() {}, stop_propagation() {}, spawn: (f: Function) => { tasks.push(f(cx)); }, focus_handle: () => ({ focus: () => focus.push("tree"), is_focused: () => here }), timer: { every() {} } };
  files.refresh = () => {};
  files.init({}, cx);
  files.current = () => true;
  files.root = "/r";
  files.entries = new Map([["", [{ name: "src", dir: true }, { name: "a.txt", dir: false }]], ["src", [{ name: "b.txt", dir: false }]]]);
  const press = (key: string, modifiers = {}) => files.onKey({ key, modifiers }, cx);
  expect(files.keys).toBe(false); // Until it is asked for, clicks leave the keyboard where it is.
  files.take(cx);
  expect(files.keys).toBe(true);
  expect([files.at, focus]).toEqual(["src", ["tree"]]);
  press("up"); expect(files.at).toBe("src");
  // A click in the terminal takes it away; it comes back to the same row.
  expect(files.checkKeys()).toBe(false);
  here = false;
  expect([files.checkKeys(), files.keys, files.at]).toEqual([true, false, null]);
  here = true; files.take(cx); files.checkKeys();
  expect(files.at).toBe("src");
  press("right"); expect(files.folders.has("src")).toBe(true);
  press("right"); expect(files.at).toBe("src/b.txt");
  press("left"); expect(files.at).toBe("src");
  press("end"); expect(files.at).toBe("a.txt");
  press("home"); press("left"); expect(files.folders.has("src")).toBe(false);
  press("down", { control: true }); expect(files.at).toBe("src");
  press("down"); press("enter");
  await Promise.all(tasks.slice(1));
  expect([files.file, focus.at(-1), scrolled.at(-1)]).toEqual(["a.txt", "file", 1]);
  // A name that is no text is no path.
  const asked = tasks.length;
  files.show(null);
  files.entries.set("", [{ name: "x\ufffd", dir: true, unreadable: true }, { name: "y\ufffd", dir: false, unreadable: true }]);
  for (const at of ["x\ufffd", "y\ufffd"]) for (const key of ["right", "enter", "space"]) { files.at = at; press(key); }
  for (const row of files.list()) files.pick(row, cx);
  expect([files.folders.size, files.file, tasks.length - asked]).toEqual([0, null, 0]);
  files.entries.set("", [{ name: "src", dir: true }, { name: "a.txt", dir: false }]);
  files.at = "a.txt"; press("enter");
  // Esc: from the file to the list, then to the terminal.
  press("escape"); expect([files.file, files.at, focus.at(-1)]).toEqual([null, "a.txt", "tree"]);
  press("escape"); expect([files.at, files.keys, ran]).toEqual([null, false, [["pane.focus", { pane: "p1" }]]]);
});
