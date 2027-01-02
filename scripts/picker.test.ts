import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { called } from "./called";

// Exercise the shipped view and its event handlers without a window or a core.
// Size callbacks use physical pixels, while element dimensions use zoomed units.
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
const source = await readFile(new URL("../defaults/mods/picker/main.js", import.meta.url), "utf8");
const element = () => new Element();
const commands: unknown[][] = [];
let testSpaces: any[] = [];
let testPanes: any[] = [];
let testAgents: any[] = [];
let testTerms: any[] = [];
let closed = 0;
let boxIsThere = true;
const values: Record<string, any> = {
  machineLabel: (name: string) => name, machineRecords: () => null, machines: () => [{ name: null, connected: true }, { name: "box", connected: boxIsThere }], View: class {}, div: element, svg: element, v_flex: element, h_flex: element,
  Input: { new: element }, InputState: { new: () => ({ handlers: {} as Record<string, any>, on(name: string, handler: any) { this.handlers[name] = handler; }, focus() {} }) },
  agents: () => called(testAgents), panes: () => called(testPanes), terminals: () => called(testTerms),
  // What the tab bar calls a tab: here its name, unless a test says more.
  spaces: () => testSpaces.map((space) => ({ ...space, tabs: space.tabs.map((tab: any) => ({ title: tab.agent_name ?? tab.name, ...tab })) })),
  theme: () => ({ hover: "hover" }),
  settings: () => ({ zoom: 1.2 }), props: () => ({}), shared: () => ({}),
  setShared() {}, closeOverlay() { closed++; }, openOverlay() {}, run(...args: unknown[]) { commands.push(args); }, apc() {},
};
const Picker = new Function(...Object.keys(values), source.replace(/^import .*;\n/gm, "").replace("export default class Picker", "return class Picker"))(...Object.values(values));
const cx = { notify() {}, stop_propagation() {}, timer: { after() {} }, focus_handle() {}, spawn() {} };
function picker(machines = 12) {
  testSpaces = [];
  testPanes = [];
  testAgents = [];
  testTerms = [];
  closed = 0;
  const view = new Picker();
  view.init({}, cx);
  view.machines = Array.from({ length: machines }, (_, i) => `machine-${i}`);
  return view;
}
function find(root: Element, id: string): Element {
  if (root?.calls?.id?.[0] === id) return root;
  for (const child of root?.nodes ?? []) {
    const found = find(child, id);
    if (found) return found;
  }
  return undefined as any;
}
function measure(view: any, height: number) {
  const list = find(view.render(), "pk-list");
  expect(list).toBeDefined();
  list.calls.on_size_change[0]({ width: 500, height: height * 1.2 }, cx);
}

test("picker reveals keyboard selection in its measured, constrained list", () => {
  for (const [machines, height] of [[12, 144], [0, 48]]) {
    const view = picker(machines);
    measure(view, height);
    let tree = view.render();
    tree.calls.on_key_down[0]({ key: "up" }, cx);
    tree = view.render();
    const selected = find(tree, machines ? `pk-space-machine-${machines - 1}` : "pk-space-here");
    expect(selected.calls.top[0]).toBe(height - 32);
    expect(selected.calls.bottom[0]).toBe(0);
    const list = find(tree, "pk-list");
    expect(list.calls.h[0]).toBeLessThanOrEqual(320);
    list.calls.on_scroll_wheel[0]({ delta: { y: -1000 } }, cx);
    expect(find(view.render(), selected.calls.id[0])).toBeDefined();
    tree.calls.on_key_down[0]({ key: "down" }, cx);
    const first = find(view.render(), "pk-new");
    expect(first.calls.top[0]).toBeGreaterThanOrEqual(0);
    expect(first.calls.bottom[0]).toBeGreaterThanOrEqual(0);
  }
});

test("picker space choices explicitly target this computer or the selected machine", () => {
  const view = picker();
  commands.length = 0;
  view.go({ kind: "space", machine: null });
  view.go({ kind: "space", machine: "cloud" });
  expect(commands).toEqual([
    ["space.new", { machine: "" }],
    ["space.new", { machine: "cloud" }],
  ]);
});

test("picker arrows reach earlier and Enter unfolds without closing or losing selection", () => {
  const view = picker(0);
  testSpaces = [
    { id: "busy", name: "busy", status: "working", tabs: [{ id: "busy-tab", name: "busy tab", active: true }], active: true },
    { id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] },
  ];
  commands.length = 0;
  let tree = view.render();
  expect(view.at).toBe(0);
  tree.calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["hover"]);
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(closed).toBe(0);
  expect(commands).toEqual([]);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["hover"]);
  tree.calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["hover"]);
  tree.calls.on_key_down[0]({ key: "up" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  tree = view.render();
  expect(view.showEarlier).toBe(false);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["hover"]);
  tree.calls.on_key_down[0]({ key: "down" }, cx);
  view.render();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.new"]]);
  expect(closed).toBe(1);
});

test("picker clicking earlier keeps selection on the toggle when rows shift", () => {
  const view = picker(0);
  testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
  view.render();
  view.at = 2;
  find(view.render(), "pk-earlier").calls.on_click[0]({}, cx);
  let tree = view.render();
  expect(view.showEarlier).toBe(true);
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["hover"]);
  expect(closed).toBe(0);
  tree.calls.on_key_down[0]({ key: "down" }, cx);
  tree = view.render();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["hover"]);
});

test("picker search selects the first matching tab", () => {
  for (const busyMatches of [false, true]) {
    const view = picker(0);
    testSpaces = [
      { id: "busy", name: "busy", status: "working", tabs: [{ id: "busy-tab", name: busyMatches ? "match busy" : "busy tab" }] },
      { id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "match quiet" }] },
    ];
    commands.length = 0;
    view.render();
    view.input.value = () => "match";
    view.input.handlers.change({}, cx);
    const tree = view.render();
    const id = busyMatches ? "busy-tab" : "quiet-tab";
    expect(find(tree, `pk-${id}`).calls.bg).toEqual(["hover"]);
    view.input.handlers.submit({}, cx);
    expect(commands).toEqual([["tab.select", { id }]]);
    expect(closed).toBe(1);
  }
});

test("picker hides earlier during search and restores it on whitespace", () => {
  const view = picker(0);
  testSpaces = [{ id: "quiet", name: "quiet", tabs: [{ id: "quiet-tab", name: "quiet tab" }] }];
  let tree = search(view, "quiet tab");
  expect(find(tree, "pk-earlier")).toBeUndefined();
  expect(find(tree, "pk-quiet-tab").calls.bg).toEqual(["hover"]);
  tree = search(view, "   ");
  expect(find(tree, "pk-earlier").calls.bg).toEqual(["hover"]);
  expect(find(tree, "pk-quiet-tab")).toBeUndefined();
});

test("picker preserves small pixel touchpad deltas", () => {
  const view = picker();
  const list = find(view.render(), "pk-list");
  for (const delta of [-1, -3.9, -4]) {
    view.scroll = 0;
    list.calls.on_scroll_wheel[0]({ delta: { y: delta } }, cx);
    expect(view.scroll).toBe(-delta);
  }
});

test("picker heads use the complete emoji in the colored avatar and keep the space label", () => {
  const view = picker(0);
  testSpaces = [
    { id: "gear", name: "⚙️ ops", status: "working", tabs: [{ id: "gear-tab", name: "notes" }] },
    { id: "peace", name: "✌🏻 peace", status: "working", tabs: [{ id: "peace-tab", name: "notes" }] },
    { id: "plain", name: "plain", status: "working", tabs: [{ id: "plain-tab", name: "build" }] },
  ];
  const tree = view.render();
  const head = (text: string, root: Element = tree): Element | undefined => {
    if (root?.nodes?.includes(text as any)) return root;
    for (const child of root?.nodes ?? []) {
      const found = head(text, child);
      if (found) return found;
    }
  };
  const gear = head("⚙️ ops")!;
  expect(gear).toBeDefined();
  expect(gear.nodes[0].nodes).toEqual(["⚙️"]);
  expect(gear.nodes[0].calls.bg).toBeDefined();
  const peace = head("✌🏻 peace")!;
  expect(peace.nodes[0].nodes).toEqual(["✌🏻"]);
  expect(peace.nodes[0].calls.bg).toBeDefined();
  const plain = head("plain")!;
  expect(plain.nodes[0].nodes).toEqual(["P"]);
  expect(plain.nodes[0].calls.bg).toBeDefined();
});

test("picker rows show and match the label the tab bar shows", () => {
  const view = picker(0);
  const claude = { key: "claude", name: "Claude Code", agent: true };
  testSpaces = [{ id: "api", name: "api", status: "working", tabs: [
    { id: "agent-tab", name: "1", named: false, title: "Apollo session names" },
    { id: "shell-tab", name: "2", named: false, title: "zsh" },
    { id: "mine-tab", name: "fix login", named: true },
  ] }];
  testPanes = [
    { pane: "p1", terminal: "t1", tab: "agent-tab", title: "✳ Apollo session names", program: claude },
    { pane: "p2", terminal: "t2", tab: "shell-tab", title: "~/src/api", program: { key: "zsh", name: "zsh" } },
    { pane: "p3", terminal: "t3", tab: "mine-tab", title: "Other task", program: claude },
  ];
  commands.length = 0;
  let tree = view.render();
  expect(find(tree, "pk-agent-tab").nodes[1].nodes).toEqual(["Apollo session names"]);
  expect(find(tree, "pk-shell-tab").nodes[1].nodes).toEqual(["zsh"]);
  expect(find(tree, "pk-mine-tab").nodes[1].nodes).toEqual(["fix login"]);
  view.input.value = () => "session";
  view.input.handlers.change({}, cx);
  tree = view.render();
  expect(find(tree, "pk-agent-tab")).toBeDefined();
  expect(find(tree, "pk-shell-tab")).toBeUndefined();
  expect(find(tree, "pk-mine-tab")).toBeUndefined();
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "agent-tab" }]]);
});

function search(view: any, query: string) {
  view.input.value = () => query;
  view.input.handlers.change({}, cx);
  return view.render();
}

test("picker explains only the words missing from the row, across panes and live descendants", () => {
  const view = picker(0);
  testSpaces = [{ name: "Studio", status: "working", tabs: [{ id: "a", name: "Release", named: true }] }];
  testAgents = [{ tab: "a", address: "t1", program: { name: "Codex" } }];
  testPanes = [
    { tab: "a", terminal: "t1", title: "Cobalt" },
    { tab: "a", terminal: "t2", name: "Falcon builds" },
  ];
  testTerms = [
    { address: "t1", state: "live", name: "Rivet", title: "Quartz" },
    { address: "t2", state: "live" },
    { address: "t3", state: "live", parent: "t2" },
    { address: "t4", state: "live", parent: "t3", name: "Sparrow", title: "Juniper reports" },
    { address: "t5", state: "finished", parent: "t1", title: "gone" },
    { address: "t6", state: "live", parent: "t5", title: "orphan" },
  ];
  // The row of an agent beside the pane in front has that agent's id.
  for (const [name, id] of [["Cobalt", "pk-a-t1"], ["Falcon builds", "pk-a"], ["Rivet", "pk-a-t1"], ["Quartz", "pk-a-t1"], ["Sparrow", "pk-a"], ["Juniper reports", "pk-a"]]) {
    const row = find(search(view, name), id);
    expect(row.nodes[2].nodes).toEqual([name]);
  }
  const visible = find(search(view, "CODEX   release studio"), "pk-a");
  expect(visible.nodes).toHaveLength(3);
  expect(visible.nodes[2].nodes).toEqual(["Codex"]);
  const mixed = find(search(view, "reports STUDIO falcon juniper"), "pk-a");
  expect(mixed.nodes[2].nodes).toEqual(["Juniper reports · Falcon builds"]);
  for (const q of ["gone", "orphan", "falcon missing"]) expect(find(search(view, q), "pk-a")).toBeUndefined();
  commands.length = 0;
  search(view, "sparrow");
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "a" }]]);
  // An agent without a pane, by the name someone gave it: on to that one.
  testAgents.push({ tab: "", pane: "", address: "t4" });
  testTerms[3].agent_name = "Second Look";
  commands.length = 0;
  expect(find(search(view, "second"), "pk-a-t4").nodes[2].nodes).toEqual(["Second Look"]);
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "a" }], ["agent.focus", { terminal: "t4" }]]);
  // What the row says already is the tab.
  commands.length = 0;
  search(view, "release");
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "a" }]]);
});

test("picker finds a tab by its program when the pane has a name", () => {
  const view = picker(0);
  testSpaces = [{ id: "s", name: "Studio", status: "working", tabs: [{ id: "a", name: "1", named: false, title: "Review" }] }];
  testPanes = [{ tab: "a", terminal: "t1", title: "main.rs", name: "Review", program: { name: "Neovim", key: "nvim" } }];
  const row = find(search(view, "neovim"), "pk-a");
  expect([row.nodes[1].nodes, row.nodes[2].nodes]).toEqual([["Review"], ["Neovim"]]);
  // The row says so already: no hint.
  testPanes[0].name = null;
  testSpaces[0].tabs[0].title = "Neovim";
  expect(find(search(view, "neovim"), "pk-a").nodes[1].nodes).toEqual(["Neovim"]);
});

test("picker stops search at another pane even in a cycle and keeps team counts", () => {
  const view = picker(0);
  testSpaces = [{ name: "Studio", status: "working", tabs: [{ id: "a", name: "1", title: "Codex" }, { id: "b", name: "2", title: "zsh" }] }];
  testPanes = [{ tab: "a", terminal: "t1" }, { tab: "b", terminal: "t2" }];
  testAgents = [{ tab: "a", address: "t1", program: { name: "Codex" } }];
  testTerms = [
    { address: "t1", state: "live", parent: "t3" },
    { address: "t2", state: "live", parent: "t1", name: "Rivet" },
    { address: "t3", state: "live", parent: "t2", name: "Falcon" },
  ];
  const initial = view.rows();
  expect(find(search(view, "  \t "), "pk-a").nodes[2].nodes).toEqual(["Codex  +2"]);
  expect(view.rows()).toEqual(initial);
  expect(find(search(view, "1"), "pk-a").nodes[2].nodes).toEqual(["1"]);
  for (const q of ["falcon", "rivet"]) {
    const tree = search(view, q);
    expect(find(tree, "pk-a")).toBeUndefined();
    expect(find(tree, "pk-b")).toBeDefined();
  }
});

test("visible matches beat earlier hidden matches within and across spaces", () => {
  const view = picker(0);
  testSpaces = [
    { name: "Busy", status: "blocked", tabs: [{ id: "a", name: "Build", named: true }, { id: "b", name: "Docs", named: true }] },
    { name: "Quiet", tabs: [{ id: "c", name: "Falcon", named: true }] },
  ];
  testPanes = [{ tab: "a", title: "Falcon" }];
  const tree = search(view, "falcon");
  expect(find(tree, "pk-earlier")).toBeUndefined();
  expect(view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => r.ctx.id)).toEqual(["c", "a"]);
  expect(find(tree, "pk-c").calls.bg).toEqual(["hover"]);
  commands.length = 0;
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "c" }]]);
  testSpaces[0].tabs[1].name = "Falcon docs";
  search(view, "falcon");
  expect(view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => r.ctx.id)).toEqual(["b", "c", "a"]);
});

test("picker reaches every agent, also those in another split, of one name, or named as the tab says", () => {
  const view = picker(0);
  const claude = { key: "claude", name: "Claude Code", agent: true }, codex = { key: "codex", name: "Codex", agent: true };
  testSpaces = [{ id: "s", name: "Studio", status: "working", active: true, tabs: [{ id: "a", name: "Release", named: true, active: true }, { id: "b", name: "Docs", named: true }] }];
  testPanes = [
    { pane: "p1", terminal: "t1", tab: "a", title: "One", program: claude, agent_terminal: "t1", focused: true },
    { pane: "p2", terminal: "t2", tab: "a", title: "Two", program: codex, agent_name: "Fix login", default_name: "Studio #2", agent_terminal: "t2", focused: false },
    { pane: "p3", terminal: "t3", tab: "a", title: "zsh", name: "server", agent_terminal: null, focused: false },
    { pane: "p9", terminal: "t9", tab: "b", title: "Nine", program: claude, agent_name: "Writer", agent_terminal: "t9", focused: false },
  ];
  testAgents = [
    { tab: "a", pane: "p1", address: "t1", program: claude }, { tab: "a", pane: "p2", address: "t2", agent_name: "Fix login", program: codex },
    { tab: "", pane: "", address: "t4", agent_name: "Reviewer", program: claude }, { tab: "", pane: "", address: "t5", agent_name: "Reviewer", program: claude },
    { tab: "", pane: "", address: "t6", agent_name: "Release", program: claude }, { tab: "", pane: "", address: "t7", program: claude },
    { tab: "b", pane: "p9", address: "t9", agent_name: "Writer", program: claude },
  ];
  testTerms = [
    { address: "t1", state: "live", program: claude }, { address: "t2", state: "live", agent_name: "Fix login", program: codex }, { address: "t3", state: "live" },
    { address: "t4", state: "live", parent: "t1", agent_name: "Reviewer", title: "Checks the api", program: claude }, { address: "t5", state: "live", parent: "t1", agent_name: "Reviewer", title: "Checks the docs", program: claude },
    { address: "t6", state: "live", parent: "t4", agent_name: "Release", program: claude }, { address: "t7", state: "live", parent: "t1", title: "t7", names: { short: "Claude Code" }, program: claude },
    { address: "t9", state: "live", agent_name: "Writer", program: claude },
  ];
  const rows = (query: string) => {
    search(view, query);
    return view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => [r.ctx.id, r.hint, r.agent]);
  };
  const enter = (at: number) => {
    commands.length = 0;
    view.at = at;
    view.input.handlers.submit({}, cx);
    return commands.map(([name, args]: any) => [name, args.id ?? args.terminal]);
  };
  // A split that isn't focused: on to it. The one that is there anyway needs no more than its tab.
  expect(rows("fix login")).toEqual([["a", "Fix login", "t2"]]);
  expect(enter(0)).toEqual([["tab.select", "a"], ["agent.focus", "t2"]]);
  expect(rows("writer")).toEqual([["b", "Writer", null]]);
  expect(enter(0)).toEqual([["tab.select", "b"]]);
  // Two of one name: their addresses tell them apart, as in the palette; what else they say, too.
  expect(rows("reviewer")).toEqual([["a", "Reviewer (t4)", "t4"], ["a", "Reviewer (t5)", "t5"]]);
  expect(enter(1)).toEqual([["tab.select", "a"], ["agent.focus", "t5"]]);
  expect(rows("reviewer docs")).toEqual([["a", "Reviewer · Checks the docs", "t5"]]);
  // Named as the row says already: the tab is first, and the agent is there, too.
  expect(rows("release")).toEqual([["a", "", null], ["a", "Release", "t6"]]);
  expect(enter(0)).toEqual([["tab.select", "a"]]);
  rows("release");
  expect(enter(1)).toEqual([["tab.select", "a"], ["agent.focus", "t6"]]);
  // Each row is its own, and nobody's name still finds the tab only.
  search(view, "reviewer");
  const drawn = view.render();
  expect([find(drawn, "pk-a-t4").nodes[2].nodes, find(drawn, "pk-a-t5").nodes[2].nodes]).toEqual([["Reviewer (t4)"], ["Reviewer (t5)"]]);
  // With the sign of one that another agent started, unless it has a pane.
  const parts = () => ["pk-a-t4", "pk-a-t5"].map((id) => find(view.render(), id).nodes.length), before = parts();
  testAgents.find((a: any) => a.address === "t5").starter = "t1";
  expect(parts()).toEqual([before[0], before[1] + 1]);
  expect(rows("server")).toEqual([["a", "server", null]]);
  // One without a name goes by what its card says.
  expect(rows("claude")).toEqual([["a", "", null], ["b", "", null], ["a", "Claude Code", "t7"]]);
  // The row names its program, but the tab opens on another pane.
  expect(rows("codex")).toEqual([["a", "", null], ["a", "Fix login", "t2"]]);
  // By its space's name, the tabs only; by its number there, the agent.
  expect(rows("studio")).toEqual([["a", "", null], ["b", "", null]]);
  expect(rows("studio #2")).toEqual([["a", "Studio #2", "t2"]]);
  // Nothing typed: as it was, a row for each tab.
  search(view, "");
  expect(view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => [r.ctx.id, r.hint, r.agent])).toEqual([["a", "", null], ["b", "", null]]);
});

test("picker has a row for each agent in the background, as no tab leads to it", () => {
  const view = picker(0), claude = { key: "claude", name: "Claude Code", agent: true };
  testSpaces = [{ id: "s", name: "Studio", status: "working", active: true, tabs: [{ id: "a", name: "Release", named: true, active: true }] }];
  testPanes = [{ pane: "p1", terminal: "t1", tab: "a", title: "One", program: claude, agent_terminal: "t1", focused: true }];
  const back = (address: string, more = {}) => ({ address, tab: "", pane: "", tab_name: "", background: true, space_name: "api", status: "blocked", program: claude, title: address, ...more });
  testAgents = [{ tab: "a", pane: "p1", address: "t1", program: claude }, back("t5", { title: "Fix the flaky test" }), back("t6", { agent_name: "Reviewer" }), back("t7", { agent_name: "Reviewer" })];
  testTerms = testAgents.map((a: any) => ({ address: a.address, state: "live", title: a.title, program: claude, agent_name: a.agent_name }));
  const rows = () => view.rows().map((r: any) => r.kind === "head" ? r.label ?? r.w.name : r.kind === "ctx" ? r.name : r.kind === "agent" ? [r.name, r.hint, r.agent] : null).filter(Boolean);
  expect(rows()).toEqual(["Studio", "Release", "Background", ["Fix the flaky test", "api", "t5"], ["Reviewer (t6)", "api", "t6"], ["Reviewer (t7)", "api", "t7"]]);
  search(view, "flaky");
  expect(rows()).toEqual(["Background", ["Fix the flaky test", "api", "t5"]]);
  expect(find(view.render(), "pk-agent-t5").calls.bg).toEqual(["hover"]); // Chosen, as the first tab would be.
  commands.length = 0;
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["agent.focus", { terminal: "t5" }]]);
  // One whose starter closed is in the space of that one, and no tab leads to it either. Those with a pane have their tab.
  testAgents.push(back("t8", { title: "Load test", background: false, starter_closed: true, space_name: "Studio" }), back("t10", { title: "Load test of its own", background: false, starter: "t8", space_name: "Studio" }), { tab: "a", pane: "p2", address: "t9", starter_closed: true, title: "Load test too", program: claude });
  search(view, "load");
  expect(rows()).toEqual(["Background", ["Load test", "Studio", "t8"], ["Load test of its own", "Studio", "t10"]]);
  // A pane can't be moved to one.
  view.move = "p1";
  for (const text of ["", "flaky"]) { search(view, text); expect(view.rows().filter((r: any) => r.kind === "agent" || r.label)).toEqual([]); }
});

test("picker goes to the agent a pane is of, also while it shows a child for now", () => {
  const view = picker(0);
  const claude = { key: "claude", name: "Claude Code", agent: true };
  testSpaces = [{ id: "s", name: "Studio", status: "working", active: true, tabs: [{ id: "a", name: "1", active: true, agent_name: "Reviewer" }] }];
  testAgents = [{ tab: "a", pane: "p1", address: "t1", agent_name: "Lead", program: claude }, { tab: "", pane: "", address: "t2", agent_name: "Reviewer", program: claude }];
  testTerms = [{ address: "t1", state: "live", agent_name: "Lead", program: claude }, { address: "t2", state: "live", parent: "t1", agent_name: "Reviewer", program: claude }];
  const go = (query: string, shown: string, at = 0) => {
    testPanes = [{ pane: "p1", terminal: "t1", tab: "a", title: "One", program: claude, agent_terminal: shown, agent_name: shown === "t1" ? "Lead" : "Reviewer", focused: true }];
    search(view, query);
    commands.length = 0;
    view.at = at;
    view.input.handlers.submit({}, cx);
    return commands;
  };
  // Its child is there: the tab alone would leave it there.
  expect(go("lead", "t2")).toEqual([["tab.select", { id: "a" }], ["agent.focus", { terminal: "t1" }]]);
  expect(go("lead", "t1")).toEqual([["tab.select", { id: "a" }]]);
  // Ctrl+D closes a tab from the tab's row, never from the row of an agent in it.
  for (const [query, closes] of [["studio", [["tab.close", { id: "a" }]]], ["lead", []]] as const) {
    go(query, "t2");
    commands.length = 0;
    view.at = 0;
    view.render().calls.on_key_down[0]({ key: "d", modifiers: { control: true } }, cx);
    expect(commands).toEqual(closes as any);
  }
});

test("Ctrl+D closes the tab that was chosen, wherever its row is by now, and nothing once that is gone", () => {
  const view = picker(0);
  const space = (id: string, status: string) => ({ id, name: id, status, tabs: [{ id: `${id}1`, name: "1" }] });
  testSpaces = [space("a", "working"), space("b", "working"), space("c", "working")];
  const press = (key: string) => view.render().calls.on_key_down[0]({ key, modifiers: { control: key === "d" } }, cx);
  const closes = () => { commands.length = 0; press("d"); return [...commands]; };
  press("down");
  view.render();
  // Another space needs the person, and goes to the top.
  testSpaces = [space("a", "working"), space("b", "working"), space("c", "blocked")];
  expect(closes()).toEqual([["tab.close", { id: "b1" }]]);
  testSpaces.splice(1, 1);
  expect(closes()).toEqual([]);
  commands.length = 0;
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([]);
  press("up");
  view.render();
  expect(closes()).toEqual([["tab.close", { id: "a1" }]]);
});

test("picker looks at each name once per key press, however many agents there are", () => {
  const view = picker(0);
  const count = 400;
  testSpaces = [{ id: "s", name: "Studio", status: "working", tabs: [{ id: "a", name: "1" }] }];
  testPanes = [{ pane: "p1", terminal: "t0", tab: "a", agent_terminal: "t0", focused: true }];
  testTerms = Array.from({ length: count }, (_, i) => ({ address: `t${i}`, state: "live", parent: i ? "t0" : null, name: `Helper ${i % 7}` }));
  testAgents = testTerms.map((t, i) => ({ address: t.address, tab: i ? "" : "a", pane: i ? "" : "p1" }));
  let looks = 0;
  const kept: Record<string, any> = {};
  for (const name of ["filter", "find", "some", "map"] as const) {
    const real = kept[name] = Array.prototype[name] as any;
    (Array.prototype as any)[name] = function (this: any[], fn: any, self: any) { return real.call(this, (...args: any[]) => { looks++; return fn(...args); }, self); };
  }
  try {
    view.filter = "helper";
    expect(view.rows().filter((r: any) => r.kind === "ctx").length).toBeGreaterThan(count - 2);
  } finally {
    Object.assign(Array.prototype, kept);
  }
  expect(looks).toBeLessThan(40 * count);
});

test("picker shows the address of agents that share a name, also on the row of the tab itself", () => {
  const claude = { key: "claude", name: "Claude Code", agent: true };
  // As in `new_things` of the pictures: t1 has a pane, t5 is its child without one; t9 is alone in another tab.
  const rows = (names: { t1?: string; t5?: string; t9?: string }, query: string, tab = {}) => {
    const view = picker(0);
    const term = (address: string, parent: string | null) => ({ address, parent, state: "live", agent_name: (names as any)[address] ?? null, title: "", program: claude });
    testTerms = [term("t1", null), term("t5", "t1"), term("t9", null)];
    testPanes = [["t1", "a", true], ["t9", "b", false]].map(([t, tab, focused]: any) => ({ pane: `p-${t}`, terminal: t, tab, title: "", program: claude, agent_terminal: t, agent_name: (names as any)[t] ?? null, focused }));
    testAgents = [["t1", "a"], ["t5", ""], ["t9", "b"]].map(([address, tab]) => ({ address, tab, pane: tab && `p-${address}`, agent_name: (names as any)[address] ?? null, program: claude }));
    testSpaces = [{ id: "s", name: "storefront", status: "working", active: true, tabs: [
      { id: "a", name: "1", named: false, active: true, title: (tab as any).name ?? names.t1 ?? "Claude Code", ...tab }, { id: "b", name: "2", named: false, title: names.t9 ?? "Claude Code" },
    ] }];
    search(view, query);
    return view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => r.hint ? `${r.name} | ${r.hint}` : r.name);
  };
  expect(rows({ t1: "Cart fix", t5: "Cart fix" }, "cart")).toEqual(["Cart fix (t1)", "Cart fix | Cart fix (t5)"]);
  // In two tabs, too, and where a person named the tab.
  expect(rows({ t1: "Cart fix", t9: "Cart fix" }, "cart")).toEqual(["Cart fix (t1)", "Cart fix (t9)"]);
  expect(rows({ t1: "Cart fix", t5: "Cart fix" }, "cart", { name: "Release", named: true })).toEqual(["Release | Cart fix (t1)", "Release | Cart fix (t5)"]);
  // Other names, only one that matches, no name given, or nothing typed: as before.
  expect(rows({ t1: "Cart fix", t5: "Cart tests" }, "cart")).toEqual(["Cart fix", "Cart fix | Cart tests"]);
  expect(rows({ t1: "Cart fix", t5: "Cart fix" }, "")).toEqual(["Cart fix", "Claude Code"]);
  expect(rows({ t5: "Cart fix" }, "cart")).toEqual(["Claude Code | Cart fix"]);
  expect(rows({}, "claude")).toEqual(["Claude Code", "Claude Code", "Claude Code | Claude Code"]);
});

test("picker lists a tab once for the agent its row already leads to", () => {
  // As in the pictures: another tab is in front, and t1 is alone with a plain pane in tab 1. Every pane has a name.
  const claude = { key: "claude", name: "Claude Code", agent: true }, zsh = { key: "shell", name: "zsh", shell: true };
  const said = "Fix the cart total";
  const setUp = (tab = {}) => {
    const view = picker(0);
    testSpaces = [{ id: "shop", name: "storefront", status: "working", active: true, tabs: [
      { id: "work", name: "1", named: false, automatic: false, title: (tab as any).name ?? said, ...tab }, { id: "notes", name: "notes", named: true, active: true, agent_name: null },
    ] }];
    testPanes = [
      { pane: "p1", terminal: "t1", tab: "work", title: said, name: said, default_name: "storefront #1", program: claude, agent_terminal: "t1", agent_name: null, focused: false },
      { pane: "p2", terminal: "t2", tab: "work", title: "zsh", name: "tests", default_name: "storefront #2", program: zsh, agent_terminal: null, agent_name: null, focused: false },
      { pane: "p3", terminal: "t3", tab: "notes", title: "Write the release notes", name: "notes", default_name: "storefront #3", program: claude, agent_terminal: "t3", agent_name: null, focused: true },
    ];
    testTerms = testPanes.map((p) => ({ address: p.terminal, state: "live", title: p.title, program: p.program, parent: null, agent_name: null }));
    testAgents = [testPanes[0], testPanes[2]].map((p) => ({ address: p.terminal, pane: p.pane, tab: p.tab, title: p.title, pane_name: p.name, agent_name: null, program: p.program }));
    return view;
  };
  const rows = (view: any, query: string) => {
    search(view, query);
    return view.rows().filter((r: any) => r.kind === "ctx" && r.ctx.id === "work").map((r: any) => [r.name, r.hint]);
  };
  for (const query of ["cart", "claude", "fix total", "storefront cart"]) expect([query, rows(setUp(), query)]).toEqual([query, [[said, ""]]]);
  // Also in a tab a person named, and found by what only the pane says.
  expect(rows(setUp({ name: "Release", named: true }), "claude")).toEqual([["Release", ""]]);
  expect(rows(setUp({ name: "Release", named: true }), "cart")).toEqual([["Release", said]]);
  // The one row leads to the agent it names, whichever pane that tab was left on, and still closes the tab.
  const view = setUp();
  search(view, "cart");
  commands.length = 0;
  view.at = 0;
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "work" }], ["agent.focus", { terminal: "t1" }]]);
  commands.length = 0;
  view.render().calls.on_key_down[0]({ key: "d", modifiers: { control: true } }, cx);
  expect(commands).toEqual([["tab.close", { id: "work" }]]);
  // By its space's name it is the tab that is meant.
  search(view, "storefront");
  commands.length = 0;
  view.at = view.rows().filter((r: any) => r.kind !== "head").findIndex((r: any) => r.ctx?.id === "work");
  view.input.handlers.submit({}, cx);
  expect(commands).toEqual([["tab.select", { id: "work" }]]);
});

test("a row of the picker is one agent or one tab, and never becomes another", () => {
  const claude = { key: "claude", name: "Claude Code", agent: true };
  const setUp = () => {
    const view = picker(0);
    const term = (address: string, parent: string | null, title = "") => ({ address, parent, state: "live", agent_name: null, title, program: claude });
    testSpaces = [{ id: "s", name: "storefront", status: "working", active: true, tabs: [{ id: "a", name: "1", named: true, active: true, agent_name: null }] }];
    testPanes = [{ pane: "p1", terminal: "t1", tab: "a", title: "", name: null, program: claude, agent_terminal: "t1", agent_name: null, focused: true }];
    testTerms = [term("t1", null), term("t5", "t1", "Cart fix"), term("t6", "t1", "Cart tests")];
    testAgents = [["t1", "a"], ["t5", ""], ["t6", ""]].map(([address, tab]) => ({ address, tab, pane: tab && "p1", agent_name: null, program: claude }));
    search(view, "cart");
    return view;
  };
  const enter = (view: any) => { commands.length = 0; view.input.handlers.submit({}, cx); return [...commands]; };
  const ctrlD = (view: any) => { commands.length = 0; view.render().calls.on_key_down[0]({ key: "d", modifiers: { control: true } }, cx); return [...commands]; };
  const ids = (view: any) => view.rows().filter((r: any) => r.kind === "ctx").map((r: any) => find(view.render(), `pk-${r.id}`)?.calls.id[0]);
  // It is on the first child, which is the one it goes to.
  let view = setUp();
  view.render();
  expect(new Set(ids(view)).size).toBe(2);
  expect(enter(view)).toEqual([["tab.select", { id: "a" }], ["agent.focus", { terminal: "t5" }]]);
  // That one ends: the other child has a row of its own, and nothing is chosen.
  view = setUp();
  view.render();
  const [first] = ids(view);
  testTerms.splice(1, 1);
  view.render();
  expect(ids(view)).not.toContain(first);
  expect(enter(view)).toEqual([]);
  // The tab matches by now too: the choice is still the child, and Ctrl+D closes no tab.
  view = setUp();
  view.render();
  testSpaces[0].tabs[0].name = "Cart";
  expect(ctrlD(view)).toEqual([]);
  expect(enter(view)).toEqual([["tab.select", { id: "a" }], ["agent.focus", { terminal: "t5" }]]);
});

test("asked where a tab goes, it lists the other tabs, but not of a machine that is away, and says when its space closes", () => {
  const view = picker(1);
  testSpaces = [
    { id: "w1", name: "storefront", active: true, status: "idle", tabs: [{ id: "w1:t1", name: "1", active: true }, { id: "w1:t2", name: "logs", named: true }] },
    { id: "w2", name: "docs", status: "idle", tabs: [{ id: "w2:t1", name: "guide", named: true }] },
    { id: "box/w1", name: "there", machine: "box", status: "idle", tabs: [{ id: "box/w1:t1", name: "1" }] },
  ];
  testPanes = [{ pane: "w1:p1", tab: "w1:t1", terminal: "t1" }, { pane: "w1:p3", tab: "w1:t2", terminal: "t3" }, { pane: "w2:p1", tab: "w2:t1", terminal: "t4" }, { pane: "box/w1:p1", tab: "box/w1:t1", terminal: "box/t1" }];
  view.merge = "w1:t2";
  const said = () => view.rows().filter((r: any) => r.kind !== "head").map((r: any) => [r.kind, r.ctx?.id]);
  expect(said()).toEqual([["ctx", "w1:t1"], ["ctx", "w2:t1"], ["ctx", "box/w1:t1"]]);
  boxIsThere = false;
  expect(said()).toEqual([["ctx", "w1:t1"], ["ctx", "w2:t1"]]);
  commands.length = 0;
  view.go(view.rows().filter((r: any) => r.kind !== "head")[1], cx);
  expect(commands).toEqual([["tab.merge", { id: "w1:t2", to: "w2:t1" }]]);
  const warns = (node: any): boolean => node === "docs closes, its programs run on" || Boolean(node?.nodes?.some(warns) ?? node?.children?.some?.(warns));
  expect(warns(view.render())).toBe(false);
  view.merge = "w2:t1";
  expect(said()).toEqual([["ctx", "w1:t1"], ["ctx", "w1:t2"]]);
  expect(warns(view.render())).toBe(true);
  boxIsThere = true;
  // By where its programs run: with one of a machine that is away in it, it stays on its machine.
  testPanes.push({ pane: "w1:p4", tab: "w1:t2", terminal: "gpu/t1" }, { pane: "w1:p5", tab: "w1:t1", terminal: "box/t2" });
  view.merge = "w1:t1";
  expect(said()).toEqual([["ctx", "w1:t2"], ["ctx", "w2:t1"], ["ctx", "box/w1:t1"]]);
  testSpaces.push({ id: "gpu/w1", name: "models", machine: "gpu", status: "idle", tabs: [{ id: "gpu/w1:t1", name: "1" }] });
  boxIsThere = false;
  expect(said()).toEqual([["ctx", "w1:t2"], ["ctx", "w2:t1"]]);
  view.merge = "w1:t2";
  expect(said()).toEqual([["ctx", "w1:t1"], ["ctx", "w2:t1"], ["ctx", "gpu/w1:t1"]]);
  boxIsThere = true;
});

test("asked what a space joins, it lists those on machines where it has no part, each once", () => {
  const view = picker(1);
  testSpaces = [
    { id: "w1", name: "Shop", group: "g-1", active: true, status: "working", tabs: [] },
    { id: "w2", name: "docs", tabs: [] },
    { id: "box/w1", name: "Shop", group: "g-1", machine: "box", tabs: [] },
    { id: "box/w2", name: "there", machine: "box", tabs: [] },
    { id: "gpu/w1", name: "models", group: "g-2", machine: "gpu", tabs: [] },
    { id: "lab/w1", name: "models", group: "g-2", machine: "lab", tabs: [] },
    { id: "gpu/w2", name: "shop-api", machine: "gpu", tabs: [] },
  ];
  view.join = "w1";
  const said = () => view.rows().map((r: any) => [r.id, r.who]);
  expect(said()).toEqual([["gpu/w1", "gpu · lab"], ["gpu/w2", "gpu"]]);
  view.filter = "api";
  expect(said()).toEqual([["gpu/w2", "gpu"]]);
  commands.length = 0;
  view.go(view.rows()[0], cx);
  expect(commands).toEqual([["space.join", { id: "w1", with: "gpu/w2" }]]);
  view.filter = "nothing like it";
  expect(view.render()).toBeDefined();
  // Only what can be joined now: not with a part on a machine that is away, nor one of those itself.
  view.filter = ""; view.join = "w2";
  expect(said()).toEqual([["box/w2", "box"], ["gpu/w1", "gpu · lab"], ["gpu/w2", "gpu"]]);
  boxIsThere = false;
  expect(said()).toEqual([["gpu/w1", "gpu · lab"], ["gpu/w2", "gpu"]]);
  view.join = "box/w2";
  expect(said()).toEqual([]);
  boxIsThere = true;
});

test("asked where a pane goes, it lists the other tabs, a new tab in each space and a new space", () => {
  const view = picker(1);
  testSpaces = [
    { id: "w1", name: "storefront", active: true, status: "idle", tabs: [{ id: "w1:t1", name: "1", active: true }, { id: "w1:t2", name: "logs", named: true }] },
    { id: "w2", name: "docs", status: "idle", tabs: [{ id: "w2:t1", name: "guide", named: true }] },
    { id: "box/w1", name: "there", machine: "box", status: "idle", tabs: [{ id: "box/w1:t1", name: "1" }] },
  ];
  testPanes = [{ pane: "w1:p1", tab: "w1:t1", terminal: "t1" }, { pane: "w1:p2", tab: "w1:t1", terminal: "t2" }, { pane: "w1:p3", tab: "w1:t2", terminal: "t3" }, { pane: "w2:p1", tab: "w2:t1", terminal: "t4" }];
  view.move = "w1:p2";
  const said = () => view.rows().filter((r: any) => r.kind !== "head").map((r: any) => [r.kind, r.kind === "ctx" ? r.ctx.id : r.w?.id ?? null]);
  expect(said()).toEqual([["ctx", "w1:t2"], ["ctx", "w2:t1"], ["ctx", "box/w1:t1"], ["new", "w1"], ["new", "w2"], ["new", "box/w1"], ["space", null]]);
  boxIsThere = false;
  expect(said()).toEqual([["ctx", "w1:t2"], ["ctx", "w2:t1"], ["new", "w1"], ["new", "w2"], ["space", null]]);
  const to = (at: number) => { commands.length = 0; view.go(view.rows().filter((r: any) => r.kind !== "head")[at], cx); return commands; };
  expect(to(0)).toEqual([["pane.move", { pane: "w1:p2", to: "w1:t2" }]]);
  expect(to(3)).toEqual([["pane.move", { pane: "w1:p2", to: "w2" }]]);
  expect(to(4)).toEqual([["pane.move", { pane: "w1:p2", to: "space" }]]);
  // Two that would read the same say their machine, and only those.
  boxIsThere = true;
  const labels = () => testSpaces.map(({ id }) => find(view.render(), `pk-new-${id}`).nodes.at(-1) as any);
  expect(labels()).toEqual(["new tab in storefront", "new tab in docs", "new tab in there"]);
  Object.assign(testSpaces[0], { group: "g-1" }); Object.assign(testSpaces[2], { group: "g-1", name: "storefront" });
  expect(labels()).toEqual(["new tab in storefront on this computer", "new tab in docs", "new tab in storefront on box"]);
  Object.assign(testSpaces[0], { group: null }); Object.assign(testSpaces[2], { group: null, name: "there" });
  testSpaces[1].name = "storefront";
  expect(labels()).toEqual(["new tab in storefront", "new tab in storefront", "new tab in there"]);
  testSpaces[1].name = "docs";
  boxIsThere = false;
  view.filter = "docs";
  expect(said()).toEqual([["ctx", "w2:t1"], ["new", "w2"], ["space", null]]);
  expect(view.render()).toBeDefined();
  // One of a machine that is away stays where it is, among its own.
  testPanes.push({ pane: "box/w1:p1", tab: "box/w1:t1", terminal: "box/t1" });
  view.filter = ""; view.move = "box/w1:p1";
  expect(said()).toEqual([["new", "box/w1"], ["space", null]]);
  // Seen in a tab here, it goes to the other tabs here, and not on to a third machine.
  testPanes.push({ pane: "w1:p9", tab: "w1:t2", terminal: "box/t9" });
  testSpaces.push({ id: "gpu/w1", name: "models", machine: "gpu", status: "idle", tabs: [{ id: "gpu/w1:t1", name: "1" }] });
  view.move = "w1:p9";
  expect(said()).toEqual([["ctx", "w1:t1"], ["ctx", "w2:t1"], ["new", "w1"], ["new", "w2"]]);
  boxIsThere = true;
  expect(said().filter(([kind]: any) => kind === "ctx").map(([, id]: any) => id)).toEqual(["w1:t1", "w2:t1", "box/w1:t1", "gpu/w1:t1"]);
});
