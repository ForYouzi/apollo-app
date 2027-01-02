import { test, expect } from "bun:test";
import { readFile } from "node:fs/promises";

const source = (await readFile(new URL("../defaults/mods/agents/main.js", import.meta.url), "utf8"))
  .replace(/^import .*;\n/gm, "").replace("export default class Agents", "class Agents");

function harness(globals: Record<string, unknown>) {
  const data = new Map<string, string>();
  const writes: unknown[] = [];
  const storage = { getItem: (k: string) => data.get(k) ?? null, setItem: (k: string, v: string) => data.set(k, v) };
  const Agents = new Function("View", "localStorage", "props", "run", ...Object.keys(globals), `${source}; return Agents;`)(
    class {}, storage, () => ({}), (...args: unknown[]) => writes.push(args),
    ...Object.values(globals),
  );
  const agents = new Agents();
  agents.init({}, { timer: { every() {} } });
  return { agents, writes };
}

// Lightweight element descriptions: execute conditional builders and retain text,
// without running input callbacks or pretending to exercise native GPUI layout.
function element() {
  const node = { id: "", children: [] as any[] };
  const el: any = new Proxy(node, { get: (_, method) => {
    if (method === "node") return node;
    return (...args: any[]) => {
      if (method === "id") node.id = args[0];
      if (method === "on_click") (node as any).click = args[0];
      if (method === "bg") (node as any).bg = args[0];
      if (method === "ml") (node as any).ml = args[0];
      if (method === "tooltip") (node as any).tip = args[0];
      if (method === "child") node.children.push(args[0]?.node ?? args[0]);
      if (method === "children") node.children.push(...args[0].map((child: any) => child?.node ?? child));
      if (method === "when" && args[0]) args[1](el);
      return el;
    };
  } });
  return el;
}
function textOf(node: any): string {
  return typeof node === "string" ? node : (node?.children ?? []).map(textOf).join(" ");
}

test("a failed agent check keeps cached launchable agents and shows an error instead of missing agents", async () => {
  const menuSource = (await readFile(new URL("../defaults/mods/new-menu/main.js", import.meta.url), "utf8"))
    .replace(/^import .*;\n/gm, "").replace("export default class NewMenu", "class NewMenu");
  const cached = [
    { key: "claude", name: "Claude Code", run: ["claude"], installed: true },
    { key: "codex", name: "Codex", run: ["codex"], installed: false },
  ];
  for (const agents of [[], cached]) {
    const writes: unknown[] = [];
    const globals = {
      View: class {}, spaces: () => [], shared: () => ({ "": agents }), setShared: (...args: unknown[]) => writes.push(args),
      knownAgents: async () => { throw Error("shell failed"); },
      theme: () => ({}), props: () => ({}), keys: () => [], directKey: () => null, window: () => ({ platform: "macos" }), panes: () => [], machines: () => [], machineRecords: () => null, settings: () => ({}),
      div: element, svg: element, image: element, h_flex: element, v_flex: element,
    };
    const NewMenu = new Function(...Object.keys(globals), `${menuSource}; return NewMenu;`)(...Object.values(globals));
    const menu = new NewMenu();
    let task: Promise<void>;
    menu.init({}, { focus_handle: () => ({ focus() {} }), spawn: (run: (cx: unknown) => Promise<void>) => { task = run({ notify() {} }); } });
    await task!;
    const text = textOf(menu.render().node);
    expect(text).toContain("Could not check installed agents");
    expect(text).not.toContain("not installed");
    expect(text).not.toContain("Codex");
    if (agents.length) expect(text).toContain("Claude Code");
    expect(writes).toEqual([]);
  }
});

test("the + menu leaves out the agents turned off in Settings", async () => {
  const menuSource = (await readFile(new URL("../defaults/mods/new-menu/main.js", import.meta.url), "utf8"))
    .replace(/^import .*;\n/gm, "").replace("export default class NewMenu", "class NewMenu");
  const ran: unknown[][] = [];
  let hidden = ["codex"], asked: any, installing = ["codex", "pi"], found: any[] = [{ key: "codex", installed: true }, { key: "pi", installed: false }], machine: string | undefined;
  const globals = {
    View: class {}, spaces: () => [{ id: "s1", active: true, machine }], shared: (key: string) => key === "agents.installing" ? installing : null,
    setShared: (key: string, value: string[]) => { if (key === "agents.installing") installing = value; },
    knownAgents: async (options: unknown) => { asked = options; return found; }, settings: () => ({ hidden_agents: hidden }), run: (...args: unknown[]) => ran.push(args), closeOverlay: () => {},
    theme: () => ({}), props: () => ({}), keys: () => [], directKey: () => null, window: () => ({ platform: "macos" }), panes: () => [], machines: () => [], machineRecords: () => null,
    div: element, svg: element, image: element, h_flex: element, v_flex: element,
  };
  const NewMenu = new Function(...Object.keys(globals), `${menuSource}; return NewMenu;`)(...Object.values(globals));
  const menu = new NewMenu();
  const open = async () => {
    let task: Promise<void>;
    menu.init({}, { focus_handle: () => ({ focus() {} }), spawn: (run: (cx: unknown) => Promise<void>) => { task = run({ notify() {} }); } });
    await task!;
    return asked.fresh;
  };
  // Asks afresh until each installer's agent is there, however long that takes.
  machine = "vps";
  expect(await open()).toBe(false);
  expect(installing).toEqual(["codex", "pi"]);
  machine = undefined;
  expect(await open()).toBe(true);
  expect(installing).toEqual(["pi"]);
  found = [{ key: "pi", installed: true }];
  expect(await open()).toBe(true);
  expect(await open()).toBe(false);
  menu.agents = [["claude", true], ["codex", true], ["pi", false]].map(([key, installed]) => ({ key, name: key, run: [key], installed }));
  const find = (node: any, id: string): any => node?.id === id ? node : (node?.children ?? []).map((child: any) => find(child, id)).find(Boolean);
  const tree = menu.render().node;
  expect(["claude", "codex", "pi"].map(id => Boolean(find(tree, id)))).toEqual([true, false, true]);
  // Agents are chosen in Settings, not from here.
  expect(textOf(tree)).not.toContain("Choose agents");
  hidden = ["claude", "codex", "pi"];
  expect(textOf(menu.render().node)).toContain("Every agent is turned off");
});

for (const sort of ["priority", "grouped"]) test(`${sort}: a row is called as core calls its agent, and follows it`, () => {
  const called = (short: string, given = false) => ({ agent: given ? short : `Project \u00b7 ${short}`, short, given, tab: "Alpha task", workspace: "Project" });
  // Two in one tab, and one that a person named.
  const list = [called("Alpha task"), called("Project #2"), called("App dev", true)].map((names, i) => ({
    address: `t${i}`, pane: `p${i}`, tab: i < 2 ? "shared" : "solo", space: "s1", space_name: "Project",
    program: { name: "Claude", key: "claude", agent: true }, title: "another title", status: "idle", seq: i, names,
  }));
  const { agents } = harness({
    agents: () => list, layout: () => ({ id: "sidebar", size: { px: 268 } }), shared: () => sort,
    settings: () => ({}), theme: () => ({}), setAgentOrder() {},
    div: element, v_flex: element, h_flex: element, svg: element, image: element,
  });
  const rows = () => {
    const result = new Map<string, string>();
    const walk = (node: any) => {
      if (node?.id?.startsWith("ag-t")) result.set(node.id, textOf(node).trim().split(/\s{2,}/)[0]);
      (node?.children ?? []).forEach(walk);
    };
    walk(agents.render({}).node);
    return ["ag-t0", "ag-t1", "ag-t2"].map((id) => result.get(id)!.replace(/\s+|<1m/g, " ").trim());
  };
  // Its space is said once: by the heading above, else before the name.
  const shown = (...names: string[]) => names.map((name) => sort === "priority" ? `Project \u00b7 ${name}` : name);
  expect(rows()).toEqual(shown("Alpha task", "Project #2", "App dev"));
  list[1].names = called("Beta task");
  expect(rows()).toEqual(shown("Alpha task", "Beta task", "App dev"));
});

// The list with t1, those it started (`kept` in panes of their own, `children` without one) and others.
function childRender(sort: string, { width = 268, children = [] as Record<string, unknown>[], pinned = [] as string[], statuses = {} as Record<string, string> } = {}) {
  const program = { name: "Claude", key: "claude", agent: true };
  const row = (address: string, seq: number, more = {}) => ({ address, pane: `p-${address}`, tab: "tab1", space: "s1", space_name: "Project", program, title: `Task ${address}`,
    status: statuses[address] ?? "working", seq, pinned: pinned.includes(address), names: { short: `Task ${address}` }, ...more });
  const list = [row("t1", 1), ...children.map((c, i) => row(c.address as string, i + 3, { pane: "", tab: "", ...c })), row("t3", 2), row("t5", 10)];
  const orders: string[][] = [];
  const { agents, writes } = harness({
    agents: () => list,
    layout: () => ({ id: "sidebar", size: { px: width } }), shared: () => sort, machineLabel: (name: string) => name,
    settings: () => ({}), theme: () => ({}), setAgentOrder: (order: string[]) => orders.push(order),
    div: element, v_flex: element, h_flex: element, svg: element, image: element,
  });
  const clicks = new Map<string, () => void>();
  const texts = new Map<string, string>(), sets = new Map<string, number>(), tips = new Map<string, string>();
  const walk = (node: any) => {
    if (node?.id) { sets.set(node.id, node.ml); tips.set(node.id, node.tip); texts.set(node.id, textOf(node)); if (node.click) clicks.set(node.id, node.click); }
    (node?.children ?? []).forEach(walk);
  };
  walk(agents.render({}).node);
  return { clicks, writes, texts, sets, tips, rows: [...texts.keys()].filter(id => id.startsWith("ag-") && !["ag-sort", "ag-list"].includes(id)).map(id => id.slice(3)), order: orders.at(-1) };
}
const children = [{ address: "t2", names: { short: "tests" }, starter: "t1", depth: 1 }, { address: "devbox/t4", names: { short: "Second Look" }, starter: "t2", depth: 2 }, { address: "t6", names: { short: "deep" }, starter: "devbox/t4", depth: 3 }];

for (const sort of ["priority", "grouped"]) for (const width of [268, 44]) test(`${sort}, ${width}: agents that others started are rows below them`, () => {
  const { rows, order, clicks, writes, texts, sets, tips } = childRender(sort, { width, children });
  expect(rows.slice(rows.indexOf("t1"), rows.indexOf("t1") + 4)).toEqual(["t1", "t2", "devbox/t4", "t6"]);
  expect(rows).toHaveLength(6);
  expect(order).toEqual(rows);
  if (sort === "grouped") expect(rows).toEqual(["t1", "t2", "devbox/t4", "t6", "t3", "t5"]);
  expect(["t2", "devbox/t4", "t6"].map(a => tips.get(`ag-${a}`))).toEqual(["from Task t1", "from tests", "from Second Look"]);
  clicks.get("ag-t2")!();
  clicks.get("ag-t3")!();
  expect(writes).toEqual([["terminal.peek", { terminal: "t2" }], ["pane.focus", { pane: "p-t3" }]]);
  if (width < 160) return;
  expect(["t1", "t2", "devbox/t4", "t6", "t3"].map(a => sets.get(`ag-${a}`))).toEqual([0, 16, 32, 32, 0]); // Two steps at most.
  expect(texts.get("ag-t2")).toContain("tests");
  expect(texts.get("ag-devbox/t4")).toContain("Second Look");
  expect(texts.get("ag-t1")).toContain("Task t1");
});

test("one that another agent started moves with it, and lifts it when it needs you", () => {
  const family = ["t1", "t2", "devbox/t4", "t6"];
  expect(childRender("priority", { children, statuses: { t2: "working", t1: "idle", t5: "done" } }).order).toEqual(["t5", "t3", ...family]);
  expect(childRender("priority", { children, statuses: { t1: "idle", t5: "done" }, pinned: ["t2", "t3"] }).order).toEqual(["t3", "t5", ...family]);
  expect(childRender("priority", { children, statuses: { t1: "idle", t5: "done" }, pinned: ["t1"] }).order).toEqual([...family, "t5", "t3"]);
  const { order, texts } = childRender("priority", { children, statuses: { "devbox/t4": "blocked", t1: "idle", t3: "idle", t5: "done" } });
  expect(order).toEqual([...family, "t5", "t3"]);
  expect(texts.get("sec-4")).toContain("Needs you");
  expect(texts.get("sec-1")).toContain("Idle");
});

for (const sort of ["priority", "grouped"]) test(`${sort}: agents in the background are a group at the end, with their number`, () => {
  const back = [{ address: "t2", background: true, names: { short: "Fix the flaky test" } }, { address: "t7", background: true, names: { short: "tests" }, starter: "t2", depth: 1 }, { address: "t4", background: true, names: { short: "Release" } }];
  const { order, texts, clicks, writes, sets } = childRender(sort, { children: back, statuses: { t2: "blocked" } });
  expect(order!.slice(0, 3).sort()).toEqual(["t1", "t3", "t5"]);
  expect(order!.slice(3)).toEqual(["t2", "t7", "t4"]); // One that it started stays below it.
  expect(["t2", "t7", "t4"].map((a) => sets.get(`ag-${a}`))).toEqual([0, 16, 0]);
  expect(texts.get("background")!.trim().split(/\s+/)).toEqual(["Background", "3"]);
  expect([texts.get("ag-t2"), texts.get("ag-t4")].map((text) => text!.replace(/\s+/g, " "))).toEqual([expect.stringContaining("Project \u00b7 Fix the flaky test"), expect.stringContaining("Project \u00b7 Release")]);
  clicks.get("ag-t2")!();
  expect(writes).toEqual([["terminal.peek", { terminal: "t2" }]]);
});

for (const width of [268, 44]) test(`the focused agent's row is marked as selected ${width < 160 ? "in the rail" : "in the wide list"}`, () => {
  const program = { name: "Claude", key: "claude", agent: true };
  const list = ["t1", "t2"].map((address, i) => ({
    address, pane: `p-${address}`, tab: address, space: "s1", space_name: "Project",
    program, title: address, status: "idle", seq: i, focused: address === "t2", names: { short: address },
  }));
  const { agents } = harness({
    agents: () => list, focused: () => ({ agent: "t2" }),
    layout: () => ({ id: "sidebar", size: { px: width } }), shared: () => "grouped",
    settings: () => ({}), theme: () => ({ selected: "selected", hover: "hover" }), setAgentOrder() {},
    div: element, v_flex: element, h_flex: element, svg: element, image: element,
  });
  const fills = new Map<string, unknown>();
  const walk = (node: any) => {
    if (node?.id?.startsWith("ag-t")) fills.set(node.id, node.bg);
    (node?.children ?? []).forEach(walk);
  };
  walk(agents.render({}).node);
  expect([...fills]).toEqual([["ag-t1", undefined], ["ag-t2", "selected"]]);
});

test("the header of a pane fades with the pane, but not what its agent needs", async () => {
  // What is drawn, each with the opacity it gets from itself and all around it.
  type Drawn = { says: string; at: number; children: Drawn[] };
  const element = (says = ""): any => {
    const node: Drawn = { says, at: 1, children: [] };
    const el: any = new Proxy({}, { get: (_, key: string) => key === "node" ? node : (...args: any[]) => {
      if (key === "opacity") node.at = args[0];
      if (key === "bg") node.says ||= `filled ${args[0]}`;
      if (key === "when" && args[0]) args[1](el);
      if (key === "child" && args[0] != null) node.children.push(typeof args[0] === "object" ? args[0].node : { says: String(args[0]), at: 1, children: [] });
      return el;
    } });
    return el;
  };
  const seen = (node: Drawn, around = 1): [string, number][] =>
    [...(node.says ? [[node.says, +(around * node.at).toFixed(2)] as [string, number]] : []), ...node.children.flatMap((child) => seen(child, around * node.at))];
  const program = { icon: "icons/claude.svg" };
  for (const [mod, mark] of [["sheet-pane", true], ["terminals-pane", false]] as const) {
    const source = (await readFile(new URL(`../defaults/mods/${mod}/main.js`, import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace("export default class", "return class");
    const draw = (pane: object, connected = true) => {
      const all = { pane: "p", terminal: "devbox/t1", tab: "t", names: { short: "Orders API" }, cwd: "/far/api", program, status: "blocked", ...pane };
      const Pane = new Function("View", "agents", "div", "svg", "image", "h_flex", "machineLabel", "machines", "panes", "props", "run", "spaces", "theme", "home", source)(
        class {}, () => [], () => element(), element, element, () => element(), (m: string) => m, () => [{ name: "devbox", connected }], () => [all], () => ({ pane: "p" }), () => {}, () => [{ name: "Shop", tabs: [{ id: "t" }] }], () => ({ blocked: "#ff0000", done: "#00ff00" }), () => "/home/me");
      const view = new Pane();
      view.init?.();
      return new Map(seen(view.render().node));
    };
    for (const veil of [0, 0.3]) {
      const header = draw({ veil });
      // Without the keyboard the active one is as bright: something over the tab can have that.
      for (const text of ["icons/claude.svg", "Orders API", "/far/api", ...(mark ? ["devbox", "Shop"] : [])]) expect([mod, veil, text, header.get(text)]).toEqual([mod, veil, text, 1 - veil]);
      if (mark) expect(header.get("Needs you")).toBe(1);
    }
    if (!mark) continue;
    expect(draw({ veil: 0.3, status: "working" }).get("mods/workspace-chrome/spinner.svg")).toBe(1);
    expect(draw({ veil: 0.3, status: "done" }).get("filled #00ff00")).toBe(1);
    expect(draw({ veil: 0.3 }, false).get("devbox")).toBe(1);
    // It says where what it shows now runs: a helper of devbox in the pane of an agent here, and the other way round.
    for (const [pane, connected, says] of [[{ terminal: "t1", shown: "devbox/t9" }, true, [true, true]], [{ terminal: "t1", shown: "devbox/t9" }, false, [true, false]], [{ shown: "t9" }, true, [false, true]], [{ shown: "t9" }, false, [false, false]]] as const) {
      const header = draw(pane, connected);
      expect([pane, connected, ["devbox", "Needs you"].map((text) => header.has(text))]).toEqual([pane, connected, says as any]);
    }
  }
});

test("a double-click on a pane's header names the agent that is shown there", async () => {
  // Every call answers with the element; what a handler was given is kept by the name of its call.
  const calls: Record<string, any> = {}, icons: string[] = [];
  const element = (): any => new Proxy({}, { get: (_, key: string) => (...args: any[]) => { if (key === "on_mouse_down" || key === "on_click") calls[key] ??= args.at(-1); if (key === "when" && args[0]) args[1](element()); return element(); } });
  const header = (await readFile(new URL("../defaults/mods/sheet-pane/main.js", import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace("export default class", "return class");
  const pane: any = { pane: "p", terminal: "t1", tab: "t", title: "", agent_terminal: "t3" };
  const ran: unknown[] = [];
  const Pane = new Function("View", "agents", "div", "svg", "image", "h_flex", "machineLabel", "machines", "panes", "props", "run", "spaces", "theme", "home", header)(
    class {}, () => [{ address: "t1", starter: null }, { address: "t3", starter: "t1" }], element, (path: string) => { icons.push(path); return element(); }, element, element, (m: string) => m, () => [], () => [pane], () => ({ pane: "p" }), (...args: unknown[]) => ran.push(args), () => [], () => ({}), () => "/home/me");
  const click = (count: number) => { calls.on_mouse_down({ click_count: count }, { stop_propagation() {} }); calls.on_click({}); };
  new Pane().render();
  // With the sign of one that another agent started.
  expect(icons.some((path) => path.includes("corner-down-right"))).toBe(true);
  // The first click keeps the child there, so that the second is for it too.
  click(1);
  expect(ran).toEqual([["pane.focus", { pane: "p", terminal: "t3" }]]);
  click(2);
  expect(ran[1]).toEqual(["agent.rename", { terminal: "t3" }]);
  // A shell: its pane.
  pane.agent_terminal = null;
  delete calls.on_mouse_down; delete calls.on_click;
  icons.length = 0;
  new Pane().render();
  expect(icons).toEqual([]);
  ran.length = 0;
  click(2);
  expect(ran).toEqual([["pane.rename", { pane: "p" }], ["pane.focus", { pane: "p" }]]);
});
