import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";

async function load(mod: string, file: string, name: string, bindings = {}) {
  const url = new URL("../defaults/mods/" + mod + "/" + file, import.meta.url);
  const source = (await readFile(url, "utf8")).replace(/^import .*;\n/gm, "").replace(/^export (default )?/gm, "");
  return new Function(...Object.keys(bindings), source + "\nreturn " + name)(...Object.values(bindings));
}

test("sheet tabs and agent rows keep pane names until cleared or the tab is named", async () => {
  const label = await load("sheet-tabs", "main.js", "label", { View: class {} });
  const tab = { id: "tab", name: "1", named: false };
  const pane = { tab: tab.id, terminal: "t1", program: { name: "Pi", agent: true }, title: "Live title", name: "123" };
  const labelsFor = await load("sheet-side", "agents.js", "labelsFor", {
    panes: () => [pane], spaces: () => [{ tabs: [tab] }],
  });
  const agent = { tab: tab.id, address: "t1", pane_name: "123", title: pane.title };
  const labels = () => [label(tab, pane), labelsFor([agent]).get("t1").detail];
  expect(labels()).toEqual(["123", "123"]);
  tab.named = true;
  tab.name = "Release";
  expect(labels()).toEqual(["Release", "Release"]);
  const rows = labelsFor([agent, { ...agent, address: "t2", pane_name: "Other" }]);
  expect([rows.get("t1").detail, rows.get("t2").detail]).toEqual(["123", "Other"]);
  tab.name = "Pi";
  expect(labels()).toEqual(["123", "123"]);
  pane.name = agent.pane_name = "";
  expect(labels()).toEqual(["Live title", "Live title"]);
});

test("the last-tab command goes to the last tab of the space in front", async () => {
  const ran: unknown[] = [], names = ["other", "last"];
  const Tabs = await load("sheet-tabs", "main.js", "Tabs", {
    View: class {}, checking: () => false, props: () => null, ScrollHandle: { new: () => ({}) }, window: () => ({ platform: "macos" }),
    localStorage: { getItem: () => null, setItem() {} },
    spaces: () => [{ tabs: [{ id: "x" }] }, { active: true, tabs: [{ id: "a" }, { id: "b" }] }],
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
  const tasks: Promise<void>[] = [];
  const labels: string[][] = [];
  const actions: unknown[] = [];
  const after = new Map<number, ((context: unknown) => void)[]>();
  const delay = Promise.withResolvers<void>();
  const globals = {
    View: class {}, checking: () => false, props: () => null, ScrollHandle: { new: () => ({}) }, window: () => null,
    localStorage: {
      getItem: (key: string) => data.get(key),
      setItem: (key: string, value: string) => data.set(key, value),
    },
    run: (...args: unknown[]) => actions.push(args),
    hc: async (args: string[]) => { labels.push(args); await delay.promise; return { code: 0 }; },
    ...more,
  };
  const cx = {
    notify() {},
    spawn(fn: (context: unknown) => Promise<void>) { tasks.push(fn(cx)); },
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
    data, labels, actions, cx, release: delay.resolve,
    agents: () => new AgentList(cx, true),
    tabs() { const view = new Tabs(); view.init(null, { ...cx, spawn() {} }); return view; },
    expire(ms: number) { const callbacks = after.get(ms) ?? []; after.delete(ms); for (const call of callbacks) call(cx); },
    async settled() { await Promise.all(tasks.splice(0)); },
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

test("expiring optimistic feedback cannot drop an unpin queued behind a slow pin", async () => {
  const h = await harness();
  const list = h.agents();
  const agent = { address: "cloud/t1", pinned: false };
  list.togglePin(agent, h.cx);
  list.togglePin(agent, h.cx);
  h.expire(4000);
  expect(h.labels).toEqual([["label", "cloud/t1", "herdr.pinned=1"]]);
  h.release();
  await h.settled();
  expect(h.labels).toEqual([["label", "cloud/t1", "herdr.pinned=1"], ["label", "cloud/t1", "herdr.pinned="]]);
});

test("a click after feedback expires follows the pin state shown by the row", async () => {
  const h = await harness();
  const list = h.agents();
  const agent = { address: "cloud/t1", pinned: true };
  list.togglePin(agent, h.cx);
  h.expire(4000);
  list.togglePin(agent, h.cx);
  h.release();
  await h.settled();
  expect(h.labels).toEqual([["label", "cloud/t1", "herdr.pinned="], ["label", "cloud/t1", "herdr.pinned="]]);
});

test("the sidebar folds to icons, comes back to its width, and takes over an older fold", async () => {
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
    const names = ["isFolded", "toggleSidebar", "adoptOldFold", "snapped", "buttonLabel"];
    const mod = new Function(...Object.keys(globals), `${source.replace(/^import .*;\n/gm, "").replace(/^export /gm, "")}; return { ${names} };`)(...Object.values(globals));
    return { ...mod, sidebar, store };
  };
  const side = open(339);
  expect([side.isFolded(), side.buttonLabel(false)]).toEqual([false, "Fold sidebar"]);
  side.toggleSidebar();
  expect([side.sidebar.size.px, side.isFolded(), side.buttonLabel(false)]).toEqual([56, true, "Unfold sidebar"]);
  side.toggleSidebar();
  expect(side.sidebar.size.px).toBe(339);
  // Folded to 44 or 76 pixels, or with its width kept (0.2.1).
  const width = '["sidebar.width","main"]', flag = '["sidebar.folded","main"]';
  for (const [px, saved, back] of [[44, { [width]: 300 }, 300], [76, { "sidebar.width": 262 }, 262], [44, {}, 268], [339, { [flag]: true }, 339]] as const) {
    const old = open(px, saved);
    old.adoptOldFold(old.sidebar);
    expect([old.sidebar.size.px, old.store[flag] ?? null]).toEqual([56, null]);
    old.toggleSidebar();
    expect(old.sidebar.size.px).toBe(back);
  }
  const wide = open(268);
  wide.adoptOldFold(wide.sidebar);
  expect(wide.sidebar.size.px).toBe(268);
  // Folded from a width that is neither view, it does not come back there.
  const between = open(80, { [width]: 339 });
  between.toggleSidebar(); between.toggleSidebar();
  expect([between.sidebar.size.px, between.store[width]]).toEqual([339, 339]);
  expect([56, 57, 87, 88, 119, 120, 339].map(wide.snapped)).toEqual([null, 120, 120, 120, 120, null, null]);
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
  // Left alone: a line that can be dragged, a size in pixels or from an option, no agents, and `herdr-app check`.
  for (const change of [
    (lists: any) => { delete lists.resizable; }, (lists: any) => { lists.children[0].size = { px: 200 }; }, (lists: any) => { lists.children[1].hidden = true; },
    ...[{ weight: 5 }, null].map((size) => (_lists: any, root: any) => { root.options = { big: { set: { on: { spaces: { size } } } } }; }),
  ]) expect((await settle(500, 3 * 46, change)).ran).toEqual([]);
  expect((await settle(500, 3 * 46, () => {}, true)).ran).toEqual([]);
});

test("the sidebar shows boxes while another machine is known, and only then", async () => {
  let known: any[] = [], active: string | undefined = "sidebar-lists", checked = false;
  const ran: any[] = [], page = () => ({ id: "sidebar-body", type: "stack", active, children: [{ id: "sidebar-lists" }, { id: "sidebar-machines" }] });
  const sidebar = async (part: string, root: () => any, spaces?: any) => {
    const side = new (await load("sheet-side", "main.js", "SheetSide", {
      View: class {}, checking: () => checked, machines: () => [{ name: null, layout: "ready" }, ...known], findNode: () => root(),
      run: (name: string, args: any) => { ran.push([name, args.stack, args.child]); active = args.child; },
    }))();
    return Object.assign(side, { part, spaces });
  };
  const list = { machinesLoaded: false, machines: [] as any[], reconnecting: {} as any };
  const top = await sidebar("top", page);
  let boxes = await sidebar("machines", page, list);
  // The top is always drawn, the boxes while they are shown.
  const show = () => { ran.length = 0; for (let i = 0; i < 3; i++) { top.showPage({}); if (active === "sidebar-machines") boxes.showPage({}); } return ran.map(call => call[2]); };
  expect(show()).toEqual([]); // Only this computer: as it was.
  known = [{ name: "devbox", layout: "unavailable" }];
  expect(show()).toEqual(["sidebar-machines"]);
  // Opened again: the window does not know its machines yet, and the boxes stay rather than flash away.
  known = [];
  boxes = await sidebar("machines", page, list);
  expect(show()).toEqual([]);
  // Taken out to be connected again, and that failed: its box still has Connect.
  Object.assign(list, { machinesLoaded: true, reconnecting: { devbox: { error: "refused" } } });
  expect(show()).toEqual([]);
  list.reconnecting = {};
  expect(show()).toEqual(["sidebar-lists"]);
  // The last one is removed: back at once, whatever hc's last list still says.
  known = [{ name: "devbox", layout: "ready" }];
  expect(show()).toEqual(["sidebar-machines"]);
  list.machines = [{ name: "devbox" }];
  known = [];
  expect(show()).toEqual(["sidebar-lists"]);
  known = [{ name: "devbox", layout: "ready" }];
  checked = true;
  expect(show()).toEqual([]); // `herdr-app check` changes nothing.
  // A layout of the person's own, without the two pages, stays as it is.
  checked = false;
  (await sidebar("top", () => null)).showPage({});
  expect(ran).toEqual([]);
});

test("both pages of the sidebar work on one record of the machines to connect again", async () => {
  const old = '{"devbox":{"error":"refused","busy":true},"lab":{"error":"refused","removed":true}}', store: Record<string, any> = {};
  let host: any[] = [{ name: null, connected: true }], live = "lists", listed = true, answer: ((r: any) => void) | null = null;
  const asked: string[] = [], local = new Map([["machines.reconnecting", old], ["machines.folded", '["lab"]']]);
  const page = async (name: string) => {
    const timers: any[] = [], tasks: any[] = [], SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
      spaces: () => [], panes: () => [], window: () => ({ visible: true }), checking: () => false, machines: () => host,
      hc: (args: string[]) => {
        // hc's list, from when devbox was still there and rebuilt.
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
  expect([lists.names(), boxes.names()]).toEqual([["devbox", "lab"], ["devbox", "lab"]]); // From before the update.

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
  expect([boxes.names(), lists.names()]).toEqual([["devbox"], ["devbox"]]);

  // Connect, clicked just as it came back by itself, takes nothing out.
  host = [...host, { name: "devbox", connected: true }];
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
  store["sidebar.reconnecting"] = { devbox: { machine: {}, removed: true, busy: Date.now() - 121000 } };
  lists.connect("devbox");
  expect(asked.length).toBe(3);
  await reply({ code: 0, stdout: "{}" });
  await lists.done();
});

test("a helper's fold and an agent's time are one thing on both pages of the sidebar", async () => {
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

test("a fold on another machine waits for that machine to load", async () => {
  const h = await harness({ agents: () => [{ address: "t1", status: "idle" }] });
  h.data.set("helpers.folded", '{"devbox/t1":true,"t7":true}');
  h.data.set("agents.changed", '{"devbox/t1":{"at":1,"status":"idle"}}');
  h.agents().track([{ address: "t1", status: "idle" }], 5);
  expect(JSON.parse(h.data.get("helpers.folded")!)).toEqual({ "devbox/t1": true });
});

test("a spaces list that is not shown looks nothing up, and catches up when it is", async () => {
  let live = true;
  const timers: any[] = [], looked: string[][] = [], change: (() => void)[] = [];
  const SpaceList = await load("sheet-side", "spaces.js", "SpaceList", {
    spaces: () => [{ id: "s1", name: "a", folder: "/r", machine: null, tabs: [] }], panes: () => [], machines: () => [{ name: null, layout: "ready" }],
    window: () => ({ visible: true, active: true }), checking: () => false, localStorage: { getItem: () => null, setItem() {} },
    shared: () => null, setShared() {}, hc: async () => ({ code: 0, stdout: '{"machines":[]}' }), exec: async () => ({ code: 0, stdout: "/r\n", stderr: "" }),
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
  const agent = (n: number, focused: boolean) => ({ address: `t${n}`, pane: `p${n}`, tab: `b${n}`, space: `s${n}`, space_name: `S${n}`, status: "working", focused, program: { name: "Claude", icon: "x.svg", agent: true }, seq: n, title: "Fix it" });
  const h = await harness({
    agents: () => [agent(1, true), agent(2, false)], terminals: () => [{ address: "t1", state: "live" }, { address: "t2", state: "live" }],
    panes: () => [], spaces: () => [], shared: (key: string) => key === "space.colors" ? { s1: "#111111", s2: "#222222" } : null, setAgentOrder() {}, layoutOptions: () => ({}), focused: () => null,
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
  let agents: any[] = [], machines: any[] = [];
  const items = await load("menu", "main.js", "items", {
    View: class {}, agents: () => agents, machines: () => machines, panes: () => [], terminals: () => [{ address: "t1" }, { address: "t2", parent: "t1" }],
    spaces: () => [{ tabs: [{ id: "b1", named: true }, { id: "b2" }] }],
  });
  const menu = (tab: string, target: any) => items({ tab, target }).map(([label, command]: string[]) => `${label}: ${command}`);
  const agent = { address: "t1", pane: "p1", tab: "b1", status: "idle", pinned: false };
  agents = [agent];
  expect(menu("agent", { terminal: "t1" })).toEqual(["Rename: agent.rename", "Use its own title: agent.rename", "Pin to the top: terminal.pin", "Split right: pane.split", "Split down: pane.split", "Close: pane.close"]);
  agents = [{ ...agent, tab: "b2", status: "working", pinned: true }];
  expect(menu("agent", { terminal: "t1" })).toEqual(["Rename: agent.rename", "Unpin: terminal.pin", "Interrupt: agent.interrupt", "Split right: pane.split", "Split down: pane.split", "Close: pane.close"]);
  expect(menu("agent", { terminal: "gone" })).toEqual([]);
  expect(menu("helper", { terminal: "t2" })).toEqual(["Peek: terminal.peek", "Keep as a tab: terminal.keep", "Interrupt: agent.interrupt", "End: terminal.kill"]);
  machines = [{ name: null, connected: true }, { name: "devbox", connected: true, off: false }];
  expect(menu("machine", { machine: "devbox" })).toEqual(["New space there: space.new", "Rename: machine.rename", "Update herdr-core: machine.update", "Disconnect: machine.disconnect", "Remove: machine.remove"]);
  machines[1] = { name: "devbox", connected: false, off: false };
  expect(menu("machine", { machine: "devbox" })).toEqual(["Connect: machine.connect", "Rename: machine.rename", "Update herdr-core: machine.update", "Disconnect: machine.disconnect", "Remove: machine.remove"]);
  machines[1] = { name: "devbox", connected: false, off: true };
  expect(menu("machine", { machine: "devbox" })).toEqual(["Connect: machine.connect", "Rename: machine.rename", "Remove: machine.remove"]);
  expect(menu("machine", { machine: null })).toEqual(["New space: space.new", "Add a machine: machine.add"]);
});

test("a right-click on an agent's card, its tile and a helper opens their menu, and a helper goes by the name it was given", async () => {
  let handlers: Record<string, any> = {}, texts: string[] = [];
  const el: any = new Proxy({}, { get: (_, key) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => {
    if (key === "on_mouse_down") handlers[args[0]] = [...(handlers[args[0]] ?? []), args[1]];
    if (key === "child" && typeof args[0] === "string") texts.push(args[0]);
    return el;
  } });
  const agent = { address: "t1", pane: "p1", tab: "b1", space: "s1", space_name: "Shop", status: "working", program: { name: "Claude", icon: "x.svg", agent: true }, seq: 1, title: "Fix it" };
  const opened: any[] = [];
  const h = await harness({
    agents: () => [agent], terminals: () => [{ address: "t1", state: "live" }, { address: "t2", parent: "t1", state: "live", name: "tests", program: {} }],
    panes: () => [{ terminal: "t2", tab: "b2", name: "Unit Tests" }], spaces: () => [], shared: () => null, setAgentOrder() {}, layoutOptions: () => ({}), focused: () => null, markFill: () => "#fff",
    openOverlay: (spec: any) => opened.push(spec), div: () => el, h_flex: () => el, v_flex: () => el, svg: () => el, image: () => el,
  });
  for (const [folded, want] of [[false, [["agent", "t1"], ["helper", "t2"]]], [true, [["agent", "t1"]]]] as const) {
    [handlers, texts, opened.length] = [{}, [], 0];
    h.agents().rows({ blocked: "#f00", chrome: "#000", raised: "#333333", accent: "#fabd2f" }, folded);
    for (const open of handlers.right) open();
    expect(opened.map((o) => [o.mod, o.props.tab, o.props.target.terminal])).toEqual(want.map(([tab, terminal]) => ["menu", tab, terminal]));
    if (!folded) expect(texts).toContain("Unit Tests");
  }
});

test("folded, an agent's tile shows a helper that needs you", async () => {
  const badges: string[] = [];
  const el: any = new Proxy({}, { get: (_, key) => key === "when" ? (yes: boolean, build: any) => { if (yes) build(el); return el; } : (...args: any[]) => { if (key === "tooltip") badges.push(args[0]); return el; } });
  const agent = { address: "t1", pane: "p1", tab: "b1", space: "s1", space_name: "Shop", status: "idle", program: { name: "Claude", icon: "x.svg", agent: true }, seq: 1, title: "Fix it" };
  const h = await harness({
    agents: () => [agent], terminals: () => [{ address: "t1", state: "live" }, { address: "t2", parent: "t1", state: "live", status: "blocked", program: {} }],
    panes: () => [], spaces: () => [], shared: () => null, setAgentOrder() {}, layoutOptions: () => ({}), focused: () => null, markFill: () => "#fff", div: () => el, h_flex: () => el, v_flex: () => el, svg: () => el, image: () => el,
  });
  h.agents().rows({ blocked: "#f00", chrome: "#000" }, true);
  expect(badges).toEqual([expect.stringContaining("Needs you")]);
});
