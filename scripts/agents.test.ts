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

test("an unnamed tab's row reads its terminal's title, not the tab number", () => {
  const title = new Function("View", "localStorage", "props", "run", `${source}; return title;`)(class {}, {}, () => ({}), () => {});
  const claude = { program: { name: "claude", key: "claude" }, title: "Apollo session names" };
  expect(title({ name: "3", named: false }, claude)).toBe("Apollo session names");
  expect(title({ name: "claude", named: true, automatic: true }, claude)).toBe("Apollo session names");
  expect(title({ name: "fix login", named: true }, claude)).toBe("fix login");
  expect(title({ name: "3", named: false }, { ...claude, title: "claude" })).toBe("3");
});

test("an empty OSC title published as the terminal address keeps the tab name", () => {
  const title = new Function("View", `${source}; return title;`)(class {});
  for (const address of ["t2", "remote/t2"]) {
    for (const identity of [{ terminal: address }, { address }]) {
      const lead = { ...identity, program: { name: "Claude Code", key: "claude" }, title: address };
      expect(title({ name: "2", named: false }, lead)).toBe("2");
      expect(title({ name: "Claude Code", named: true }, lead)).toBe("Claude Code");
      expect(title({ name: "fix login", named: true }, lead)).toBe("fix login");
      expect(title({ name: "2", named: false }, { ...lead, title: "renamed-task" })).toBe("renamed-task");
    }
  }
});

test("a title that is a folder never replaces the tab's name", () => {
  const title = new Function("View", "localStorage", "props", "run", `${source}; return title;`)(class {}, {}, () => ({}), () => {});
  const claude = { program: { name: "claude", key: "claude" }, title: "Apollo session names" };
  expect(title({ name: "3", named: false }, { ...claude, title: "~/src/api" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "/tmp" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "\u2733 ~/src/api" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "C:\\src\\api" })).toBe("3");
  expect(title({ name: "3", named: false }, { ...claude, title: "\u2733 Apollo session names" })).toBe("Apollo session names");
});

test("tab labels prefer the first agent, then focused terminal, then first terminal", () => {
  const leadPanes = new Function("View", `${source}; return leadPanes;`)(class {});
  const pane = (tab: string, terminal: string, agent = false, focused = false) => ({ tab, terminal, program: { agent }, focused });
  const all = [
    { tab: "agent", focused: true }, // A mod pane has no terminal.
    pane("agent", "shell", false, true), pane("agent", "first-agent", true), pane("agent", "second-agent", true, true),
    pane("focused", "first-shell"), pane("focused", "focused-shell", false, true),
    pane("first", "first"), pane("first", "second"),
  ];
  const leads = leadPanes(all);
  expect([...leads].map(([tab, p]: any) => [tab, p.terminal])).toEqual([
    ["agent", "first-agent"], ["focused", "focused-shell"], ["first", "first"],
  ]);
});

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
      theme: () => ({}), props: () => ({}), keys: () => [], directKey: () => null, window: () => ({ platform: "macos" }), panes: () => [], settings: () => ({}),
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
    theme: () => ({}), props: () => ({}), keys: () => [], directKey: () => null, window: () => ({ platform: "macos" }), panes: () => [],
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

for (const sort of ["priority", "grouped"]) test(`${sort} render reads panes once and refreshes labels on the next render`, () => {
  const list = Array.from({ length: 64 }, (_, i) => ({
    address: `t${i}`, pane: `p${i}`, tab: `tab${i}`, space: "s1", space_name: "Project",
    program: { name: "Claude", key: "claude", agent: true }, title: "Fallback", status: "idle", seq: i,
  }));
  const snapshot = list.map((a, i) => ({ tab: a.tab, terminal: a.address, program: a.program, title: `Task ${i}` }));
  let reads = 0;
  const orders: string[][] = [];
  const { agents } = harness({
    agents: () => list, terminals: () => list.map(a => ({ ...a, state: "live" })),
    panes: () => { reads++; return structuredClone(snapshot); }, focused: () => null,
    spaces: () => [{ tabs: list.map(a => ({ id: a.tab, name: "Claude", named: true, automatic: true })) }],
    layout: () => ({ id: "sidebar", size: { px: 268 } }), shared: () => sort,
    theme: () => ({}), setAgentOrder: (order: string[]) => orders.push(order),
    div: element, v_flex: element, h_flex: element, svg: element, image: element,
  });
  const first = textOf(agents.render({}).node);
  expect(reads).toBe(1);
  for (let i = 0; i < list.length; i++) expect(first).toContain(`Task ${i}`);
  expect(orders[0]).toHaveLength(list.length);
  snapshot[63].title = "Updated task";
  const second = textOf(agents.render({}).node);
  expect(reads).toBe(2);
  expect(second).toContain("Updated task");
  expect(second).not.toContain("Task 63");
  expect(orders[1]).toEqual(orders[0]);
});

for (const sort of ["priority", "grouped"]) for (const named of [false, true]) test(`${sort}: agents sharing a ${named ? "named" : "numbered"} tab keep their own titles`, () => {
  const program = { name: "Claude", key: "claude", agent: true };
  let list = ["Alpha task", "Beta task", "Solo task"].map((title, i) => ({
    address: `t${i}`, pane: `p${i}`, tab: i < 2 ? "shared" : "solo", space: "s1", space_name: "Project",
    program, title, status: "idle", seq: i,
  }));
  const { agents } = harness({
    agents: () => list, terminals: () => list.map(a => ({ ...a, state: "live" })),
    panes: () => list.map(a => ({ ...a, terminal: a.address })), focused: () => null,
    spaces: () => [{ tabs: [{ id: "shared", name: named ? "Named tab" : "1", named }, { id: "solo", name: "Solo tab", named: true }] }],
    layout: () => ({ id: "sidebar", size: { px: 268 } }), shared: () => sort,
    theme: () => ({}), setAgentOrder() {},
    div: element, v_flex: element, h_flex: element, svg: element, image: element,
  });
  const rows = () => {
    const result = new Map<string, string>();
    const walk = (node: any) => {
      if (node?.id?.startsWith("ag-t")) result.set(node.id, textOf(node));
      (node?.children ?? []).forEach(walk);
    };
    walk(agents.render({}).node);
    return result;
  };
  const shared = rows();
  expect(shared.get("ag-t0")).toContain("Alpha task");
  expect(shared.get("ag-t1")).toContain("Beta task");
  expect(shared.get("ag-t1")).not.toContain("Alpha task");
  expect(shared.get("ag-t0")).not.toContain("Named tab");
  expect(shared.get("ag-t2")).toContain("Solo tab");
  expect(shared.get("ag-t2")).not.toContain("Solo task");
  list = list.filter(a => a.address !== "t1");
  expect(rows().get("ag-t0")).toContain(named ? "Named tab" : "Alpha task");
});

// The list with t1, those it started (`kept` in panes of their own, `children` without one) and others.
function childRender(sort: string, { width = 268, children = [] as Record<string, unknown>[], pinned = [] as string[], statuses = {} as Record<string, string> } = {}) {
  const program = { name: "Claude", key: "claude", agent: true };
  const row = (address: string, seq: number, more = {}) => ({ address, pane: `p-${address}`, tab: "tab1", space: "s1", space_name: "Project", program, title: `Task ${address}`,
    status: statuses[address] ?? "working", seq, pinned: pinned.includes(address), pane_name: null, agent_name: null, ...more });
  const list = [row("t1", 1), ...children.map((c, i) => row(c.address as string, i + 3, { pane: "", tab: "", ...c })), row("t3", 2), row("t5", 10)];
  const live = [...list.map(a => ({ address: a.address, state: "live", program, labels: {}, name: a.name, agent_name: a.agent_name })), { address: "t8", parent: "t1", state: "live", name: "server" }];
  const orders: string[][] = [];
  const { agents, writes } = harness({
    agents: () => list, terminals: () => live,
    panes: () => list.filter(a => a.pane).map(a => ({ tab: a.tab, terminal: a.address, program, title: a.title })),
    spaces: () => [{ tabs: [{ id: "tab1", name: "Project", named: true }] }],
    layout: () => ({ id: "sidebar", size: { px: width } }), shared: () => sort, machineLabel: (name: string) => name,
    theme: () => ({}), setAgentOrder: (order: string[]) => orders.push(order),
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
const children = [{ address: "t2", name: "tests", starter: "t1", depth: 1 }, { address: "devbox/t4", name: "review", agent_name: "Second Look", starter: "t2", depth: 2 }, { address: "t6", name: "deep", starter: "devbox/t4", depth: 3 }];

for (const sort of ["priority", "grouped"]) for (const width of [268, 44]) test(`${sort}, ${width}: agents that others started are rows below them, and what is no agent has none`, () => {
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
  const back = [{ address: "t2", background: true, title: "Fix the flaky test" }, { address: "t7", background: true, name: "tests", starter: "t2", depth: 1 }, { address: "t4", background: true, tab_name: "Release" }];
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
    program, title: address, status: "idle", seq: i, focused: address === "t2",
  }));
  const { agents } = harness({
    agents: () => list, terminals: () => list.map(a => ({ ...a, state: "live", labels: {} })),
    panes: () => list.map(a => ({ ...a, terminal: a.address })), focused: () => ({ agent: "t2" }),
    spaces: () => [{ tabs: list.map(a => ({ id: a.tab, name: a.address, named: true })) }],
    layout: () => ({ id: "sidebar", size: { px: width } }), shared: () => "grouped",
    theme: () => ({ selected: "selected", hover: "hover" }), setAgentOrder() {},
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

test("a title that opens with a bracket keeps it; each agent's own prefix still goes", () => {
  const title = new Function("View", "localStorage", "props", "run", `${source}; return title;`)(class {}, {}, () => ({}), () => {});
  const clean = new Function("View", "localStorage", "props", "run", `${source}; return clean;`)(class {}, {}, () => ({}), () => {});
  const claude = { program: { name: "claude", key: "claude" }, title: "" };
  // The reported bug: a Claude Code session renamed "[apollo] config" showed as "apollo] config".
  expect(title({ name: "3", named: false }, { ...claude, title: "[apollo] config" })).toBe("[apollo] config");
  // Titles as each agent writes them (from its source).
  const titles: [string, string][] = [
    ["[apollo] config", "[apollo] config"], // Claude Code: the session name
    ["⠋ [apollo] config | apollo-app", "[apollo] config | apollo-app"], // Codex working
    ["[ ! ] Action Required | [apollo] config | apollo-app", "Action Required | [apollo] config | apollo-app"], // Codex needs you
    ["[ . ] Action Required | [apollo] config | apollo-app", "Action Required | [apollo] config | apollo-app"], // ... its other blink phase
    ["● [ ! ] Action Required | apollo-app", "Action Required | apollo-app"], // ... with the microphone on
    ["✦  [apollo] config (apollo-app)", "[apollo] config (apollo-app)"], // Gemini working
    ["◇  Ready (apollo-app)", "Ready (apollo-app)"], // Gemini idle
    ["OC | [apollo] config", "OC | [apollo] config"], // OpenCode
    ["π - [apollo] config - apollo-app", "π - [apollo] config - apollo-app"], // Pi
    ["⠋ - Thinking - [apollo] config - grok", "Thinking - [apollo] config - grok"], // Grok: the spinner's " - " goes too
  ];
  for (const [raw, shown] of titles) expect(clean(raw)).toBe(shown);
});

test("a title's leading emoji stays, a status glyph before it goes", () => {
  const title = new Function("View", "localStorage", "props", "run", `${source}; return title;`)(class {}, {}, () => ({}), () => {});
  const row = (t: string) => title({ name: "3", named: false }, { program: { name: "claude", key: "claude" }, title: t });
  for (const e of ["🔴", "🟦", "✅", "❌", "⭐", "🚀", "🧠", "⚪", "🇰🇷", "👍🏽", "👨\u200d💻", "❤️", "⚙️", "#️⃣", "✋🏽"]) expect(row(`${e} login`)).toBe(`${e} login`);
  expect(row("\u2733 🟢 login")).toBe("🟢 login");
  expect(row("[ ! ] 🔴 login")).toBe("🔴 login");
  expect(row("\u25cf [ ! ] 🔴 login")).toBe("🔴 login");
  expect(row("\u2733 login")).toBe("login");
  expect(row("\u280b - Thinking")).toBe("Thinking");
  expect(row("✋  Action Required (proj)")).toBe("Action Required (proj)");
  expect(row("⏳  ❤️ deploy")).toBe("❤️ deploy");
  // A folder is still a folder behind its emoji.
  expect(row("🔴 ~/proj")).toBe("3");
  // An emoji is a name a person chose: alone, or beside the program's name, it is the row's name.
  expect(row("🔴")).toBe("🔴");
  expect(row("🔴 claude")).toBe("🔴 claude");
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
  const click = (count: number) => { calls.on_mouse_down({ click_count: count }); calls.on_click({}); };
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
