import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { called } from "./called";

// Exercise the shipped palette's handler with the pixel deltas from GPUI.
class Element {
  nodes: Element[] = [];
  calls: Record<string, any[]> = {};
  constructor() {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) => key in target ? (target as any)[key] : (...args: any[]) => {
        if (key === "child") target.nodes.push(args[0]);
        else if (key === "children") target.nodes.push(...args[0]);
        else if (key === "when") { if (args[0]) args[1](proxy); }
        else target.calls[key] = args;
        return proxy;
      },
    });
    return proxy;
  }
}
const source = await readFile(new URL("../defaults/frame/palette/main.js", import.meta.url), "utf8");
const element = () => new Element();
let platform = "linux";
const icons: string[] = [];
let dark = true;
let textSize = 1;
const home = "/home/app";
let app: Record<string, any> = {};
const ran: any[] = [];
let disk: Record<string, string> = {};
const shipped = [["graphite", false], ["ink", false], ["moss", false], ["paper", true], ["atom-one-dark", false], ["mine-light", true], ["apollo", false]];
// What the search line calls.
const handlers: Record<string, any> = {};
const opened = () => { const view = new Palette(); view.init({}, { timer: { after() {} }, focus_handle: () => ({}), spawn() {}, notify() {} }); return view; };
const values = {
  View: class {}, div: element, svg: (path: string) => { icons.push(path); return element(); }, v_flex: element, h_flex: element, Input: { new: element }, InputState: { new: () => ({ on(name: string, handler: () => void) { handlers[name] = handler; }, focus() {}, value: () => "" }) }, knownAgents: async () => [], theme: () => ({}), keys: () => app.keys ?? [], win: () => ({ platform }),
  commands: () => [
    { name: "app.theme", args: [{ name: "name", required: true }], about: "Use a theme." },
    { name: "mod.open", args: [{ name: "name", required: true }], about: "Open a mod." },
    { name: "mod.clone", args: [{ name: "name", required: true }], about: "Copy a mod." },
    { name: "tab.rename", args: [{ name: "id", required: false }, { name: "name", required: true }], about: "Rename a tab." },
    { name: "layout.resize", args: [{ name: "id", required: true }, { name: "px", required: false }], about: "Resize." },
    { name: "tab.new", args: [{ name: "name", required: false }], about: "New tab." },
    { name: "shell.run", args: [{ name: "line", required: true }, { name: "place", required: false }], about: "Run a line." },
    { name: "machine.add", args: [{ name: "target", required: false }], about: "Add a machine." },
    { name: "machine.rename", args: [{ name: "machine", required: false }], about: "Name a machine." },
    ...["agent.rename", "agent.interrupt", "pane.close"].map((name) => ({ name, args: [], about: "" })),
  ], layouts: () => ["main", "apollo"], shared: (key: string) => key === "agents.sort" ? app.sort : "main", ...Object.fromEntries(["agents", "machines", "panes", "spaces", "terminals"].map((k) => [k, () => ["agents", "terminals"].includes(k) ? called(app[k]) : app[k] ?? []])),
  machineRecords: () => app.records ?? null, focused: () => app.focused ?? null, layout: () => app.layout ?? {}, machineLabel: (name: string) => ({ devbox: "DevBox" } as any)[name] ?? name,
  setShared: (...args: unknown[]) => ran.push(args), run: (...args: unknown[]) => ran.push(args), openOverlay: (spec: unknown) => ran.push(spec), closeOverlay() {}, props: () => ({}),
  localStorage: { getItem: () => null, setItem() {} },
  themes: () => shipped.map(([name, light]) => ({ name, light })), settings: () => ({ dark, ui_text_normal: textSize }),
  appHome: () => home,
  readdir: async (path: string) => {
    if (path !== `${home}/mods`) throw new Error("no such folder");
    return [...new Set(Object.keys(disk).map((k) => k.split("/")[4]))];
  },
  exists: (path: string) => {
    if (path === `${home}/mods/blocked/main.js`) throw new Error("permission denied");
    return Promise.resolve(path in disk);
  },
  readFile: async (path: string) => {
    if (!(path in disk)) throw new Error("no such file");
    return disk[path];
  },
};
const body = source
  .replace(/^import .*;\n/gm, "")
  .replace("export default class Palette", "class Palette");
const { Palette, projectEntries, modPalettes, keyOf, formatShortcut, entries } = new Function(...Object.keys(values), `${body}\nreturn { Palette, projectEntries, modPalettes, keyOf, formatShortcut, entries };`)(...Object.values(values));

test("project commands keep a way to open the view", () => {
  const id = "project-123-demo";
  const palette = [{ title: "Refresh", command: id + ".refresh" }];
  const titles = (open: boolean) => projectEntries([{ id, name: "demo", open, palette }]).map((e: any) => e.title);
  expect(titles(false)).toEqual(["Refresh", "Open demo"]);
  expect(titles(true)).toEqual(["Refresh", "Close demo"]);
  const named = { title: "Show logs", command: "mod.open", args: { name: id } };
  palette.push(named);
  expect(titles(true)).toEqual(["Refresh", "Show logs"]);
});
function find(root: Element, id: string): Element | undefined {
  if (root?.calls?.id?.[0] === id) return root;
  for (const child of root?.nodes ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
}

test("shortcut labels follow the key grammar on both platforms", () => {
  for (const [keys, linux, mac] of [
    ["ctrl-shift-t", "Ctrl ⇧ T", "⌃⇧T"],
    ["sHiFt-cTrL->", "Ctrl ⇧ >", "⌃⇧>"],
    ["ctrl->", "Ctrl >", "⌃>"],
    ["ctrl-a->ä", "Ctrl A", "⌃A"],
    ["ctrl--", "Ctrl -", "⌃-"],
    ["-", "-", "-"],
    ["f2", "F2", "F2"],
    ["ctrl-shift", "Ctrl ⇧", "⌃⇧"],
    ["shift-ctrl", "Ctrl ⇧", "⌃⇧"],
    ["cmd-alt-shift-ctrl-fn", "Ctrl Alt Super Fn ⇧", "⌃⌥⌘Fn⇧"],
    ["secondary-T f2 ctrl--", "Ctrl ⇧ T, F2, Ctrl -", "⇧⌘T, F2, ⌃-"],
    ["ctrl-a", "Ctrl A", "⌃A"],
    ["ctrl a", "Ctrl, A", "⌃, A"],
    ["shift-a", "⇧ A", "⇧A"],
    ["shift a", "⇧, A", "⇧, A"],
    ["shift-pageup win-]", "⇧ Page Up, Super ]", "⇧Page Up, ⌘]"],
    ["   ", "", ""],
  ]) {
    expect(formatShortcut(keys, false)).toBe(linux);
    expect(formatShortcut(keys, true)).toBe(mac);
  }
});

test("palette follows small pixel movements and converted wheel deltas", () => {
  for (const delta of [-1, -3.9, -4, -48]) {
    const view = new Palette();
    view.query = "command"; view.at = 0; view.scroll = 0; view.input = {}; view.handle = {};
    view.rows = () => Array.from({ length: 50 }, (_, i) => ({ e: { id: `test-${i}`, name: "test", title: `Command ${i}`, args: {} } }));
    const list = find(view.render(), "palette-rows");
    expect(list).toBeDefined();
    list!.calls.on_scroll_wheel[0]({ delta: { y: delta } }, { notify() {} });
    expect(view.scroll).toBe(-delta);
  }
});

test("palette input shows the command key only on macos", () => {
  for (const [os, icon] of [["macos", "frame/palette/command.svg"], ["windows", "mods/workspace-chrome/search.svg"], ["linux", "mods/workspace-chrome/search.svg"]]) {
    platform = os; icons.length = 0;
    const view = new Palette();
    view.query = ""; view.at = 0; view.scroll = 0; view.input = {}; view.handle = {};
    view.rows = () => [];
    view.render();
    expect(icons).toEqual([icon]);
  }
});

test("palette scrolls past group titles with small movements", () => {
  for (const delta of [-3, -16, -25]) {
    const view = new Palette();
    view.query = ""; view.at = 0; view.scroll = 0; view.input = {}; view.handle = {};
    view.rows = () => Array.from({ length: 30 }, (_, i) => ({ head: `Group ${Math.floor(i / 6)}`, e: { id: `test-${i}`, name: "test", title: `Command ${i}`, args: {} } }));
    for (let step = 0; step < 400 && (step === 0 || view.scroll < view.maxScroll); step++) {
      const list = find(view.render(), "palette-rows");
      const before = view.scroll;
      list!.calls.on_scroll_wheel[0]({ delta: { y: delta } }, { notify() {} });
      view.render();
      expect(view.scroll).toBe(Math.min(before - delta, view.maxScroll));
    }
    expect(view.scroll).toBe(view.maxScroll);
  }
});

test("the keys stand in one column before the names, also where there is none", () => {
  const bound = [{ section: "global", keys: "cmd-t", action: "tab.new" }];
  app.keys = bound;
  for (const [os, width, scale] of [["macos", 80, 1], ["linux", 112, 1], ["windows", 112, 1], ["macos", 120, 1.5]] as const) {
    platform = os; textSize = scale;
    const view = new Palette();
    view.query = ""; view.at = 0; view.scroll = 0; view.input = {}; view.handle = {};
    view.rows = () => [["tab.new", "New tab"], ["tab.settle", "Put tab away"]].map(([name, title]) => ({ head: "Tab", e: { id: name, name, title, args: {} } }));
    const cells = all(view.render(), "pl-").map((row) => row.nodes[0]);
    expect(cells.map((cell) => cell.calls.w[0])).toEqual([width, width]);
    expect(cells.map((cell) => cell.nodes.flatMap((key) => key.nodes))).toEqual([[os === "macos" ? "\u2318T" : "Super T"], []]);
  }
  app.keys = undefined; textSize = 1;
});

test("the chosen row is whole and in view at every text size", () => {
  for (textSize of [0.7, 1, 1.2, 1.5]) {
    const view = new Palette();
    view.query = ""; view.at = 0; view.scroll = 0; view.input = {}; view.handle = {};
    view.rows = () => Array.from({ length: 40 }, (_, i) => ({ head: `Group ${Math.floor(i / 6)}`, e: { id: `test-${i}`, name: "test", title: `Command ${i}`, args: {} } }));
    for (const key of [...Array(45).fill("down"), "pageup", "pagedown", ...Array(45).fill("up")]) {
      view.render().calls.on_key_down[0]({ key }, { notify() {}, stop_propagation() {} });
      const list = find(view.render(), "palette-rows")!, row = all(list, `pl-test-${view.at}`).find((r) => r.calls.id[0] === `pl-test-${view.at}`)!;
      expect(row.calls.top[0]).toBeGreaterThanOrEqual(0);
      expect(row.calls.bottom[0]).toBeGreaterThanOrEqual(0);
      // A line of text is 1.2 times its size.
      expect(list.calls.h[0] - row.calls.top[0] - row.calls.bottom[0]).toBeGreaterThanOrEqual(13 * textSize * 1.2);
    }
  }
  textSize = 1;
});

test("palette offers only the themes that can show in the current appearance", () => {
  const offered = () => {
    const view = new Palette();
    view.query = ""; view.recent = [];
    return view.rows().map((r: any) => r.e).filter((e: any) => e.name === "app.theme").map((e: any) => e.args.name);
  };
  dark = true;
  expect(offered()).toEqual(["graphite", "ink", "moss", "atom-one-dark", "apollo"]); // Also with a layout of that name.
  dark = false;
  expect(offered()).toEqual(["paper", "mine-light"]);
});

// Entries from the mods' mod.json files, as the palette lists them.
async function listed(spec: Record<string, unknown>, query = "") {
  disk = {};
  for (const [name, manifest] of Object.entries(spec)) {
    disk[`${home}/mods/${name}/mod.json`] = typeof manifest === "string" ? manifest : JSON.stringify(manifest);
    disk[`${home}/mods/${name}/main.js`] = "";
  }
  const view = new Palette();
  view.query = query; view.recent = [];
  const before = new Set(view.rows().map((r: any) => r.e.id));
  view.mods = await modPalettes(home);
  return view.rows().map((r: any) => r.e).filter((e: any) => !before.has(e.id));
}
const tui = { title: "TUI sessions", command: "mod.open", args: { name: "tui-sessions" }, words: "tui agents" };

test("a mod's palette entry is listed under Mod and found by its words", async () => {
  const spec = { "tui-sessions": { place: "none", palette: [tui] } };
  const [e, ...rest] = await listed(spec);
  expect(rest).toEqual([]);
  expect(e).toMatchObject({ name: "mod.open", args: { name: "tui-sessions" }, group: "Mod", title: "TUI sessions" });
  expect(e.words).toContain("tui agents");
  expect((await listed(spec, "agents")).map((x: any) => x.title)).toEqual(["TUI sessions"]);
});

test("a mod's palette entry defaults args and words, and may pick a group", async () => {
  const found = await listed({
    a: { palette: [{ title: "New tab here", command: "tab.new", args: { name: "work" }, group: "Tab" }] },
    b: { palette: [{ title: "Other", command: "b.toggle" }] },
    c: { palette: [{ title: "Scaled", command: "layout.resize", args: { id: "sidebar" } }] },
  });
  expect(found.find((e: any) => e.title === "New tab here")).toMatchObject({ args: { name: "work" }, group: "Tab" });
  expect(found.find((e: any) => e.title === "Other")).toMatchObject({ name: "b.toggle", group: "Mod" });
  expect(found.find((e: any) => e.title === "Scaled")).toMatchObject({ args: { id: "sidebar" } });
});

test("entries that can't run are skipped", async () => {
  const found = await listed({
    ok: { palette: [{ title: "Fine", command: "mod.open", args: { name: "ok" } }] },
    bad: {
      palette: [
        { command: "tab.new" },
        { title: "  ", command: "tab.new" },
        { title: "No command" },
        { title: "Unknown command", command: "nothing.here" },
        { title: "Unknown arg", command: "tab.new", args: { nope: 1 } },
        { title: "Missing arg", command: "mod.open" },
        { title: "Missing id", command: "layout.resize" },
        { title: "Args not an object", command: "tab.new", args: ["x"] },
        { title: "Missing mod folder", command: "mod.open", args: { name: "gone" } },
        { title: "Null required arg", command: "layout.resize", args: { id: null } },
        { title: "Blank required arg", command: "layout.resize", args: { id: "  " } },
        { title: "Non-string target", command: "layout.resize", args: { id: 42 } },
        { title: "An empty mod command", command: "bad." },
        { title: "Another mod's action", command: "ok.toggle", mod: "ok" },
        { title: "Mod command with args", command: "bad.toggle", args: { a: 1 } },
        { title: "Mod not installed", command: "gone.toggle" },
        "not an entry",
        null,
      ],
    },
    broken: "{ not json",
    plain: { place: "right" },
  });
  expect(found.map((e: any) => e.title)).toEqual(["Fine"]);
});

test("a rename entry may leave the name for the window to ask", async () => {
  const found = await listed({ a: { palette: [{ title: "Rename this tab", command: "tab.rename", args: { id: "t1" } }] } });
  expect(found.map((e: any) => e.title)).toEqual(["Rename this tab"]);
});

test("a mod's entry that repeats a listed one isn't listed twice", async () => {
  const found = await listed({ a: { palette: [
    { title: "Mine", command: "tab.new" },
    { title: "Next to Mine", command: "tab.new" },
    { title: "Go", command: "mod.open", args: { name: "picker" } },
  ] } });
  expect(found).toEqual([]);
});

test("palette loader skips hidden folders and survives a folder it can't read", async () => {
  disk = {
    [`${home}/mods/.git/mod.json`]: JSON.stringify({ palette: [{ title: "Hidden", command: "tab.new" }] }),
    [`${home}/mods/a/mod.json`]: JSON.stringify({ palette: [{ title: "Shown", command: "tab.new" }] }),
  };
  const linkOnly = { palette: [
    { ...tui, args: { name: "a" } },
    { ...tui, args: { name: "blocked" } },
    { title: "Still listed", command: "tab.new" },
  ] };
  disk[`${home}/mods/b/mod.json`] = JSON.stringify(linkOnly);
  disk[`${home}/mods/blocked/main.js`] = "";
  expect((await modPalettes(home)).map((e: any) => e.title)).toEqual(["Shown", "Still listed"]);
  expect(await modPalettes("/elsewhere")).toEqual([]);
});

test("the palette deduplicates equivalent arguments and shows the binding for the whole action", async () => {
  const [first, ...rest] = await listed({
    a: { palette: [
      { title: "Show left", command: "layout.resize", args: { id: "left", px: 250 }, group: "Recent" },
      { title: "Same action", command: "layout.resize", args: { px: 250, id: "left" } },
    ] },
  });
  expect(rest).toEqual([]);
  expect(first).toMatchObject({ title: "Show left", group: "Mod" });
  expect(keyOf(first, [
    { section: "global", keys: "f6", action: "layout.resize:left" },
    { section: "global", keys: "f7", action: '{"args":{"px":250,"id":"left"},"command":"layout.resize"}' },
  ])).toBe("f7");
});

test("the palette lists the lines of the person's own keys", () => {
  const bound = [
    { section: "global", keys: "cmd-g", action: "shell.run:lazygit" },
    { section: "global", keys: "f6", action: '{"args":{"place":"background","name":"Sync notes","line":"cd notes && git push"},"command":"shell.run"}' },
    { section: "terminal", keys: "f7", action: "shell.run:lazygit" },
    { section: "global", keys: "f8", action: '{"command":"shell.run","args":{"line":3}}' },
  ];
  app = { keys: bound };
  const own = entries().filter((e: any) => e.name === "shell.run");
  expect(own.map((e: any) => [e.title, e.group, keyOf(e, bound)])).toEqual([["Run lazygit", "Terminal", "cmd-g"], ["Sync notes", "Terminal", "f6"]]);
  expect(own[1].args).toEqual({ line: "cd notes && git push", place: "background", name: "Sync notes" });
  app = {};
});

test("the palette does what the right-click menus do, for what is shown", () => {
  app = {
    spaces: [{ id: "a" }, { id: "b", active: true, named: true }, { id: "devbox/c", machine: "devbox" }],
    agents: [{ address: "t1", pinned: false }], focused: { terminal: "t1" }, panes: [{ terminal: "t1" }],
    terminals: [{ address: "t1", state: "live" }, { address: "t2", parent: "t1", state: "live", name: "tests" }],
    machines: [{ name: null, connected: true }, { name: "devbox", connected: true }, { name: "lab", connected: false, off: true }],
    layout: { children: [{ id: "sidebar" }, { id: "center", type: "stack", active: "main", children: [{ id: "main", content: { tab: {} } }, { id: "changes", content: { mod: "changes" } }] },
      { id: "panel", hidden: true, children: [{ id: "body", type: "stack", active: "files", children: [{ id: "files", content: { mod: "files" } }] }] }] },
  };
  const list = entries(), titles = list.map((e: any) => e.title), by = (title: string) => list.find((e: any) => e.title === title);
  for (const title of ["Move space up", "Use folder name for space", "Space color: blue", "New worktree…", "Pin agent to the top", "Keep helper as a tab: tests", "Group agents by space",
    "New space on DevBox", "Disconnect DevBox", "Rename DevBox", "Update apollo-core on DevBox", "Remove DevBox", "Connect lab", "Rename lab", "Remove lab", "Add a machine", "Hide sidebar", "Interrupt helper: tests", "End helper: tests", "Send right-clicks to pane"]) expect(titles).toContain(title);
  for (const title of ["Move space down", "Disconnect lab", "New space on lab", "Connect DevBox", "Rename machine", "New space on this computer"]) expect(titles).not.toContain(title);
  expect([by("Disconnect DevBox").name, by("Disconnect DevBox").args]).toEqual(["machine.disconnect", { machine: "devbox" }]);
  const view = Object.assign(new Palette(), { recent: [] }), does = (title: string) => { ran.length = 0; view.go(by(title)); return [...ran]; };
  expect(does("Rename lab")).toEqual([["machine.rename", { machine: "lab" }]]);
  app.records = [{ name: "lab", network: true }]; // Its name comes from the network.
  const offered = entries().map((e: any) => e.title);
  expect(["Rename lab", "Remove lab", "Rename DevBox"].map((title) => offered.includes(title))).toEqual([false, true, true]);
  app.records = null;
  expect(does("Show files")).toEqual([["layout.select", { stack: "body", child: "files" }], ["layout.show", { id: "panel" }], ["files.open", {}]]);
  expect(does("Show Git changes")).toEqual([["layout.select", { stack: "center", child: "changes" }], ["changes.open", {}]]);
  // The list doesn't say where an agent is, so its whole name is there.
  app.agents.push({ address: "t4", pane: "p4", names: { agent: "Shop \u00b7 Fix it", short: "Fix it" } });
  expect(entries().map((e: any) => e.title)).toContain("Go to agent: Shop \u00b7 Fix it");
  app.agents.pop();
  // One that waits for its folder can start elsewhere.
  expect(titles).not.toContain("Start in another folder…");
  app.terminals[0].waiting = true;
  const elsewhere: any = entries().find((e: any) => e.title === "Start in another folder…");
  expect([elsewhere.name, elsewhere.args]).toEqual(["terminal.start_again", { terminal: "t1" }]);
  app.terminals[0].waiting = false;
  // An agent another one started has its sign; a program an agent started is no agent.
  const signs = () => entries().filter((e: any) => e.title.includes("helper")).map((e: any) => e.child);
  expect(signs()).toEqual([false, false, false, false]);
  app.agents.push({ address: "t2", pane: "", starter: "t1" });
  expect(signs()).toEqual([true, true, true, true, true]);
  icons.length = 0;
  Object.assign(view, { query: "end helper" }).render();
  expect(icons.filter((path: string) => path.includes("corner-down-right"))).toHaveLength(1);
  app.agents.pop();
  // Two helpers of one name say which is which.
  app.terminals.push({ address: "devbox/t9", parent: "t1", state: "live", name: "tests" });
  const same = entries().map((e: any) => e.title).filter((title: string) => title.startsWith("End helper"));
  expect(same).toEqual(["End helper: tests (t2)", "End helper: tests (devbox/t9)"]);
  app.terminals.pop();
  // Agents in the background, and what sends one there.
  app.agents = [{ address: "t1", pane: "p1", tab: "x" }, { address: "t5", pane: "", tab: "", background: true, title: "Fix the flaky test", program: { name: "Codex" } }, { address: "t6", pane: "", tab: "", background: true, title: "t6", starter: "t5" }];
  app.terminals.push({ address: "t5", state: "live", title: "Fix the flaky test", program: { name: "Codex" } }, { address: "t6", parent: "t5", state: "live", name: "review" });
  app.spaces[1].tabs = [{ id: "w" }, { id: "x", active: true }];
  const runs = (title: string) => { const e = entries().find((e: any) => e.title === title); return e && [e.name, e.args]; };
  expect(runs("Keep agent in the background")).toEqual(["agent.background", { terminal: "t1" }]);
  expect(runs("Close tab, keep agents")).toEqual(["tab.close", { id: "x", keep_agents: true }]);
  expect(runs("Peek at agent in the background: Fix the flaky test")).toEqual(["terminal.peek", { terminal: "t5" }]);
  expect(runs("Bring agent back from the background: Fix the flaky test")).toEqual(["terminal.keep", { terminal: "t5" }]);
  expect(runs("Rename agent in the background: Fix the flaky test")).toEqual(["agent.rename", { terminal: "t5" }]);
  expect(runs("Go to agent: Fix the flaky test")).toEqual(["agent.focus", { terminal: "t5" }]);
  expect(runs("End agent in the background: Fix the flaky test")).toEqual(["terminal.kill", { terminal: "t5" }]);
  expect(runs("End helper: review")).toEqual(["terminal.kill", { terminal: "t6" }]); // One that it started is its helper.
  app.spaces[1].tabs[1].active = false;
  app.agents = [{ address: "t1", pinned: false }];
  app.terminals.splice(-2);
  expect(runs("Close tab, keep agents")).toBeUndefined();
  // Open already: they can be hidden, and the keyboard can go there.
  const [, center, panel] = app.layout.children;
  center.active = "changes"; panel.hidden = false;
  const open = entries().map((e: any) => e.title);
  for (const title of ["Hide files", "Go to files", "Hide Git changes", "Find in Git changes…", "Next changed file", "Previous changed file", "Git changes: actions for this line…"]) expect(open).toContain(title);
  center.active = "main"; panel.hidden = true;
  expect(does("Group agents by space")).toEqual([["agent.sort", { by: "space" }]]);
  expect(does("New worktree…")).toEqual([{ mod: "worktree", kind: "dialog", width: 440, height: 260, props: { space: "b", action: "new" } }]);
  // A machine that needs a newer core is not connected, and can be updated.
  app.machines = [{ name: "lab", connected: false, off: false }];
  app.spaces = [{ id: "lab/a", machine: "lab", active: true }];
  const now = entries().map((e: any) => e.title);
  for (const title of ["Update apollo-core on lab", "Connect lab", "Disconnect lab", "New space on this computer"]) expect(now).toContain(title);
  app = {};
});

test("the palette moves a space past the next one that a person sees", () => {
  const moves = (active: string) => {
    app = { spaces: [{ id: "a" }, { id: "b", group: "g-1" }, { id: "devbox/c", machine: "devbox" }, { id: "devbox/d", machine: "devbox", group: "g-1" }, { id: "devbox/e", machine: "devbox" }].map((s, i) => ({ ...s, index: i + 1, active: s.id === active })) };
    return entries().filter((e: any) => e.name === "space.move").map((e: any) => [e.title, e.args]);
  };
  expect(moves("devbox/c")).toEqual([["Move space down", { id: "devbox/c", index: 5 }]]);
  expect(moves("devbox/e")).toEqual([["Move space up", { id: "devbox/e", index: 3 }]]);
  // It stands where its first part does, also while another one is in front.
  for (const part of ["b", "devbox/d"]) expect(moves(part)).toEqual([["Move space up", { id: "b", index: 1 }]]);
  app = {};
});

// The rows of a list that is drawn, by what each says it is, and the one that is chosen.
const all = (root: any, prefix: string): any[] => !root?.nodes ? [] : [...(String(root.calls.id?.[0] ?? "").startsWith(prefix) ? [root] : []), ...root.nodes.flatMap((child: any) => all(child, prefix))];
const chosen = (root: any, prefix: string) => all(root, prefix).filter((row) => row.calls.bg?.[0] === "chosen").map((row) => String(row.calls.id[0]).slice(prefix.length));
const colors = { selected: "chosen" };

test("the choice in the palette is an action, not a row: once that is gone, nothing runs", () => {
  const helper = (address: string) => ({ address, parent: "t1", state: "live", name: address });
  app = { terminals: [{ address: "t1", state: "live" }, helper("t2"), helper("t3")], focused: { pane: "p1", terminal: "t1" }, panes: [{ pane: "p1", terminal: "t1" }] };
  const view = Object.assign(opened(), { query: "end helper" });
  const draw = () => { const root = view.render(); return { root, on: all(root, "pl-").map((row) => String(row.calls.id[0]))[view.at] }; };
  const press = (key: string) => view.render().calls.on_key_down[0]({ key }, { notify() {}, stop_propagation() {} });
  const end = (terminal: string) => `pl-terminal.kill:${JSON.stringify({ terminal })}`;
  const enter = () => { ran.length = 0; handlers.submit(); return [...ran]; };
  press("down");
  expect(draw().on).toBe(end("t3"));
  // One above it goes, and one comes: it is still the choice, wherever it is.
  app.terminals.splice(1, 1);
  expect(draw().on).toBe(end("t3"));
  app.terminals.splice(1, 0, helper("t2"), helper("t4"));
  expect(draw().on).toBe(end("t3"));
  expect(enter()).toEqual([["terminal.kill", { terminal: "t3" }]]);
  // It ends itself. Its row is another one's now: Enter and a click on what was there do nothing.
  const click = all(view.render(), end("t3"))[0].calls.on_click[0];
  app.terminals.splice(3, 1);
  ran.length = 0;
  click();
  expect([...ran, ...enter()]).toEqual([]);
  view.render();
  expect(enter()).toEqual([]);
  // Until the person chooses again.
  press("up");
  expect(enter()).toEqual([["terminal.kill", { terminal: "t2" }]]);
  app = {};
});

test("what the palette reads late never chooses for the person", async () => {
  const helper = (address: string) => ({ address, parent: "t1", state: "live", name: address });
  let typed = "";
  const work: Promise<void>[] = [];
  const cx: any = { timer: { after() {} }, focus_handle: () => ({}), notify() {}, stop_propagation() {}, spawn: (task: any) => work.push(task(cx)) };
  // It opens, `then` happens, and only then what it reads is there: an entry of a mod, the last one that ran.
  const opens = async (recent: string[], then: (view: any) => void) => {
    app = { terminals: [{ address: "t1", state: "live" }, helper("t2"), helper("t3")], focused: { pane: "p1", terminal: "t1" }, panes: [{ pane: "p1", terminal: "t1" }] };
    disk = { [`${home}/mods/late/mod.json`]: JSON.stringify({ palette: [{ title: "End helper late", command: "late.toggle" }] }) };
    const view = new Palette();
    view.init({}, cx);
    view.input.value = () => typed;
    view.recent = recent;
    view.render();
    then(view);
    await Promise.all(work.splice(0));
    view.render();
    ran.length = 0;
    handlers.submit();
    disk = {}; app = {};
    return [...ran];
  };
  const type = (text: string) => { typed = text; (handlers.change as any)({}, cx); };
  const kill = (terminal: string) => `terminal.kill:${JSON.stringify({ terminal })}`, end = (terminal: string) => [["terminal.kill", { terminal }]];
  // Typed: it is on the first of them. That one ends itself.
  expect(await opens([], (view) => { type("end helper"); view.render(); app.terminals.splice(1, 1); view.render(); })).toEqual([]);
  // Still there, and a better one comes.
  expect(await opens(["late.toggle:{}"], (view) => { type("end helper"); view.render(); })).toEqual(end("t2"));
  // Moved away and back to the first row.
  expect(await opens([kill("t2"), kill("t3")], (view) => { for (const key of ["down", "up"]) view.render().calls.on_key_down[0]({ key }, cx); view.render(); })).toEqual(end("t2"));
  // Untouched, it is on the first row, whatever that is by then. One that is gone has no stand-in there either.
  expect(await opens(["late.toggle:{}", kill("t2")], () => {})).toEqual([["late.toggle", {}]]);
  expect(await opens([kill("t2"), kill("t3")], (view) => { app.terminals.splice(1, 1); view.render(); })).toEqual([]);
});

test("the palette is about what was in front when it opened", () => {
  const child = { address: "t3", pane: "", tab: "", starter: "t1", pinned: false, focused: true }, starter = { address: "t1", pane: "p", tab: "t", pinned: false, focused: false };
  const base = { panes: [{ pane: "p", tab: "t", terminal: "t1" }], terminals: [{ address: "t1", state: "live" }, { address: "t3", parent: "t1", state: "live" }], spaces: [{ id: "s", active: true, tabs: [{ id: "t", active: true }] }] };
  for (const [agents, focused] of [
    [[starter, child], { pane: null, terminal: "t3", shown: null }], // Over the tab.
    [[starter, child], { pane: "p", terminal: "t1", shown: null }], // In a block for agents.
    [[{ ...starter, focused: true }, { ...child, focused: false }], { pane: "p", terminal: "t1", shown: "t3" }], // In its starter's pane.
  ]) {
    app = { ...base, agents, focused };
    const view = opened();
    // While it is open, the list says what has the keyboard without it.
    app.focused = { pane: "p", terminal: "t1", shown: null };
    const entry = (title: string) => view.rows().map((r: any) => r.e).find((e: any) => e.title === title);
    const does = (title: string) => { ran.length = 0; view.go(entry(title)); return [...ran]; };
    expect(does("Pin agent to the top")).toEqual([["terminal.pin", { terminal: "t3", pinned: true }]]);
    expect(entry("Keep agent in the background")).toBeUndefined(); // It has no pane to take away,
    expect(view.rows().filter((r: any) => r.e.title.startsWith("Send back to"))).toEqual([]); // and is with its starter already.
    expect(does("Interrupt agent")).toEqual([["agent.interrupt", { terminal: "t3" }]]);
    expect(does("Rename agent")).toEqual([["agent.rename", { terminal: "t3" }]]);
    expect(does("Close pane")).toEqual([["pane.close", {}]]); // The window knows what that was for.
  }
  app = {};
});

test("the choice in a menu is an action, not a row: once that is gone, nothing runs", async () => {
  const source = (await readFile(new URL("../defaults/mods/menu/main.js", import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace("export default class Menu", "return class Menu");
  const globals = { ...values, theme: () => colors, props: () => ({ tab: "agent", target: { terminal: "t1" } }), window: () => ({}), directKey: () => null, exec() {} };
  const Menu = new Function(...Object.keys(globals), source)(...Object.values(globals));
  const agent = { address: "t1", pane: "p1", tab: "x", status: "working" }, cx = { notify() {}, focus_handle: () => ({ focus() {} }), spawn() {} };
  const open = () => { app = { agents: [{ ...agent }], terminals: [{ address: "t1", state: "live" }], panes: [{ pane: "p1", terminal: "t1" }] }; const view = new Menu(); view.init({}, cx); return view; };
  const press = (view: any, ...keys: string[]) => { for (const key of keys) view.render().calls.on_key_down[0]({ key }, cx); };
  const on = (view: any) => chosen(view.render(), "mi-");
  const keep = JSON.stringify(["agent.background", { terminal: "t1" }]);
  // What is above it goes: what is chosen moves up with the list.
  let view = open();
  for (let i = 0; i < 20 && on(view)[0] !== keep; i++) press(view, "down");
  app.agents[0].status = "idle"; // No "Interrupt" now.
  expect(on(view)).toEqual([keep]);
  ran.length = 0;
  press(view, "enter");
  expect(ran).toEqual([["agent.background", { terminal: "t1" }]]);
  // It is there no more, and "Send back" has its row: nothing is chosen, and nothing runs.
  view = open();
  for (let i = 0; i < 20 && on(view)[0] !== keep; i++) press(view, "down");
  const click = all(view.render(), `mi-${keep}`)[0].calls.on_click[0];
  app.terminals = [{ address: "t1", state: "live", parent: "t2" }, { address: "t2", state: "live" }];
  ran.length = 0;
  click();
  press(view, "enter", "enter");
  expect([...ran, ...on(view)]).toEqual([]);
  press(view, "down", "enter");
  expect(ran).toEqual([["pane.close", { pane: "p1" }]]);
  app = {};
});

test("the menu of a space keeps its choice when git says what else it can do", async () => {
  const source = (await readFile(new URL("../defaults/mods/sheet-side/menus.js", import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace(/^export /gm, "");
  const globals = { ...values, window: () => ({}), directKey: () => null, exec() {}, DEFAULT_COLOR: "", PALETTE: [], markFill() {}, coreMachines: async () => [], place: () => null, ScrollHandle: { new: () => ({}) } };
  const { SidebarMenu } = new Function(...Object.keys(globals), `${source}\nreturn { SidebarMenu };`)(...Object.values(globals));
  const cx = { notify() {}, stop_propagation() {}, focus_handle: () => ({ focus() {} }), spawn() {} };
  app = { spaces: [{ id: "a", active: true, tabs: [] }] };
  const menu = new SidebarMenu({ menu: "space", space: "a" }, cx), on = () => chosen(menu.render(colors), "menu-item-");
  menu.render(colors).calls.on_key_down[0]({ key: "up" }, cx);
  expect(on()).toEqual(["Close"]);
  menu.git = "linked";
  expect(on()).toEqual(["Close"]);
  ran.length = 0;
  menu.render(colors).calls.on_key_down[0]({ key: "enter" }, cx);
  expect(ran).toEqual([["space.close", { id: "a" }]]);
  // One that is gone runs nothing.
  menu.at = 4;
  expect(on()).toEqual(["Remove worktree"]);
  menu.git = null;
  ran.length = 0;
  menu.render(colors).calls.on_key_down[0]({ key: "enter" }, cx);
  expect([...ran, ...on()]).toEqual([]);
  app = {};
});

test("the menu of a space on several machines is about all of it by space, and about one part by machine", async () => {
  let by = "space", away: { away?: string[]; network?: string[] } = {};
  const source = (await readFile(new URL("../defaults/mods/sheet-side/menus.js", import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace(/^export /gm, "");
  const globals = { ...values, window: () => ({}), directKey: () => null, exec() {}, DEFAULT_COLOR: "", PALETTE: [], markFill() {}, coreMachines: async () => [], place: () => null, ScrollHandle: { new: () => ({}) }, machineLabel: (name: string) => name, shared: () => by,
    machines: () => [{ name: null, connected: true }, ...["devbox", "gpu", "lab"].map((name) => ({ name, connected: !away.away?.includes(name) }))], machineRecords: () => ["devbox", "gpu", "lab"].map((name) => ({ name, network: Boolean(away.network?.includes(name)) })) };
  const { SidebarMenu } = new Function(...Object.keys(globals), `${source}\nreturn { SidebarMenu };`)(...Object.values(globals));
  const cx = { notify() {}, stop_propagation() {}, focus_handle: () => ({ focus() {} }), spawn() {} };
  const spaces = [{ id: "a", name: "Shop", group: "g-1", active: true, tabs: [] }, { id: "devbox/c", name: "Shop", group: "g-1", machine: "devbox", tabs: [] }, { id: "gpu/d", name: "models", machine: "gpu", tabs: [] }];
  const does = (grouped: string, space: string) => {
    app = { spaces };
    by = grouped;
    ran.length = 0;
    const items = new SidebarMenu({ menu: "space", space }, cx).spaceItems();
    for (const item of items.slice(items.findIndex((i: any) => i.label === "Color") + 1)) item.action();
    return ran.splice(0);
  };
  expect(does("space", "a")).toEqual([["space.join", { id: "a" }], ["space.leave", { id: "a" }], ["space.leave", { id: "devbox/c" }], ["space.close", { id: "a", all: true }]]);
  expect(does("machine", "a")).toEqual([["space.join", { id: "a" }], ["space.leave", { id: "a" }], ["space.close", { id: "a" }]]);
  expect(does("space", "gpu/d")).toEqual([["space.join", { id: "gpu/d" }], ["space.close", { id: "gpu/d" }]]);
  // Nothing is offered that is refused: with a machine that is away, or a device of an Apollo Network.
  for (const [more, offers] of [[{ away: ["gpu"] }, false], [{ network: ["gpu"] }, false], [{ away: ["lab"] }, true]] as const) {
    away = more as any;
    for (const space of ["a", "gpu/d"]) expect([more, space, does("space", space).some(([name]: any) => name === "space.join")]).toEqual([more, space, offers]);
  }
  app = {};
});
