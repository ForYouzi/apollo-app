import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";

async function load(mod: string, file: string, name: string, bindings = {}) {
  const url = new URL("../defaults/mods/" + mod + "/" + file, import.meta.url);
  const source = (await readFile(url, "utf8")).replace(/^import .*;\n/gm, "").replace(/^export (default )?/gm, "");
  return new Function(...Object.keys(bindings), source + "\nreturn " + name)(...Object.values(bindings));
}

test("the last-tab command goes to the last tab of the space in front", async () => {
  const ran: unknown[] = [], names = ["other", "last"];
  const Tabs = await load("sheet-tabs", "main.js", "Tabs", {
    View: class {}, checking: () => false, props: () => null, ScrollHandle: { new: () => ({}) }, window: () => ({ platform: "macos" }),
    localStorage: { getItem: () => null, setItem() {} },
    spaces: () => [{ tabs: [{ id: "x" }] }, { active: true, tabs: [{ id: "a" }, { id: "b" }] }],
    panes: () => [],
    nextCommand: () => names.length ? Promise.resolve(names.shift()) : new Promise(() => {}),
    run: (...args: unknown[]) => ran.push(args),
  });
  new Tabs().init(null, { spawn: (task: () => Promise<void>) => { task(); } });
  await Bun.sleep(1);
  expect(ran).toEqual([["tab.select", { id: "b" }]]);
});

test("only a high integrity level counts as administrator, in any language", async () => {
  const elevated = await load("sheet-tabs", "main.js", "elevated", { View: class {} });
  expect(elevated("Mandatory Label\\High Mandatory Level  Label  S-1-16-12288")).toBe(true);
  expect(elevated("Mandatory Label\\System  S-1-16-16384")).toBe(true);
  expect(elevated("BUILTIN\\Administrators S-1-5-32-544 deny only, S-1-16-8192")).toBe(false);
  expect(elevated(undefined)).toBe(false);
});

async function harness(more: Record<string, unknown> = {}) {
  const data = new Map<string, string>();
  const labels: string[][] = [];
  const actions: unknown[] = [];
  const after = new Map<number, ((context: unknown) => void)[]>();
  const globals = {
    View: class {}, checking: () => false, props: () => null, ScrollHandle: { new: () => ({}) }, window: () => null,
    localStorage: {
      getItem: (key: string) => data.get(key),
      setItem: (key: string, value: string) => data.set(key, value),
    },
    run: (...args: unknown[]) => actions.push(args),
    apc: async (args: string[]) => { labels.push(args); return { code: 0 }; },
    ...more,
  };
  const cx = {
    notify() {},
    spawn(fn: (context: unknown) => Promise<void>) { fn(cx); },
    timer: {
      every() {},
      after(ms: number, fn: (context: unknown) => void) {
        after.set(ms, [...(after.get(ms) ?? []), fn]);
        return { cancel: () => after.set(ms, (after.get(ms) ?? []).filter(call => call !== fn)) };
      },
    },
  };
  const AgentList = await load("sheet-side", "agents.js", "AgentList", globals);
  const Tabs = await load("sheet-tabs", "main.js", "Tabs", globals);
  return {
    data, labels, actions, cx,
    agents: () => new AgentList(cx, true),
    tabs() { const view = new Tabs(); view.init(null, { ...cx, spawn() {} }); return view; },
    expire(ms: number) { const callbacks = after.get(ms) ?? []; after.delete(ms); for (const call of callbacks) call(cx); },
  };
}

test("the sidebar formats shortcut chords and secondary modifiers like the key guide", async () => {
  const formatShortcut = await load("sheet-side", "menus.js", "formatShortcut");
  const chord = "secondary-shift-PageDown ctrl--";
  expect(formatShortcut(chord, false)).toBe("Ctrl ⇧ Page Down, Ctrl -");
  expect(formatShortcut(chord, true)).toBe("⇧⌘Page Down, ⌃-");
});

test("the first space uses layout clicks over a previously saved panel", async () => {
  const h = await harness();
  h.data.set("panels", '{"s1":"files","s2":"changes"}');
  h.tabs().syncPanel({ id: "s1" }, { hidden: true }, {}, ["files", "changes"], h.cx);
  expect(h.actions).toEqual([]);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: null, s2: "changes" });
});

test("a Changes panel saved before it was a page closes and is forgotten", async () => {
  const h = await harness();
  h.data.set("panels", '{"s1":"changes","s2":"changes"}');
  const tabs = h.tabs();
  // Its saved click falls back to the panel that is left.
  tabs.syncPanel({ id: "s1" }, { hidden: false }, { active: "files" }, ["files"], h.cx);
  expect(h.actions).toEqual([["layout.hide", { id: "panel" }]]);
  tabs.syncPanel({ id: "s1" }, { hidden: true }, { active: "files" }, ["files"], h.cx);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, { active: "files" }, ["files"], h.cx);
  expect(h.actions.length).toBe(1);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: null, s2: null });
});

test("the Changes page is the stack that also holds the terminals", async () => {
  const findPage = await load("sheet-tabs", "main.js", "findPage", { View: class {} });
  const tab = { id: "main", type: "block", content: { tab: "active" } }, changes = { id: "changes", type: "block", content: { mod: "changes" } };
  const layout = (stack: object) => ({ id: "root", type: "row", children: [{ id: "side", type: "block", content: { mod: "spaces" } }, stack] });
  expect(findPage(layout({ id: "center", type: "stack", active: "main", children: [tab, changes] }))).toEqual({ stack: "center", page: "changes", tab: "main", on: false });
  expect(findPage(layout({ id: "center", type: "stack", active: "changes", children: [tab, changes] })).on).toBe(true);
  // An older copy of the layout has it in the side panel: that keeps working as a panel.
  expect(findPage(layout({ id: "panel-body", type: "stack", active: "changes", children: [changes] }))).toBe(null);
  expect(findPage(JSON.parse(await readFile(new URL("../defaults/layouts/main.json", import.meta.url), "utf8")))).toEqual({ stack: "center", page: "changes", tab: "main", on: false });
});

test("a reset that interrupts panel restoration records the final closed state", async () => {
  const h = await harness();
  h.data.set("panels", '{"s2":"files"}');
  const tabs = h.tabs();
  tabs.syncPanel({ id: "s1" }, { hidden: true }, {}, ["files"], h.cx);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["files"], h.cx);
  expect(h.actions.at(-1)).toEqual(["layout.show", { id: "panel" }]);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["files"], h.cx);
  h.expire(1000);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["files"], h.cx);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: null, s2: null });
});

test("closing a panel that is unavailable in this layout preserves its saved choice", async () => {
  const h = await harness();
  h.data.set("panels", '{"s2":"prs"}');
  const tabs = h.tabs();
  tabs.syncPanel({ id: "s1" }, { hidden: false }, { active: "files" }, ["files"], h.cx);
  tabs.syncPanel({ id: "s2" }, { hidden: false }, { active: "files" }, ["files"], h.cx);
  expect(h.actions).toEqual([["layout.hide", { id: "panel" }]]);
  tabs.syncPanel({ id: "s2" }, { hidden: true }, {}, ["files"], h.cx);
  expect(JSON.parse(h.data.get("panels")!)).toEqual({ s1: "files", s2: "prs" });
});

test("the pin button pins with the command, and a second click undoes it", async () => {
  const h = await harness();
  const list = h.agents();
  const agent = { address: "cloud/t1", pinned: false };
  list.togglePin(agent, h.cx);
  list.togglePin(agent, h.cx);
  const pin = (pinned: boolean) => ["terminal.pin", { terminal: "cloud/t1", pinned }];
  expect(h.actions).toEqual([pin(true), pin(false)]);
  h.expire(4000);
  list.togglePin(agent, h.cx);
  expect(h.actions.at(-1)).toEqual(pin(true)); // The state the row shows again counts.
  expect(h.labels).toEqual([]); // The command refuses what isn't the app's: nothing goes around it.
});

test("the sidebar folds to icons, and comes back to its width", async () => {
  const source = await readFile(new URL("../defaults/mods/sheet-tabs/sidebar.js", import.meta.url), "utf8");
  expect(await readFile(new URL("../defaults/mods/sheet-side/sidebar.js", import.meta.url), "utf8")).toBe(source);
  const open = (px: number, saved: Record<string, unknown> = {}, mode = "rail") => {
    const sidebar: any = { id: "sidebar", size: { px }, hidden: false }, store: Record<string, any> = { layout: "main", ...saved };
    const globals = {
      layout: () => ({ id: "root", children: [sidebar] }), layoutOptions: () => ({ sidebar_button: mode }),
      shared: (key: string) => store[key] ?? null, setShared: (key: string, value: unknown) => { store[key] = value; },
      run: (command: string, args: any) => {
        if (args.id !== "sidebar") return;
        if (command === "layout.resize") sidebar.size = { px: args.px };
        else sidebar.hidden = command === "layout.hide";
      },
    };
    const names = ["isFolded", "toggleSidebar", "snapped", "buttonLabel"];
    const mod = new Function(...Object.keys(globals), `${source.replace(/^import .*;\n/gm, "").replace(/^export /gm, "")}; return { ${names} };`)(...Object.values(globals));
    return { ...mod, sidebar, store };
  };
  const side = open(339);
  expect([side.isFolded(), side.buttonLabel(false)]).toEqual([false, "Fold sidebar"]);
  side.toggleSidebar();
  expect([side.sidebar.size.px, side.isFolded(), side.buttonLabel(false)]).toEqual([56, true, "Unfold sidebar"]);
  side.toggleSidebar();
  expect(side.sidebar.size.px).toBe(339);
  // To the width kept for this layout, else for all of them, as an import brings them.
  const width = '["sidebar.width","main"]';
  for (const [saved, back] of [[{ [width]: 300 }, 300], [{ "sidebar.width": 262 }, 262], [{}, 268]] as const) {
    const folded = open(56, saved);
    folded.toggleSidebar();
    expect(folded.sidebar.size.px).toBe(back);
  }
  // Folded from a width that is neither view, it does not come back there.
  const between = open(80, { [width]: 339 });
  between.toggleSidebar(); between.toggleSidebar();
  expect([between.sidebar.size.px, between.store[width]]).toEqual([339, 339]);
  expect([56, 57, 87, 88, 119, 120, 339].map(side.snapped)).toEqual([null, 120, 120, 120, 120, null, null]);
  const hides = open(268, {}, "hide");
  hides.toggleSidebar();
  expect([hides.sidebar.hidden, hides.sidebar.size.px]).toEqual([true, 268]);
});

test("a width between the two views is replaced once, and never kept for unfolding", async () => {
  const h = await harness({ rememberWidth: (width: number) => h.data.set("kept", String(width)), snapped: (width: number) => width < 120 ? 120 : null, resizeSidebar: (px: number) => h.actions.push(["resize", px]) });
  const tabs = h.tabs();
  tabs.settleSidebar(339, h.cx);
  h.expire(350);
  expect(h.data.get("kept")).toBe("339");
  tabs.settleSidebar(200, h.cx);
  tabs.settleSidebar(80, h.cx);
  h.expire(350);
  expect([h.data.get("kept"), h.actions.at(-1)]).toEqual(["339", ["resize", 120]]);
  tabs.settleSidebar(80, h.cx);
  h.expire(350);
  expect(h.actions.length).toBe(1);
});

test("choosing what the sidebar button does never folds the sidebar", async () => {
  let mode = "hide", folded = false;
  const calls: string[] = [];
  const h = await harness({ sidebarMode: () => mode, isFolded: () => folded, fold: () => calls.push("fold"), unfold: () => calls.push("unfold"), showSidebar: () => calls.push("show"), hideSidebar: () => calls.push("hide") });
  const tabs = h.tabs();
  tabs.syncSidebar({ hidden: true });
  mode = "rail";
  tabs.syncSidebar({ hidden: true });
  expect(calls).toEqual(["show"]);
  folded = true;
  mode = "hide";
  tabs.syncSidebar({ hidden: false });
  expect(calls).toEqual(["show", "unfold", "hide"]);
});

test("the spaces list takes the share of the height its spaces need, and never one that can't be", async () => {
  // The two lists as the window lays them out, and what the sidebar does about it until it rests.
  const settle = async (total: number, tall: number, change: (lists: any, root: any) => void = () => {}, checked = false, tallAgents = 700) => {
    const node = (id: string, weight: number) => ({ id, size: { weight } as any, min: 1 });
    const lists: any = { id: "sidebar-lists", resizable: false, children: [node("spaces", 1), node("agents", 2)] }, root: any = { id: "root", children: [lists] };
    change(lists, root);
    const ran: any[] = [], [spaces] = lists.children;
    const Side = await load("sheet-side", "main.js", "SheetSide", {
      View: class {}, checking: () => checked, layout: () => root, settings: () => ({ zoom: 1 }),
      listHeight: await load("sheet-side", "spaces.js", "listHeight"), findNode: (_root: unknown, id: string) => id === "spaces" ? spaces : lists, agentsTall: () => tallAgents,
      run: (_name: string, { weight }: any) => { ran.push(weight); spaces.size = { weight }; },
    });
    const side = new Side(), height = () => {
      const shown = lists.children.filter((n: any) => !n.hidden), sum = shown.reduce((n: number, c: any) => n + (c.size?.weight ?? 1), 0);
      return total * (spaces.size?.weight ?? 1) / sum;
    };
    side.spaces = { tall, one: 46 };
    for (let i = 0; i < 6; i++) {
      side.measure(height(), { timer: { after: (_ms: number, call: any) => { call({ notify() {} }); } } });
      side.fit(root, 34);
    }
    return { ran, height: Math.round(height()) };
  };
  expect(await settle(700, 1 * 46, undefined, false, 200)).toMatchObject({ height: 175 });
  expect(await settle(700, 9 * 46, undefined, false, 200)).toMatchObject({ height: 448 }); // The agents need less.
  expect(await settle(1250, 24 * 46, undefined, false, 86)).toMatchObject({ height: 34 + 24 * 46 }); // Also when that is over nine tenths.
  const three = await settle(500, 3 * 46);
  expect(three.height).toBe(172);
  expect(three.ran.length).toBe(1); // Once, then it rests.
  // A tiny window: every share is a real one, and the agents keep some room.
  for (const total of [30, 80, 108, 120]) for (const weight of (await settle(total, 4 * 46)).ran) expect(weight > 0 && Number.isFinite(weight)).toBe(true);
  expect((await settle(500, 3 * 46, (lists) => { lists.children[0].size.weight = 30; })).height).toBe(172); // An older saved share.
  // Left alone: a line that can be dragged, a size in pixels or from an option, no agents, and `apollo-app check`.
  for (const change of [
    (lists: any) => { delete lists.resizable; }, (lists: any) => { lists.children[0].size = { px: 200 }; }, (lists: any) => { lists.children[1].hidden = true; },
    ...[{ weight: 5 }, null].map((size) => (_lists: any, root: any) => { root.options = { big: { set: { on: { spaces: { size } } } } }; }),
  ]) expect((await settle(500, 3 * 46, change)).ran).toEqual([]);
  expect((await settle(500, 3 * 46, () => {}, true)).ran).toEqual([]);
});

test("the sidebar is one list, with a box per machine, also with this computer alone", async () => {
  let active: string | undefined = "sidebar-lists", checked = false;
  const ran: any[] = [], page = () => ({ id: "sidebar-body", type: "stack", active, children: [{ id: "sidebar-lists" }, { id: "sidebar-machines" }] });
  const sidebar = async (part: string, root: () => any) => {
    const side = new (await load("sheet-side", "main.js", "SheetSide", {
      View: class {}, checking: () => checked, findNode: () => root(),
      run: (name: string, args: any) => { ran.push([name, args.stack, args.child]); active = args.child; },
    }))();
    return Object.assign(side, { part });
  };
  const top = await sidebar("top", page), boxes = await sidebar("machines", page);
  const show = () => { ran.length = 0; for (let i = 0; i < 3; i++) { top.showPage({}); if (active === "sidebar-machines") boxes.showPage({}); } return ran.map(call => call[2]); };
  checked = true;
  expect(show()).toEqual([]); // `apollo-app check` changes nothing.
  checked = false;
  expect(show()).toEqual(["sidebar-machines"]); // From a window closed on the two lists; once, then it rests.
  expect(show()).toEqual([]);
  // A layout of the person's own, without the two pages, stays as it is.
  (await sidebar("top", () => null)).showPage({});
  expect(ran).toEqual([]);
});

test("both pages of the sidebar work on one record of the machines to connect again", async () => {
  const store: Record<string, any> = { "sidebar.reconnecting": { devbox: { error: "refused", busy: true }, lab: { error: "refused" } } };
  let host: any[] = [{ name: null, connected: true }, { name: "devbox" }, { name: "lab" }], live = "lists", listed = true, answer: ((r: any) => void) | null = null;
  const asked: string[] = [], local = new Map([["machines.folded", '["lab"]']]);
  const page = async (name: string) => {
    const timers: any[] = [], tasks: any[] = [], SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
      spaces: () => [], panes: () => [], window: () => ({ visible: true }), checking: () => false, machines: () => host, machineRecords: () => null,
      apc: (args: string[]) => {
        // apc's list, from when devbox was still there and rebuilt.
        if (args[1] === "ls") return Promise.resolve(listed ? { code: 0, stdout: JSON.stringify({ machines: [{ name: "devbox", state: "unreachable", why: 'a different core answers there ("new")' }] }) } : { code: 1 });
        asked.push(args.slice(1, 3).join(" "));
        return new Promise(done => { answer = done; });
      },
      shared: (key: string) => structuredClone(store[key] ?? null), setShared: (key: string, value: any) => { store[key] = structuredClone(value); },
      localStorage: { getItem: (key: string) => local.get(key) ?? null, setItem: (key: string, value: string) => local.set(key, value) },
    });
    const cx = { notify() {}, spawn: (fn: any) => { tasks.push(fn(cx)); }, timer: { every: (_ms: number, fn: any) => timers.push(fn) } };
    const list = new SpaceList(cx, true, () => live === name);
    return { list, names: () => list.remotes([]), connect: (machine: string) => list.reconnect({ name: machine, target: machine }, cx), tick: () => { for (const fn of timers) fn(cx); }, done: () => Promise.all(tasks) };
  };
  const reply = async (r: any) => { answer!(r); await new Promise(done => setTimeout(done, 1)); };
  const [lists, boxes] = [await page("lists"), await page("machines")];
  await new Promise(done => setTimeout(done, 1));
  expect(lists.list.machines.length).toBe(1);
  listed = false; // From here on it does not answer.
  expect([lists.names(), boxes.names()]).toEqual([["devbox", "lab"], ["devbox", "lab"]]); // From before the restart.

  // Asked for on one page; the other one, shown meanwhile, knows and does not ask again.
  lists.connect("lab");
  live = "machines";
  boxes.tick();
  boxes.connect("lab");
  expect(asked).toEqual(["add lab"]);
  await reply({ code: 1, stderr: "still refused" });
  expect(boxes.list.reconnecting.lab.error).toBe("still refused");
  boxes.connect("lab");
  expect(asked).toEqual(["add lab", "add lab"]);
  lists.list.setFold("vps", true); // On the other page, while it is at it.
  await reply({ code: 0, stdout: "{}" });
  expect(JSON.parse(local.get("machines.folded")!)).toEqual(["vps"]); // Only its own box opens.
  expect(Object.keys(boxes.list.reconnecting)).toEqual(["devbox"]);
  expect(boxes.names()).toEqual(["devbox", "lab"]); // Never out of the list.

  // Connect, clicked just as it came back by itself, takes nothing out.
  host = [{ name: null, connected: true }, { name: "devbox", connected: true }, { name: "lab", connected: true }];
  boxes.connect("devbox");
  expect(asked.length).toBe(2);
  boxes.tick();
  // Both are removed: the page that waited has nothing left to show, from its first draw on.
  host = [{ name: null, connected: true }];
  live = "lists";
  expect([lists.names(), (await page("lists")).names()]).toEqual([[], []]);
  for (let i = 0; i < 3; i++) lists.tick();
  expect(lists.names()).toEqual([]);

  // Closed in the middle of it: it can be tried again after a while.
  store["sidebar.reconnecting"] = { devbox: { busy: Date.now() - 121000 } };
  lists.connect("devbox");
  expect(asked.length).toBe(3);
  await reply({ code: 0, stdout: "{}" });
  await lists.done();
});

test("an agent's time is one thing on both pages of the sidebar", async () => {
  const h = await harness({ agents: () => [] }), minute = 60000;
  const [lists, boxes] = [h.agents(), h.agents()], busy = [{ address: "t1", status: "working" }];
  lists.track(busy, minute);
  boxes.track(busy, 11 * minute); // Another machine was added meanwhile.
  expect(boxes.changed.t1.at).toBe(minute);
  boxes.track([{ address: "t1", status: "idle" }], 12 * minute);
  boxes.track(busy, 13 * minute);
  lists.track(busy, 14 * minute); // And removed again.
  expect(lists.changed.t1.at).toBe(13 * minute);
});

test("the spaces list asks for the machines once, and follows what apollo-core tells of them", async () => {
  let late: (r: any) => void = () => {}, answer: () => Promise<any> = async () => ({ code: 0, stdout: '{"machines":[]}' });
  let asked = 0, records: any = null, host: any[] = [{ name: null, connected: true }];
  const timers: any[] = [], tasks: any[] = [], cx: any = { notify() {}, spawn: (fn: any) => { tasks.push(fn(cx)); }, timer: { every: (_ms: number, fn: any) => timers.push(fn) } };
  const SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
    spaces: () => [], panes: () => [], machines: () => host, machineRecords: () => records, window: () => ({ visible: true }), checking: () => false,
    localStorage: { getItem: () => null, setItem() {} }, shared: () => null, setShared() {},
    apc: () => { asked++; return answer(); },
  });
  const list = new SpaceList(cx, false);
  await Promise.all(tasks);
  host = [...host, { name: "vps", connected: false }];
  for (const tick of [...timers, ...timers]) tick(cx);
  expect([asked, list.machines]).toEqual([1, []]);
  records = [{ name: "vps", state: "needs_login" }, { name: "lab", state: "disconnected" }, { name: "box", state: "connected", temporary: true }];
  list.followMachines();
  expect([asked, list.machines]).toEqual([1, [records[0]]]);
  // An answer that was asked for before counts less than what was told meanwhile.
  answer = () => new Promise(done => { late = done; });
  list.refreshMachines(cx);
  records = [{ name: "vps", state: "connected" }];
  list.followMachines();
  late({ code: 0, stdout: '{"machines":[{"name":"vps","state":"needs_login"}]}' });
  await Promise.all(tasks);
  expect(list.machines).toEqual(records);
});

test("a spaces list that is not shown looks nothing up, and catches up when it is", async () => {
  let live = true;
  const timers: any[] = [], looked: string[][] = [], change: (() => void)[] = [];
  const SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
    spaces: () => [{ id: "s1", name: "a", folder: "/r", machine: null, tabs: [] }], panes: () => [], machines: () => [{ name: null, layout: "ready" }], machineRecords: () => null,
    window: () => ({ visible: true, active: true }), checking: () => false, localStorage: { getItem: () => null, setItem() {} },
    shared: () => null, setShared() {}, apc: async () => ({ code: 0, stdout: '{"machines":[]}' }), exec: async () => ({ code: 0, stdout: "/r\n", stderr: "" }),
    watchFolder: () => Object.assign(new Promise<void>(done => change.push(done)), { cancel() {} }),
  });
  const tasks: Promise<void>[] = [], cx: any = { notify() {}, spawn: (fn: any) => { tasks.push(fn(cx)); }, timer: { every: (_ms: number, fn: any) => timers.push(fn) } };
  const list = new SpaceList(cx, false, () => live), tick = async () => { for (const fn of timers) fn(cx); await new Promise(done => setTimeout(done, 5)); };
  const check = list.check.bind(list);
  list.check = (key: string, cx: any) => { looked.push(JSON.parse(key)); return check(key, cx); };
  await tick();
  expect(looked.length).toBe(1);
  live = false;
  change.splice(0).forEach(done => done()); // An edit in the repository.
  await tick();
  expect([looked.length, change.length]).toEqual([1, 0]);
  live = true;
  await tick();
  expect([looked.length, change.length]).toEqual([2, 1]);
});

test("where you are keeps its tint with an accent that has an alpha", async () => {
  const here = await load("sheet-side", "agents.js", "here");
  const tint = await load("sheet-side", "agents.js", "tint");
  expect(["#fb4934", "#ff990080", "tomato"].map((color) => tint(color, "55"))).toEqual(["#fb493455", "#ff990055", null]);
  expect(["#fabd2f", "#ff990080", "#f90"].map((accent) => here({ accent, selected: "#333333" }))).toEqual(["#fabd2f24", "#ff990024", "#333333"]);
});

test("every agent has its space's color, as the space's card does, and only yours is full", async () => {
  const seen: any[] = [];
  const el: any = new Proxy({}, { get: (_, key) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => { if (key === "bg" || key === "opacity") seen.push([key, args[0]]); return el; } });
  const agent = (n: number, focused: boolean) => ({ address: `t${n}`, pane: `p${n}`, tab: `b${n}`, space: `s${n}`, space_name: `S${n}`, status: "working", focused, program: { name: "Claude", icon: "x.svg", agent: true }, seq: n, names: { short: "Fix it" } });
  const h = await harness({
    agents: () => [agent(1, true), agent(2, false)], shared: (key: string) => key === "space.colors" ? { s1: "#111111", s2: "#222222" } : null, setAgentOrder() {}, settings: () => ({}), layoutOptions: () => ({}), focused: () => null,
    markFill: (_t: any, color: string) => color, div: () => el, h_flex: () => el, v_flex: () => el, svg: () => el, image: () => el,
  });
  const theme = { blocked: "#f00", chrome: "#000", raised: "#333333", accent: "#fabd2f", hover: "#444444" };
  h.agents().rows(theme, false);
  const after = (color: string) => seen[seen.findIndex(([key, value]) => key === "bg" && value === color) + 1];
  expect([after("#111111"), after("#222222")]).toEqual([["opacity", 1], ["opacity", 0.55]]);
  seen.length = 0;
  h.agents().rows(theme, true);
  expect(seen).toContainEqual(["bg", "#22222238"]);
});

test("the right-click menus of agents, helpers and machines offer what applies", async () => {
  let agents: any[] = [], machines: any[] = [], panes: any[] = [], tabs: any[] = [];
  let terminals: any[] = [{ address: "t1", names: { short: "Fix it" } }, { address: "t2", parent: "t1" }];
  let records: any[] | null = null;
  const items = await load("menu", "main.js", "items", {
    View: class {}, agents: () => agents, machines: () => machines, machineRecords: () => records, panes: () => panes, terminals: () => terminals, spaces: () => [{ tabs }],
  });
  const menu = (tab: string, target: any) => items({ tab, target }).map(([label, command]: string[]) => `${label}: ${command}`);
  const agent = { address: "t1", pane: "p1", tab: "b1", status: "idle", pinned: false, agent_name: null };
  agents = [{ ...agent, agent_name: "Fix Login" }];
  expect(menu("agent", { terminal: "t1" })).toEqual(["Rename agent: agent.rename", "Use its own title: agent.rename", "Pin to the top: terminal.pin", "Split right: pane.split", "Split down: pane.split", "Keep in the background: agent.background", "Close: pane.close"]);
  agents = [{ ...agent, status: "working", pinned: true }];
  expect(menu("agent", { terminal: "t1" })).toEqual(["Rename agent: agent.rename", "Unpin: terminal.pin", "Interrupt: agent.interrupt", "Split right: pane.split", "Split down: pane.split", "Keep in the background: agent.background", "Close: pane.close"]);
  // Its own title is back once the name its card shows is gone: the agent's, else its pane's, else its tab's.
  const own = () => items({ tab: "agent", target: { terminal: "t1" } }).filter(([label]: string[]) => label === "Use its own title").map(([, ...what]: any[]) => what);
  tabs = [{ id: "b1", named: true }];
  agents = [{ ...agent, agent_name: "Fix Login", pane_name: "server" }];
  expect(own()).toEqual([["agent.rename", { terminal: "t1", name: "" }]]);
  agents = [{ ...agent, pane_name: "server" }];
  expect(own()).toEqual([["pane.rename", { pane: "p1", name: "" }]]);
  agents = [agent];
  expect(own()).toEqual([["tab.rename", { id: "b1", name: "" }]]);
  agents = [agent, { ...agent, address: "t9", pane: "p9" }];
  expect(own()).toEqual([]);
  // The app called the tab so, and no person.
  for (const tab of [{ id: "b1", named: false }, { id: "b1", named: true, automatic: true }]) {
    [tabs, agents] = [[tab], [agent]];
    expect(own()).toEqual([]);
  }
  expect(menu("agent", { terminal: "gone" })).toEqual([]);
  // One with a starter goes back to that one instead.
  terminals[0].parent = "t0";
  terminals.push({ address: "t0", names: { short: "lead" } });
  expect(menu("agent", { terminal: "t1" })).toContain("Send back to lead: terminal.park");
  expect(menu("agent", { terminal: "t1" })).not.toContain("Keep in the background: agent.background");
  terminals = [{ address: "t1", names: { short: "Fix it" } }, { address: "t2", parent: "t1" }];
  // A tab keeps its agents only when it has one.
  const close = (id: string) => items({ tab: "tab", target: { id, space: "s1" } }).slice(2).filter(([, command]: string[]) => command === "tab.close");
  expect(close("b1")).toEqual([["Close", "tab.close", { id: "b1" }], ["Close, keep agents", "tab.close", { id: "b1", keep_agents: true }]]);
  expect(close("b2")).toEqual([["Close", "tab.close", { id: "b2" }]]);
  // What an agent started and is no agent has no name to give; an agent without a pane has.
  expect(menu("helper", { terminal: "t2" })).toEqual(["Peek: terminal.peek", "Keep as a tab: terminal.keep", "Interrupt: agent.interrupt", "End: terminal.kill"]);
  agents.push({ address: "t2", pane: "", tab: "", status: "idle", agent_name: "Second Look" });
  for (const tab of ["agent", "helper"]) expect(menu(tab, { terminal: "t2" })).toEqual(["Peek: terminal.peek", "Rename agent: agent.rename", "Use its own title: agent.rename", "Keep as a tab: terminal.keep", "Interrupt: agent.interrupt", "End: terminal.kill"]);
  // The pane shows t2 in place of its own terminal: that is the agent to name.
  terminals = [{ address: "t1", names: { short: "Lead" } }, { address: "t2", parent: "t1" }];
  panes = [{ pane: "p1", terminal: "t1", agent_terminal: "t2", name: "server" }];
  expect(items({ tab: "pane", target: { pane: "p1", terminal: "t2" } }).slice(0, 2)).toEqual([["Rename agent", "agent.rename", { terminal: "t2" }], ["Rename", "pane.rename", { pane: "p1" }]]);
  expect(menu("pane", { pane: "p1", terminal: "t2" })).toContain("Send back to Lead: terminal.park");
  panes = [{ pane: "p1", terminal: "t1", agent_terminal: null }];
  expect(menu("pane", { pane: "p1", terminal: "t1" })[0]).toBe("Rename: pane.rename");
  // A pane alone in its tab can only go to another one. With others beside it, it moves among them.
  const moves = (pane: string) => items({ tab: "move", target: { pane } }).map(([label, command, args]: any[]) => [label, command, args.to]);
  panes = [{ pane: "p1", tab: "b1" }];
  expect(moves("p1")).toEqual([["To another tab…", "pane.move", undefined]]);
  panes.push({ pane: "p2", tab: "b1" });
  expect(moves("p1")).toEqual([...["Left", "Right", "Up", "Down"].map((side) => [side, "pane.move", side.toLowerCase()]), ["To a new tab", "pane.move", "tab"], ["To another tab…", "pane.move", undefined]]);
  expect(moves("gone")).toEqual([]);
  // A tab goes into another one when there is one.
  const merges = () => menu("tab", { id: "b1", space: "s1" }).includes("Move tab into…: tab.merge");
  tabs = [{ id: "b1" }];
  expect(merges()).toBe(false);
  tabs = [{ id: "b1" }, { id: "b2" }];
  expect(merges()).toBe(true);
  machines = [{ name: null, connected: true }, { name: "devbox", connected: true, off: false }];
  expect(menu("machine", { machine: "devbox" })).toEqual(["New space there: space.new", "Rename: machine.rename", "Update apollo-core: machine.update", "Disconnect: machine.disconnect", "Remove: machine.remove"]);
  machines[1] = { name: "devbox", connected: false, off: false };
  expect(menu("machine", { machine: "devbox" })).toEqual(["Connect: machine.connect", "Rename: machine.rename", "Update apollo-core: machine.update", "Disconnect: machine.disconnect", "Remove: machine.remove"]);
  machines[1] = { name: "devbox", connected: false, off: true };
  expect(menu("machine", { machine: "devbox" })).toEqual(["Connect: machine.connect", "Rename: machine.rename", "Remove: machine.remove"]);
  records = [{ name: "devbox", network: true }]; // Its name comes from the network.
  expect(menu("machine", { machine: "devbox" })).toEqual(["Connect: machine.connect", "Remove: machine.remove"]);
  expect(menu("machine", { machine: null })).toEqual(["New space: space.new", "Add a machine: machine.add"]);
});

test("an entry that takes a name away shows no key: the key asks for a name", async () => {
  const shortcut = await load("menu", "main.js", "shortcut", { View: class {}, window: () => ({ platform: "macos" }),
    directKey: (action: string) => ({ "pane.rename": "f2", "tab.rename": "alt-f2" })[action] ?? null });
  expect([shortcut("pane.rename", { pane: "p1" }), shortcut("tab.rename", { id: "b1" })]).toEqual(["F2", "⌥F2"]);
  expect([shortcut("pane.rename", { pane: "p1", name: "" }), shortcut("tab.rename", { id: "b1", name: "" })]).toEqual(["", ""]);
});

test("those an agent started stand below it, set in, and move with it in every order", async () => {
  // What is drawn: texts, tips and how far each card is set in.
  let handlers: Record<string, any> = {}, texts: string[] = [], tips: string[] = [], icons: string[] = [], sets: [string, number][] = [];
  const el: any = new Proxy({}, { get: (_, key) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => {
    if (key === "on_mouse_down" || key === "on_click") handlers[key] = [...(handlers[key] ?? []), args.at(-1)];
    if (key === "child" && typeof args[0] === "string") texts.push(args[0]);
    if (key === "tooltip") tips.push(args[0]);
    if (key === "id" && /^agent-(?!icon|section)/.test(args[0])) sets.push([args[0].slice(6), 0]);
    if (key === "ml") sets.at(-1)![1] = args[0];
    return el;
  } });
  const agent = { address: "t1", pane: "p1", tab: "b1", space: "s1", space_name: "Shop", status: "working", program: { name: "Claude", icon: "x.svg", agent: true }, seq: 1, names: { short: "Fix it" }, pinned: false, starter: null, depth: 0 };
  const child = (address: string, starter: string, depth: number, short: string) => ({ ...agent, address, pane: "", tab: "", names: { short }, starter, depth });
  // As agents() lists them. t6 was kept: it has a pane, and t7, which it started, stands below it.
  const other = { ...agent, address: "t5", pane: "p5", tab: "b5", names: { short: "Other work" }, space: "s2", space_name: "Docs", seq: 9 };
  let list: any[] = [{ ...agent, status: "idle" }, child("t2", "t1", 1, "tests"), child("devbox/t4", "t2", 2, "review"), child("t8", "devbox/t4", 3, "deep"), child("t3", "t1", 1, "Second Look"), other,
    { ...agent, address: "t6", pane: "p6", tab: "b6", names: { short: "Kept" }, seq: 5 }, child("t7", "t6", 1, "seven")];
  const opened: any[] = [], orders: string[][] = [];
  let grouped = false;
  const h = await harness({
    agents: () => list, spaces: () => [], shared: (key: string) => key === "agents.sort" && grouped ? "grouped" : null, setAgentOrder: (order: string[]) => orders.push(order), settings: () => ({}), markFill: () => "#fff", machines: () => [], machineLabel: (name: string) => name,
    openOverlay: (spec: any) => opened.push(spec), div: () => el, h_flex: () => el, v_flex: () => el, svg: (path: string) => { icons.push(path); return el; }, image: () => el,
  });
  const theme = { blocked: "#f00", chrome: "#000", raised: "#333333", accent: "#fabd2f" }, view = h.agents();
  const rows = (folded = false, boxes: any = null) => { handlers = {}; texts = []; tips = []; icons = []; sets = []; opened.length = h.actions.length = 0; return view.rows(theme, folded, boxes); };
  const family = ["t1", "t2", "devbox/t4", "t8", "t3"], order = () => orders.at(-1)!;

  // By priority. t1 is idle and what it started works: they don't lift it.
  rows();
  expect(order()).toEqual(["t5", "t6", "t7", ...family]);
  expect(sets).toEqual([["t5", 0], ["t6", 0], ["t7", 16], ["t1", 0], ["t2", 16], ["devbox/t4", 32], ["t8", 32], ["t3", 16]]); // Two steps at most.
  expect(icons.filter(icon => icon.includes("corner-down-right"))).toHaveLength(5);
  expect(tips.filter(tip => tip.includes("from "))).toEqual(["Shop · seven · from Kept", "Shop · tests · from Fix it", "Shop · review · from tests · devbox", "Shop · deep · from review", "Shop · Second Look · from Fix it"].map(tip => expect.stringContaining(tip)));
  // The one that waits lifts them all, and stays where it is among them. The next and the previous agent go by that, too.
  list = list.map(a => a.address === "t3" ? { ...a, status: "blocked" } : a);
  for (const folded of [false, true]) {
    rows(folded);
    expect(order()).toEqual([...family, "t5", "t6", "t7"]);
    expect(sets.map(([address]) => address)).toEqual(order());
    for (const open of handlers.on_mouse_down) open();
    expect(opened.map((o) => [o.props.tab, o.props.target.terminal])).toEqual(order().map(address => [["t1", "t5", "t6"].includes(address) ? "agent" : "helper", address]));
    for (const click of handlers.on_click) click(null, { stop_propagation() {} });
    expect(h.actions.slice(0, 2)).toEqual([["pane.focus", { pane: "p1" }], ["terminal.peek", { terminal: "t2" }]]);
    if (folded) expect([tips[0], tips[4]]).toEqual(["Fix it · Shop · Idle", "Second Look · from Fix it · Shop · Needs you"]);
  }
  view.narrow = true;
  rows();
  expect(sets.slice(0, 3)).toEqual([["t1", 0], ["t2", 8], ["devbox/t4", 16]]);
  view.narrow = false;

  // In the box of the machine it runs on. There its starter isn't above it, so it says who that is.
  expect(rows(false, [null, "devbox"]).map((box: any[]) => box.length)).toEqual([7, 1]);
  expect(texts.join(" ")).toContain("review Working · by tests · Shop · <1m");
  expect(sets.find(([address]) => address === "devbox/t4")).toEqual(["devbox/t4", 0]);
  // Only one with a pane of its own is pinned; what it started goes with it.
  list = list.map(a => ["t6", "t2"].includes(a.address) ? { ...a, pinned: true } : a);
  expect(rows().length).toBe(9); // With the heading of the pinned ones.
  expect(order()).toEqual(["t6", "t7", ...family, "t5"]);
  grouped = true;
  expect(rows().length).toBe(11);
  expect(order()).toEqual(["t6", "t7", ...family, "t5"]);
  // Kept as a tab, it is an agent like the others.
  list = list.map(a => a.address === "t3" ? { ...a, pane: "p3", tab: "b3", starter: null, depth: 0 } : a);
  rows();
  expect(sets.find(([address]) => address === "t3")).toEqual(["t3", 0]);
});

test("agents in the background are a group of their own at the end", async () => {
  let handlers: any[] = [], texts: string[] = [], ids: string[] = [];
  const el: any = new Proxy({}, { get: (_, key) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => {
    if (key === "on_click") handlers.push(args.at(-1));
    if (key === "id") ids.push(args[0]);
    if (key === "child" && typeof args[0] === "string") texts.push(args[0]);
    return el;
  } });
  const agent = { address: "t1", pane: "p1", tab: "b1", space: "s1", space_name: "Shop", status: "idle", program: { name: "Claude", icon: "x.svg", agent: true }, seq: 1, names: { short: "Fix it" }, pinned: false, background: false };
  const back = (address: string, short: string, more = {}) => ({ ...agent, address, pane: "", tab: "", background: true, names: { short }, ...more });
  let list: any[] = [agent, back("t2", "Fix the flaky test", { status: "blocked" }), back("t6", "tests", { starter: "t2", depth: 1 }), back("t3", "Release"), back("t4", "server"),
    back("t5", "Claude"), back("devbox/t7", "Reviewer", { space: "", space_name: "api" })];
  const orders: string[][] = [], told: any[] = [];
  let grouped = false, hidden: string[] = [];
  const h = await harness({
    agents: () => list, spaces: () => [], shared: (key: string) => key === "agents.sort" ? grouped ? "grouped" : null : key === "agents.folded" ? hidden : null, setShared: (...args: any[]) => told.push(args),
    setAgentOrder: (order: string[]) => orders.push(order), settings: () => ({}), markFill: () => "#fff", machines: () => [], machineLabel: (name: string) => name, div: () => el, h_flex: () => el, v_flex: () => el, svg: () => el, image: () => el,
  });
  const theme = { blocked: "#f00", chrome: "#000", raised: "#333333", accent: "#fabd2f" }, view = h.agents();
  const rows = (folded: boolean, boxes: any = null) => { handlers = []; texts = []; ids = []; return view.rows(theme, folded, boxes); };
  for (grouped of [false, true]) {
    // By priority or by space: after the others, with a heading and how many there are.
    expect(rows(false).length).toBe(8 + (grouped ? 1 : 0));
    expect(orders.at(-1)![0]).toBe("t1");
    expect(orders.at(-1)!.slice(1, 3)).toEqual(["t2", "t6"]); // With the one that it started.
    expect(texts.slice(texts.indexOf("Background"), texts.indexOf("Background") + 2)).toEqual(["Background", "6"]);
    for (const name of ["Fix the flaky test", "Release", "server", "Claude", "tests", "Reviewer"]) expect(texts).toContain(name);
    expect(texts.filter(text => text === "· Shop").length).toBe(grouped ? 5 : 6); // Each says its space.
    expect(rows(true).length).toBe(7);
  }
  // A click shows it over the tab, as an agent that another one started.
  grouped = false;
  rows(false);
  h.actions.length = 0;
  handlers[ids.filter(id => id.startsWith("agent-") && !id.startsWith("agent-icon")).indexOf("agent-t2")](null, { stop_propagation() {} });
  expect(h.actions).toEqual([["terminal.peek", { terminal: "t2" }]]);
  // Each machine has its own, and a folded group stays closed.
  expect(rows(false, [null, "devbox"]).map((box: any[]) => box.length)).toEqual([7, 2]);
  hidden = ["background"];
  expect(rows(false, [null, "devbox"]).map((box: any[]) => box.length)).toEqual([2, 2]);
  // A pinned one is with the pinned.
  hidden = [];
  list = list.map(a => a.address === "t3" ? { ...a, pinned: true } : a);
  rows(false);
  expect([orders.at(-1)![0], texts[texts.indexOf("Background") + 1]]).toEqual(["t3", "5"]);
});

// An element that takes every call, and keeps what some of them were given.
const element = (keep: Record<string, any[]>) => {
  const el: any = new Proxy({}, { get: (_, key: string) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => { keep[key]?.push(args[0]); return el; } });
  return el;
};

test("each grouping of the sidebar keeps its place in its list", async () => {
  const keep = { on_size_change: [] as any[] }, el = element(keep), store: Record<string, any> = {}, went: [string, number][] = [];
  const handle = (by: string) => ({ scroll_to_item: (at: number) => went.push([by, at]) });
  const Side = await load("sheet-side", "main.js", "SheetSide", {
    View: class {}, div: () => el, h_flex: () => el, v_flex: () => el, icon: () => el, image: () => el, settings: () => ({}), updates: () => ({ app: {} }), formatShortcut: () => "", directKey: () => "", checking: () => true, layout: () => null, findNode: () => null, window: () => ({}),
    spaces: () => [{ id: "s1", active: true }], agents: () => [], shared: (key: string) => store[key], bySpace: () => store["sidebar.group"] === "space",
  });
  const side = Object.assign(new Side(), { part: "machines", agents: {}, revealed: new Map(), scrolls: { machine: handle("machine"), space: handle("space") }, boxes: () => null, spaces: { activeAt: 7, pressed: null, rows: () => [] } });
  const draw = (height: number) => { keep.on_size_change.length = 0; side.spaceList({}, false, true, 268); for (const told of keep.on_size_change) told({ height }, { notify() {} }); return went.splice(0); };
  expect(draw(600).length).toBeGreaterThan(0); // What is in front is in view at first.
  expect(draw(600)).toEqual([]);
  store["sidebar.group"] = "space";
  expect(draw(600)).toEqual([["space", 7]]);
  delete store["sidebar.group"];
  expect(draw(600)).toEqual([]); // Back, a new element says its size again: nobody moved this list.
  expect(draw(400)).toEqual([["machine", 7]]); // A window that got lower.
});

test("grouped by space, keys go through the agents as they stand there", async () => {
  const part = (id: string, machine: string | null, group?: string) => ({ w: { id, machine, group, name: id } });
  const [shop, docs, far] = [part("s1", null, "g-1"), part("s2", null), part("devbox/s7", "devbox", "g-1")], asked: any[] = [], el = element({});
  const spaceBoxes = await load("sheet-side", "groups.js", "spaceBoxes", {
    div: () => el, svg: () => el, h_flex: () => el, markFill: () => "#111111", trying: () => false, run() {}, openMenu() {},
    joined: await load("sheet-side", "agents.js", "joined"), keyOf: await load("sheet-side", "agents.js", "keyOf"),
  });
  const list: any = { pressed: null, ordered: () => [shop, docs, far], foldedSpaces: () => new Set(), frame: (_t: any, rows: any[]) => rows, spaceHead: () => el, where: () => el, stateOf: () => ({ connected: true }), failure: () => [], guidance: () => [], remotes: () => [] };
  spaceBoxes(list, {}, false, [shop.w, docs.w, far.w], [], {}, { agentsOf: (ids: string[]) => { asked.push(ids); return () => []; }, front() {}, status: () => null, machines: [] });
  expect(asked).toEqual([["s1", "devbox/s7", "s2"]]);
});

test("the parts of a space have one color, and the folds of spaces that are gone are forgotten", async () => {
  const store: Record<string, any> = { "space.colors": { s1: "ansi1", "devbox/s7": "ansi2" } }, local = new Map([["spaces.folded", '["gone"]']]);
  const spaces = [{ id: "s1", name: "Shop", group: "g-1" }, { id: "devbox/s7", name: "Shop", machine: "devbox", group: "g-1" }];
  const SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
    spaces: () => spaces, panes: () => [], machines: () => [], machineRecords: () => null, checking: () => true, spaceBoxes: () => [], joined: await load("sheet-side", "agents.js", "joined"),
    localStorage: { getItem: (key: string) => local.get(key) ?? null, setItem: (key: string, value: string) => local.set(key, value) },
    shared: (key: string) => structuredClone(store[key] ?? null), setShared: (key: string, value: any) => { store[key] = structuredClone(value); },
  });
  const list = new SpaceList({}, true);
  list.rows({}, false, spaces, { by: "space" });
  expect(store["space.colors"]).toEqual({ s1: "ansi1", "devbox/s7": "ansi1" });
  list.foldSpace("g-1", true, new Set(["g-1"]));
  expect(JSON.parse(local.get("spaces.folded")!)).toEqual(["g-1"]);
  list.foldSpace("g-1", false, new Set(["g-1"]));
  expect(JSON.parse(local.get("spaces.folded")!)).toEqual([]);
});
