// The sidebar's boxes of spaces on several machines: where a click and a move go, and what they look up.
import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { called } from "./called";

class Element {
  nodes: any[] = [];
  calls: [string, any[]][] = [];
  constructor() {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) => key in target ? Reflect.get(target, key) : (...args: any[]) => {
        if (key === "child") target.nodes.push(args[0]);
        else if (key === "children") target.nodes.push(...args[0]);
        else if (key === "when") { if (args[0]) args[1](proxy); }
        else target.calls.push([key, args]);
        return proxy;
      },
    });
    return proxy;
  }
}
const all = (root: any): any[] => root?.calls ? [root, ...root.nodes.flatMap(all)] : [];
const element = () => new Element();
const read = async (path: string) => (await readFile(new URL(`../defaults/mods/sheet-side/${path}.js`, import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace(/^export default /gm, "").replace(/^export /gm, "");
const files = (await Promise.all(["agents", "spaces", "groups", "menus", "sidebar", "main"].map(read))).join("\n");

// Shop is on this computer and on devbox, where it stands between two others.
const tab = (id: string) => ({ id, title: id, active: true });
const world = () => [
  { id: "s2", index: 1, name: "Docs", folder: "/docs", active: true, tabs: [tab("t2")] }, { id: "s1", index: 2, name: "Shop", folder: "/shop", group: "g-1", tabs: [tab("t1")] },
  { id: "devbox/a", index: 3, name: "api", folder: "/api", machine: "devbox", tabs: [tab("devbox/a1")] }, { id: "devbox/b", index: 4, name: "Shop", folder: "/shop", machine: "devbox", group: "g-1", tabs: [tab("devbox/b1")] },
  { id: "devbox/c", index: 5, name: "models", folder: "/models", machine: "devbox", tabs: [tab("devbox/c1")] },
] as any[];
function sidebar(by: "space" | "machine", options: { part?: string; px?: number; spaces?: any[]; panes?: any[] } = {}) {
  const ran: unknown[][] = [], opened: any[] = [], state = { spaces: options.spaces ?? world() };
  const globals: Record<string, any> = {
    View: class {}, div: element, svg: element, image: element, h_flex: element, v_flex: element, ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
    localStorage: { getItem: () => null, setItem() {} }, props: () => ({ part: options.part ?? "machines" }), checking: () => true, machineRecords: () => null, machineLabel: (name: string) => name,
    machines: () => [{ name: null, connected: true, layout: "ready" }, { name: "devbox", connected: true, layout: "ready" }], spaces: () => state.spaces, panes: () => options.panes ?? [], agents: () => called([]),
    shared: (key: string) => key === "sidebar.group" ? by : undefined, setShared() {}, settings: () => ({ zoom: 1 }), theme: () => ({ accent: "#00ff00", blocked: "#ff0000", border: "#222222" }), window: () => ({ active: true, visible: true, platform: "linux" }),
    layout: () => ({ children: [{ id: "sidebar", size: { px: options.px ?? 268 } }] }), layoutOptions: () => ({}), updates: () => ({ app: {} }), home: () => "/home/me", directKey: () => null, setAgentOrder() {},
    run: (...command: unknown[]) => { ran.push(command); }, openOverlay: (spec: any) => { opened.push(spec); }, closeOverlay() {}, exec() {}, apc() {}, watchFolder() {},
  };
  const { Side, SidebarMenu } = new Function(...Object.keys(globals), `${files}\nreturn { Side: SheetSide, SidebarMenu };`)(...Object.values(globals));
  const cx: any = { notify() {}, stop_propagation() {}, spawn() {}, focus_handle: () => ({ focus() {} }), timer: { every() {}, after: () => ({ cancel() {} }) } };
  const view = new Side();
  view.init(null, cx);
  const on = (id: string, event: string, button?: string) => {
    const found = all(view.render(cx)).find((el) => el.calls.some(([key, args]: any) => key === "id" && args[0] === id));
    for (const [key, args] of found.calls) if (key === event && (!button || args[0] === button)) args.at(-1)({}, cx);
  };
  const ids = () => all(view.render(cx)).flatMap((el) => el.calls.filter(([key]: any) => key === "id").map(([, args]: any) => args[0]));
  const took = () => ran.splice(0).filter(([name]) => String(name).startsWith("space."));
  return {
    view, state, ids,
    click(id: string) { on(id, "on_mouse_down", "left"); on(id, "on_mouse_up", "left"); on(id, "on_click"); return took(); },
    drag(from: string, to: string) { on(from, "on_mouse_down", "left"); on(to, "on_mouse_move"); on(to, "on_mouse_up", "left"); return took(); },
    menu(id: string) { on(id, "on_mouse_down", "right"); return new SidebarMenu(opened.pop().props, cx).spaceItems().filter((item: any) => item.label.startsWith("Move")).map((item: any) => { item.action(); return [item.label, ...took()[0]]; }); },
  };
}

test("a click on a space as a whole lets the app show the part that was in front last", () => {
  for (const [by, px] of [["space", 268], ["space", 56], ["machine", 268], ["machine", 56]] as const) {
    const side = sidebar(by, { px });
    // By its place among the whole spaces: an id would be that one part.
    expect([by, px, side.click("space-s1")]).toEqual([by, px, [["space.select", { index: 2 }]]]);
    expect([by, px, side.click("space-devbox/c")]).toEqual([by, px, [["space.select", { id: "devbox/c" }]]]);
    // In front with a part already, it stays there, as the app noted that one.
    for (const space of side.state.spaces) space.active = space.id === "devbox/b";
    expect([by, px, side.click("space-s1")]).toEqual([by, px, [["space.select", { index: 2 }]]]);
  }
  // The line of a part is about that one, and so is a card in a list without boxes.
  expect(sidebar("space").click("part-devbox/b")).toEqual([["space.select", { id: "devbox/b" }]]);
  const list = sidebar("machine", { part: "spaces" });
  for (const id of ["s1", "devbox/b"]) expect(list.click(`space-${id}`)).toEqual([["space.select", { id }]]);
});

test("a move passes the next space that a person sees", () => {
  for (const by of ["space", "machine"] as const) {
    const side = sidebar(by);
    expect([by, side.menu("space-devbox/a")]).toEqual([by, [["Move down", "space.move", { id: "devbox/a", index: 5 }]]]);
    expect([by, side.menu("space-devbox/c")]).toEqual([by, [["Move up", "space.move", { id: "devbox/c", index: 3 }]]]);
    // A space stands where its first part does, also with another one in front.
    for (const space of side.state.spaces) space.active = space.id === "devbox/b";
    expect([by, side.menu("space-s1")]).toEqual([by, [["Move up", "space.move", { id: "s1", index: 1 }]]]);
    // One whose programs are all seen in other tabs is not listed, and has its place in the layout.
    side.state.spaces.at(-1).index = 6;
    expect([by, side.menu("space-devbox/a"), side.drag("space-devbox/a", "space-devbox/c")]).toEqual([by, [["Move down", "space.move", { id: "devbox/a", index: 6 }]], [["space.move", { id: "devbox/a", index: 6 }]]]);
  }
  // In a list without boxes each part has a card.
  const list = sidebar("space", { part: "spaces" });
  expect(list.menu("space-devbox/b")).toEqual([["Move up", "space.move", { id: "devbox/b", index: 3 }], ["Move down", "space.move", { id: "devbox/b", index: 5 }]]);
  expect(list.menu("space-devbox/a")).toEqual([["Move down", "space.move", { id: "devbox/a", index: 4 }]]);
});

test("a folded machine keeps nothing from being looked up while the boxes are spaces", () => {
  const key = JSON.stringify(["devbox", "/api"]);
  const due = (by: "space" | "machine", part?: string) => {
    const { view, state } = sidebar(by, { part }), list = view.spaces;
    view.render({ notify() {} });
    list.folded = new Set(["devbox"]);
    list.git = Object.fromEntries(state.spaces.map((s: any) => [JSON.stringify([s.machine ?? null, s.folder]), { repo: s.id }]));
    return list.due(Date.now(), state.spaces, [], []).has(key);
  };
  expect([due("space"), due("machine"), due("space", "spaces")]).toEqual([true, false, false]);
});

test("the machine in front is that of what a pane shows now", () => {
  const front = (pane: object) => { const { view, state } = sidebar("machine", { panes: [{ pane: "p1", tab: "t2", terminal: "t1", focused: true, ...pane }] }); return view.machineInFront(state.spaces); };
  expect([front({}), front({ shown: null }), front({ shown: "devbox/t9" }), front({ terminal: "devbox/t1", shown: "t9" })]).toEqual([null, null, "devbox", null]);
});
