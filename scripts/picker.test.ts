import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";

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
const values: Record<string, any> = {
  machineLabel: (name: string) => name, View: class {}, div: element, svg: element, v_flex: element, h_flex: element,
  Input: { new: element }, InputState: { new: () => ({ handlers: {} as Record<string, any>, on(name: string, handler: any) { this.handlers[name] = handler; }, focus() {} }) },
  agents: () => testAgents, panes: () => testPanes, spaces: () => testSpaces, terminals: () => testTerms, theme: () => ({ hover: "hover" }),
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
    { id: "agent-tab", name: "1", named: false },
    { id: "shell-tab", name: "2", named: false },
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
  for (const name of ["Cobalt", "Falcon builds", "Rivet", "Quartz", "Sparrow", "Juniper reports"]) {
    const row = find(search(view, name), "pk-a");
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
  expect(find(search(view, "second"), "pk-a").nodes[2].nodes).toEqual(["Second Look"]);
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
  testSpaces = [{ id: "s", name: "Studio", status: "working", tabs: [{ id: "a", name: "1", named: false }] }];
  testPanes = [{ tab: "a", terminal: "t1", title: "main.rs", name: "Review", program: { name: "Neovim", key: "nvim" } }];
  const row = find(search(view, "neovim"), "pk-a");
  expect([row.nodes[1].nodes, row.nodes[2].nodes]).toEqual([["Review"], ["Neovim"]]);
  // The row says so already: no hint.
  testPanes[0].name = null;
  expect(find(search(view, "neovim"), "pk-a").nodes[1].nodes).toEqual(["Neovim"]);
});

test("picker stops search at another pane even in a cycle and keeps team counts", () => {
  const view = picker(0);
  testSpaces = [{ name: "Studio", status: "working", tabs: [{ id: "a", name: "1" }, { id: "b", name: "2" }] }];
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
    { pane: "p1", terminal: "t1", tab: "a", title: "One", program: claude, focused: true },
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
    { address: "t6", state: "live", parent: "t4", agent_name: "Release", program: claude }, { address: "t7", state: "live", parent: "t1", title: "t7", program: claude },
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
  expect([find(drawn, "pk-a").nodes[2].nodes, find(drawn, "pk-a-t5").nodes[2].nodes]).toEqual([["Reviewer (t4)"], ["Reviewer (t5)"]]);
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
