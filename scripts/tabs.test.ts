import { afterAll, beforeEach, expect, setSystemTime, test } from "bun:test";
import { readFile } from "node:fs/promises";

// Exercise the shipped tab bars without a window or a core.
type Handler = (event: unknown) => void;
class Element {
  nodes: Element[] = [];
  calls: Record<string, unknown[]> = {};
  all: [string, unknown[]][] = []; // `calls` has only the last of each.
  findById(id: string): Element | undefined {
    if (this.calls.id?.[0] === id) return this;
    for (const child of this.nodes) {
      const found = child?.findById?.(id);
      if (found) return found;
    }
  }
  constructor() {
    const proxy: Element = new Proxy(this, {
      get: (target, key: string) => key in target ? Reflect.get(target, key) : (...args: unknown[]) => {
        if (key === "child") target.nodes.push(args[0] as Element);
        else if (key === "children") target.nodes.push(...(args[0] as Element[]));
        else if (key === "when") { if (args[0]) (args[1] as (el: Element) => void)(proxy); }
        else { target.calls[key] = args; target.all.push([key, args]); }
        return proxy;
      },
    });
    return proxy;
  }
}
const source = await readFile(new URL("../defaults/mods/tabs/main.js", import.meta.url), "utf8");
const element = () => new Element();
const commands: string[] = [];
const store: Record<string, string> = {};
const values: Record<string, unknown> = {
  View: class {}, div: element, svg: element, image: element, h_flex: element,
  ScrollHandle: { new: () => ({ scroll_to_item() {} }) },
  spaces: () => [{ id: "s1", active: true, tabs: [{ id: "t1", name: "a" }, { id: "t2", name: "b", active: true }, { id: "t3", name: "c" }] }],
  panes: () => [], machines: () => [], machineRecords: () => null, machineLabel: (name: string) => name, run(command: string) { commands.push(command); }, openOverlay() {}, theme: () => ({}),
  window: () => null, shared: () => null, layout: () => null, settings: () => ({ zoom: 1 }),
  localStorage: { getItem: (key: string) => store[key] ?? null, setItem(key: string, value: string) { store[key] = value; } },
};
const Tabs = new Function(...Object.keys(values), source.replace(/^import .*;\n/gm, "").replace("export default class Tabs", "return class Tabs"))(...Object.values(values));

let now = 1_000_000;
function wheel() {
  const view = new Tabs();
  view.init();
  // The mod is plain JS: its handler's shape is the documented ScrollWheelEvent listener.
  const handler = (view.render() as Element).calls.on_scroll_wheel[0] as Handler;
  return (y: number, touch_phase = "moved", lines?: number, ms = 8) => {
    now += ms;
    setSystemTime(new Date(now));
    handler({ delta: { x: 0, y }, delta_lines: lines === undefined ? undefined : { x: 0, y: lines }, touch_phase });
  };
}
beforeEach(() => { commands.length = 0; });
// Bun runs every test file in one process: give the later ones the real clock.
afterAll(() => setSystemTime());

test("a press on a tab can become a drag, and resting on another tab brings that one to the front", () => {
  const ran: unknown[] = [];
  const Bar = new Function(...Object.keys(values), source.replace(/^import .*;\n/gm, "").replace("export default class Tabs", "return class Tabs"))(
    ...Object.values({ ...values, run: (...command: unknown[]) => { ran.push(command); } }));
  const view = new Bar();
  view.init();
  const waits: (() => void)[] = [];
  const cx = { stop_propagation() {}, timer: { after: (_ms: number, then: () => void) => { const at = waits.push(then) - 1; return { cancel() { waits[at] = () => {}; } }; } } };
  const tab = (id: string) => (view.render() as Element).findById(`tab-${id}`)!;
  const hover = (id: string, on: boolean) => (tab(id).calls.on_hover[0] as any)(on, cx);
  // Without a tab in the hand nothing comes to the front.
  hover("t1", true);
  expect(waits).toEqual([]);
  (tab("t1").all.find(([key, args]) => key === "on_mouse_down" && args[0] === "left")![1][1] as any)({ click_count: 1 }, cx);
  expect(ran.splice(0)).toEqual([["tab.drag", { id: "t1" }]]);
  hover("t1", true);
  expect(waits).toEqual([]);
  // Only the one it stays on.
  hover("t3", true); hover("t3", false); hover("t2", true);
  for (const then of waits) then();
  expect(ran.splice(0)).toEqual([["tab.drag", { id: "t1", to: "t2" }]]);
  // Let go before it waited long enough: what comes next is not about that tab.
  waits.length = 0;
  hover("t3", true);
  (view.render().calls.on_window_mouse_move[0] as any)({ pressed_button: null });
  (tab("t1").all.find(([key, args]) => key === "on_mouse_down" && args[0] === "left")![1][1] as any)({ click_count: 1 }, cx);
  for (const then of waits) then();
  expect(ran.splice(0)).toEqual([["tab.drag", { id: "t1" }]]);
  waits.length = 0;
  // A double click asks for a name, and has no tab in the hand.
  (view.render().calls.on_window_mouse_move[0] as any)({ pressed_button: null });
  (tab("t1").all.find(([key, args]) => key === "on_mouse_down" && args[0] === "left")![1][1] as any)({ click_count: 2 }, cx);
  expect([view.pressed, ran.splice(0)]).toEqual([null, [["tab.rename", { id: "t1" }]]]);
  view.pressed = "t1";
  // Let go over the panes, where the bar hears nothing of it: the next move says so.
  (view.render().calls.on_window_mouse_move[0] as any)({ pressed_button: null });
  hover("t3", true);
  expect(waits).toEqual([]);
});

// One space on this computer and on devbox, and one that is only here.
const joined = [
  { id: "s1", name: "Shop", group: "g-1", active: true, tabs: [{ id: "t1", title: "Fix the login", active: true, status: "working" }] },
  { id: "s2", name: "Docs", tabs: [{ id: "t9", title: "Guide", active: true }] },
  { id: "devbox/s7", name: "Shop", group: "g-1", machine: "devbox", tabs: [{ id: "devbox/t1", title: "Orders API", active: true, status: "blocked" }, { id: "devbox/t2", title: "api logs" }] },
];
const joinedPanes = [{ tab: "t1", pane: "p1", terminal: "t1" }, { tab: "devbox/t1", pane: "devbox/p1", terminal: "devbox/t1" }, { tab: "devbox/t2", pane: "devbox/p2", terminal: "devbox/t2" }];
const all = (root: any, test: (el: any) => boolean): any[] => root?.calls ? [...(test(root) ? [root] : []), ...root.nodes.flatMap((node: any) => all(node, test))] : [];

test("a tab bar has the tabs of all parts of a space, each with its machine's place", async () => {
  for (const mod of ["tabs", "sheet-tabs", "terminals-bar"]) {
    const ran: unknown[][] = [], opened: any[] = [], file = await readFile(new URL(`../defaults/mods/${mod}/main.js`, import.meta.url), "utf8");
    const more: Record<string, unknown> = { ...values, v_flex: element, spaces: () => joined, panes: () => joinedPanes, machines: () => [{ name: null, connected: true }, { name: "devbox", connected: false }], run: (...command: unknown[]) => { ran.push(command); },
      openOverlay: (spec: any) => opened.push(spec), SIDEBAR: { id: "sidebar" }, findNode: () => null, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "", home: () => "/home/me", win: () => ({}), appHome: () => "",
      PathBuilder: { fill: element }, Background: { linear_gradient() {} }, checking: () => true, props: () => null, folder: () => "" };
    const Bar = new Function(...Object.keys(more), file.replace(/^import .*;\n/gm, "").replace(/export default class( \w+)?/, "return class$1"))(...Object.values(more));
    const view = new Bar(), id = mod === "terminals-bar" ? "tm-" : "tab-";
    view.init?.(null, { timer: { after() { return { cancel() {} }; } }, spawn() {} });
    const cx = { stop_propagation() {}, notify() {}, timer: { after: () => ({ cancel() {} }) } };
    const root = view.render(cx), tabs = all(root, (el) => /^(tab|tm)-(devbox\/)?t\d$/.test(el.calls.id?.[0] ?? ""));
    expect([mod, tabs.map((el) => el.calls.id[0].slice(id.length))]).toEqual([mod, ["t1", "devbox/t1", "devbox/t2"]]);
    const on = (at: number, event: string, button?: string) => tabs[at].all.filter(([key, args]: any) => key === event && (!button || args[0] === button)).at(-1)[1].at(-1)({ click_count: 1 }, cx);
    // Its menu is about the part that it is in.
    on(1, "on_mouse_down", "right");
    expect([mod, opened.at(-1).props.target]).toEqual([mod, { id: "devbox/t1", space: "devbox/s7" }]);
    if (mod === "terminals-bar") continue;
    // Its place is one among the tabs of its machine.
    const drag = (from: number, to: number) => { on(from, "on_mouse_down", "left"); ran.length = 0; on(to, "on_mouse_up", "left"); return ran.splice(0); };
    expect([mod, drag(2, 1)]).toEqual([mod, [["tab.move", { id: "devbox/t2", index: 1 }]]]);
    expect([mod, drag(0, 1)]).toEqual([mod, []]);
  }
});

test("each bar has the sign of another machine at a tab, for what its panes show now, and crossed out while that is away", async () => {
  for (const mod of ["tabs", "sheet-tabs", "terminals-bar"]) {
    const file = await readFile(new URL(`../defaults/mods/${mod}/main.js`, import.meta.url), "utf8"), id = mod === "terminals-bar" ? "tm-far-" : "tab-far-";
    let connected = true, panes: object[] = joinedPanes;
    const more: Record<string, unknown> = { ...values, svg: (path: string) => { const el: any = element(); el.calls.path = [path]; return el; }, v_flex: element, spaces: () => joined, panes: () => panes, home: () => "/home/me", win: () => ({}),
      machines: () => [{ name: null, connected: true }, { name: "devbox", connected }, { name: "trainer", connected: true }], SIDEBAR: { id: "sidebar" }, findNode: () => null, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "",
      PathBuilder: { fill: element }, Background: { linear_gradient() {} }, checking: () => true, props: () => null };
    const Bar = new Function(...Object.keys(more), file.replace(/^import .*;\n/gm, "").replace(/export default class \w+/, "return class Bar"))(...Object.values(more));
    const view = new Bar(), cx = { notify() {}, timer: { after: () => ({ cancel() {} }) } };
    view.init?.(null, cx);
    const signs = () => { const root = view.render(cx); return ["t1", "devbox/t1", "devbox/t2"].map((tab) => { const sign = root.findById(id + tab); return sign ? [sign.calls.tooltip[0], sign.nodes[0].calls.path[0].split("/").at(-1)] : null; }); };
    expect([mod, signs()]).toEqual([mod, [null, ["devbox", "server.svg"], ["devbox", "server.svg"]]]);
    // A helper of trainer in the pane of an agent here, and one of here in a pane of devbox.
    panes = [{ ...joinedPanes[0], shown: "trainer/t9" }, { ...joinedPanes[1], shown: "t9" }, { ...joinedPanes[2], shown: null }];
    connected = false;
    expect([mod, signs()]).toEqual([mod, [["trainer", "server.svg"], null, ["devbox (away)", "server-off.svg"]]]);
  }
});

test("a tab has one sign when something in it runs on another machine, and a line stands between two", async () => {
  const file = await readFile(new URL("../defaults/mods/sheet-tabs/main.js", import.meta.url), "utf8");
  let connected = true;
  const more: Record<string, unknown> = { ...values, svg: (path: string) => { const el: any = element(); el.calls.path = [path]; return el; }, v_flex: element, spaces: () => joined, panes: () => [...joinedPanes, { tab: "devbox/t2", pane: "devbox/p3", terminal: "trainer/t5" }],
    machines: () => [{ name: null, connected: true }, { name: "devbox", connected }, { name: "trainer", connected: true }], SIDEBAR: { id: "sidebar" }, findNode: () => null, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "",
    PathBuilder: { fill: element }, Background: { linear_gradient() {} }, checking: () => true, props: () => null };
  const Bar = new Function(...Object.keys(more), file.replace(/^import .*;\n/gm, "").replace("export default class Tabs", "return class Tabs"))(...Object.values(more));
  const view = new Bar(), cx = { notify() {}, timer: { after: () => ({ cancel() {} }) } };
  view.init(null, cx);
  const signs = () => { const root = view.render(cx); return ["t1", "devbox/t1", "devbox/t2"].map((id) => { const sign = root.findById(`tab-far-${id}`); return sign && [sign.calls.tooltip[0], sign.nodes[0].calls.path[0].split("/").at(-1)]; }); };
  expect(signs()).toEqual([undefined, ["devbox", "server.svg"], ["devbox, trainer", "server.svg"]]);
  expect(all(view.render(cx), (el) => String(el.calls.id?.[0]).startsWith("tab-line-")).length).toBe(2);
  connected = false;
  expect(signs()).toEqual([undefined, ["devbox (away)", "server-off.svg"], ["devbox (away), trainer", "server-off.svg"]]);
  // While it is away nothing says how its tabs are now.
  expect(all(view.render(cx), (el) => el.calls.path?.[0].endsWith("spinner.svg")).length).toBe(1);
});

test("a tab that shows a program of a machine that is away is as the others in it are", async () => {
  const file = await readFile(new URL("../defaults/mods/sheet-tabs/main.js", import.meta.url), "utf8");
  const spaces = [{ id: "s1", name: "Shop", active: true, tabs: [{ id: "t1", title: "Fix the login", active: true, status: "blocked" }] }];
  let connected = true, open = [{ tab: "t1", pane: "p1", terminal: "t1", status: "working" }, { tab: "t1", pane: "p2", terminal: "devbox/t1", status: "blocked" }];
  const more: Record<string, unknown> = { ...values, svg: (path: string) => { const el: any = element(); el.calls.path = [path]; return el; }, v_flex: element, spaces: () => spaces,
    panes: () => open,
    machines: () => [{ name: null, connected: true }, { name: "devbox", connected }], SIDEBAR: { id: "sidebar" }, findNode: () => null, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "",
    PathBuilder: { fill: element }, Background: { linear_gradient() {} }, checking: () => true, props: () => null };
  const Bar = new Function(...Object.keys(more), file.replace(/^import .*;\n/gm, "").replace("export default class Tabs", "return class Tabs"))(...Object.values(more));
  const view = new Bar(), cx = { notify() {}, timer: { after: () => ({ cancel() {} }) } };
  view.init(null, cx);
  const works = () => all(view.render(cx), (el) => el.calls.path?.[0].endsWith("spinner.svg")).length;
  expect(works()).toBe(0); // The one there needs the person.
  connected = false;
  expect(works()).toBe(1); // Nobody knows what that one does now. The one here works.
  // Also while something of here is shown in the place of that one.
  Object.assign(open[1], { shown: "t9" });
  expect(works()).toBe(1);
  // The same in the list of tabs that are scrolled out of view, and for a tab there that only shows one of here.
  view.menu = { ids: ["t1"], at: 0, focus: null, scroll: {} };
  expect(works()).toBe(1);
  view.menu = null;
  Object.assign(spaces[0], { machine: "devbox" });
  open = open.slice(0, 1);
  expect(works()).toBe(1);
});

test("the + menu starts a tab of this space on another machine", async () => {
  const menuSource = await readFile(new URL("../defaults/mods/new-menu/main.js", import.meta.url), "utf8");
  const ran: unknown[][] = [], asked: unknown[] = [];
  const more: Record<string, unknown> = { ...values, v_flex: element, spaces: () => joined, keys: () => [], directKey: () => "cmd-t", props: () => ({}), closeOverlay() {}, setShared() {}, run: (...command: unknown[]) => ran.push(command),
    knownAgents: async ({ on }: any) => { asked.push(on); return [{ key: "claude", name: "Claude Code", installed: true, run: [on ? "there" : "here"] }]; }, machineRecords: () => [{ name: "phone", network: true }],
    machines: () => [{ name: null, connected: true }, { name: "trainer", connected: true }, { name: "devbox", connected: true }, { name: "asleep", connected: false }, { name: "phone", connected: true }] };
  const Menu = new Function(...Object.keys(more), menuSource.replace(/^import .*;\n/gm, "").replace("export default class NewMenu", "return class NewMenu"))(...Object.values(more));
  let menu = new Menu();
  const tasks: Promise<void>[] = [], cx: any = { notify() {}, focus_handle: () => ({ focus() {} }), spawn: (run: any) => tasks.push(run(cx)) };
  menu.init({}, cx);
  await Promise.all(tasks);
  const places = () => all(menu.render(), (el) => String(el.calls.id?.[0]).startsWith("on-")).map((el) => el.calls.id[0]);
  // In the order of core's list, without one that is away and without the devices of a network.
  expect(places()).toEqual(["on-local", "on-trainer", "on-devbox"]);
  const click = (id: string) => menu.render().findById(id).calls.on_click[0]({}, cx);
  click("terminal");
  click("on-trainer");
  await Promise.all(tasks);
  click("terminal");
  click("claude");
  expect(ran).toEqual([["tab.new", { space: "s1" }], ["tab.new", { space: "s1", machine: "trainer" }], ["tab.new", { space: "s1", machine: "trainer", argv: ["there"] }]]);
  expect(asked).toEqual([undefined, "trainer"]);
  // In front is the part on a machine that is away now, and there is no other machine: this computer is one.
  const names = Object.keys(more), Away = (spaces: object[], others: object[]) => new Function(...names, menuSource.replace(/^import .*;\n/gm, "").replace("export default class NewMenu", "return class NewMenu"))(...Object.values({ ...more, spaces: () => spaces, machines: () => [{ name: null, connected: true }, ...others] }));
  const there = joined.map((space) => ({ ...space, active: space.id === "devbox/s7" })), devbox = { name: "devbox", connected: false };
  const open = (spaces: object[]) => { menu = new (Away(spaces, [devbox]))(); menu.init({}, cx); return places(); };
  expect(open(joined)).toEqual([]); // Here is where it starts.
  expect(open(there)).toEqual(["on-local"]);
  ran.length = 0;
  click("on-local");
  click("terminal");
  expect(ran).toEqual([["tab.new", { space: "devbox/s7", machine: "" }]]);
  // One of a network keeps its tabs on that device.
  expect(open([{ id: "phone/s1", name: "Notes", machine: "phone", active: true, tabs: [] }])).toEqual([]);
});

test("while a pane is dragged, each bar says which tab the pointer is over, and where a new one goes", async () => {
  for (const [mod, id, free] of [["tabs", "tab-", ["tab-new", "tab-free"]], ["sheet-tabs", "tab-", ["tab-free"]], ["terminals-bar", "tm-", ["tm-new", "tm-free"]]] as const) {
    const ran: unknown[] = [], file = await readFile(new URL(`../defaults/mods/${mod}/main.js`, import.meta.url), "utf8");
    let dragged = false;
    const more: Record<string, unknown> = { ...values, v_flex: element, panes: () => [{ pane: "p1", tab: "t1", terminal: "t1", dragged }], run: (...command: unknown[]) => { ran.push(command); }, home: () => "/home/me", win: () => ({}), appHome: () => "",
      SIDEBAR: { id: "sidebar" }, findNode: () => null, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "", PathBuilder: { fill: element }, Background: { linear_gradient() {} }, checking: () => true, props: () => null };
    const Bar = new Function(...Object.keys(more), file.replace(/^import .*;\n/gm, "").replace(/export default class \w+/, "return class Bar"))(...Object.values(more));
    const view = new Bar(), cx = { notify() {}, stop_propagation() {}, timer: { after: () => ({ cancel() {} }) } };
    view.init?.(null, cx);
    const hover = (what: string, on: boolean) => { for (const [key, args] of (view.render(cx) as Element).findById(what)!.all) if (key === "on_hover") (args[0] as any)(on, cx); return ran.splice(0); };
    hover(`${id}t2`, true); hover(`${id}t2`, false);
    expect([mod, hover(`${id}t2`, true)]).toEqual([mod, []]);
    hover(`${id}t2`, false);
    dragged = true;
    expect([mod, hover(`${id}t2`, true), hover(`${id}t2`, false)]).toEqual([mod, [["pane.drag", { over: "t2" }]], [["pane.drag", { over: "t2", leave: true }]]]);
    // A hover that never ended, as after a key, is no news that the next one starts. Before a drag, and since the last one.
    dragged = false;
    expect(hover(free[0], true)).toEqual([]);
    for (let n = 0; n < 2; n++) {
      dragged = true;
      expect([mod, n, hover(free[0], true)]).toEqual([mod, n, [["pane.drag", { over: "new" }]]]);
      dragged = false;
      view.render(cx);
    }
    dragged = true;
    // From the + to the free part beside it the pointer stays where a new tab goes.
    const first = hover(free[0], true), rest = free[1] ? [...hover(free[1], true), ...hover(free[0], false)] : [];
    expect([mod, first, rest, hover(free.at(-1)!, false)]).toEqual([mod, [["pane.drag", { over: "new" }]], free[1] ? [["pane.drag", { over: "new" }]] : [], [["pane.drag", { over: "new", leave: true }]]]);
  }
});

test("the tab bar of the terminal desk drags tabs, too", async () => {
  const ran: unknown[] = [], file = await readFile(new URL("../defaults/mods/terminals-bar/main.js", import.meta.url), "utf8");
  const Bar = new Function(...Object.keys(values), "home", "win", "appHome", file.replace(/^import .*;\n/gm, "").replace("export default class", "return class"))(
    ...Object.values({ ...values, run: (...command: unknown[]) => { ran.push(command); } }), () => "/home/me", () => ({}), () => "");
  const view = new Bar();
  view.init?.();
  let wait: (() => void) | null = null;
  const cx = { stop_propagation() {}, timer: { after: (_ms: number, then: () => void) => { wait = then; return { cancel() { wait = null; } }; } } };
  const on = (id: string, event: string) => (view.render() as Element).findById(`tm-${id}`)!.all.filter(([key, args]) => key === event && (event !== "on_mouse_down" || args[0] === "left")).map(([, args]) => args.at(-1) as any);
  on("t1", "on_hover").forEach(hover => hover(true, cx));
  expect(wait).toBeNull();
  on("t1", "on_mouse_down").forEach(press => press({ click_count: 1 }, cx));
  on("t2", "on_hover").forEach(hover => hover(true, cx));
  wait!();
  expect(ran).toEqual([["tab.drag", { id: "t1" }], ["tab.drag", { id: "t1", to: "t2" }]]);
});

test("a short touchpad swipe switches one tab", () => {
  const send = wheel();
  for (let i = 0; i < 12; i++) send(-6);
  expect(commands).toEqual(["tab.next"]);
});

test("a nudge below the threshold switches nothing", () => {
  const send = wheel();
  for (let i = 0; i < 3; i++) send(-5);
  expect(commands).toEqual([]);
});

test("each notch of a smooth-scrolling mouse switches one tab", () => {
  const send = wheel();
  // macOS smooths one notch into about 28 events of 1 px.
  for (let i = 0; i < 28; i++) send(-1, "moved", undefined, 10);
  send(-1, "moved", undefined, 700);
  for (let i = 0; i < 27; i++) send(-1, "moved", undefined, 10);
  expect(commands).toEqual(["tab.next", "tab.next"]);
});

test("a long swipe keeps switching, a tab per 60 px", () => {
  const send = wheel();
  // 20 px for the first tab, then 60 px each: 400 px is seven tabs.
  for (let i = 0; i < 40; i++) send(10, "moved", undefined, 40);
  expect(commands).toEqual(Array(7).fill("tab.prev"));
});

test("a fast flick shows each tab it passes for at least 100 ms", () => {
  const send = wheel();
  // 1200 px within 240 ms: enough for twenty tabs, time for three.
  for (let i = 0; i < 30; i++) send(-40);
  expect(commands).toEqual(["tab.next", "tab.next", "tab.next"]);
});

test("a pause or a turn starts a new gesture", () => {
  const send = wheel();
  for (let i = 0; i < 12; i++) send(-6);
  send(-30, "moved", undefined, 400);
  for (let i = 0; i < 4; i++) send(-5);
  for (let i = 0; i < 12; i++) send(6, "moved", undefined, 20);
  expect(commands).toEqual(["tab.next", "tab.next", "tab.prev"]);
});

test("each wheel notch switches one tab", () => {
  const send = wheel();
  send(-20, "moved", -1);
  send(-20, "moved", -1);
  send(2, "moved", 0.1);
  expect(commands).toEqual(["tab.next", "tab.next", "tab.prev"]);
});

const claude = { program: { name: "Claude Code", key: "claude", agent: true } };

test("opening an agent from the + menu gives the tab no name, so it follows what runs there", async () => {
  const menuSource = await readFile(new URL("../defaults/mods/new-menu/main.js", import.meta.url), "utf8");
  const launches: { name?: string; space: string; argv: string[] }[] = [];
  const globals = {
    ...values, v_flex: element, keys: () => [], directKey: () => null, props: () => ({}), closeOverlay() {},
    run(command: string, args: typeof launches[number]) {
      expect(command).toBe("tab.new");
      launches.push(args);
    },
  };
  const Menu = new Function(...Object.keys(globals), menuSource.replace(/^import .*;\n/gm, "").replace("export default class NewMenu", "return class NewMenu"))(...Object.values(globals));
  const menu = new Menu();
  menu.agents = [{ ...claude.program, run: ["claude"], installed: true }];
  const root: Element = menu.render();
  (root.findById("claude")!.calls.on_click[0] as () => void)();
  (root.calls.on_key_down[0] as Handler)({ key: "1", modifiers: {} });

  expect(launches).toHaveLength(2);
  for (const launch of launches) {
    expect(launch.space).toBe("s1");
    expect(launch.argv).toEqual(["claude"]);
    expect(launch.name).toBeUndefined();
  }

  // The menu is as tall as its rows: one that is shorter squeezes the agents together.
  const px = (el: Element, key: string) => Number(el.calls[key]?.[0] ?? 0);
  const tall = (el: Element): number => px(el, "h") || el.nodes.reduce((sum, child) => sum + tall(child), 0);
  const agent = (key: string) => ({ key, name: key, run: [key], installed: true });
  for (const [agents, failed] of [[[], false], [["a"], false], [["a", "b", "c"], false], [["a"], true]] as const) {
    menu.agents = agents.map(agent);
    menu.failed = failed;
    const drawn: Element = menu.render();
    expect(px(drawn, "h")).toBe(2 * px(drawn, "p") + drawn.nodes.reduce((sum, child) => sum + tall(child) + 2 * px(child, "my"), 0));
  }
});

const sheetSource = await readFile(new URL("../defaults/mods/sheet-tabs/main.js", import.meta.url), "utf8");

const sheetTheme = { chrome: "#1b1d23", background: "#22252c", foreground: "#d7dae0", ansi4: "#61afef", ansi5: "#c678dd", working: "#e5c07b", blocked: "#e06c75", done: "#98c379" };

function sheetTabs(tabIds: string[], hidden?: string[], facts: Record<string, object> = {}) {
  let ids = tabIds;
  const viewport = { width: 0, x: 0 };
  const scrolledTo: number[] = [];
  const picked: string[] = [];
  const overlays: string[][] = [];
  const scroll = {
    scroll_to_item: (index: number) => scrolledTo.push(index),
    offset: () => ({ x: viewport.x }),
    viewport_size: () => ({ width: viewport.width }),
  };
  const path = { move_to: () => path, line_to: () => path, close: () => path, build() {} };
  const globals = {
    ...values, v_flex: element, theme: () => sheetTheme, checking: () => true,
    machines: () => [{ name: null, connected: true }, { name: "devbox", connected: true }, { name: "lab", connected: false }],
    spaces: () => ids.length ? [{ active: true, ...facts.space, tabs: ids.map(id => ({ id, named: true, name: id, title: id, ...facts[id] })) }] : [],
    props: () => ({ hidden }), closeOverlay() {},
    run: (_command: string, { id }: { id: string }) => picked.push(id),
    openOverlay: ({ props }: { props: { hidden: string[] } }) => overlays.push(props.hidden),
    ScrollHandle: { new: () => scroll },
    PathBuilder: { fill: () => path }, Background: { linear_gradient() {} },
    globalThis: { window: { paint_path: element } },
    SIDEBAR: { id: "sidebar" }, findNode: () => null, rememberWidth() {}, snapped: () => null, resizeSidebar() {}, isFolded: () => false, sidebarMode: () => "rail", buttonFits: () => true, buttonLabel: () => "",
  };
  const SheetTabs = new Function(...Object.keys(globals), sheetSource.replace(/^import .*;\n/gm, "").replace("export default class Tabs", "return class Tabs"))(...Object.values(globals));
  const view = new SheetTabs();
  const pending = new Set<() => void>();
  const cx = {
    focus_handle: () => ({ focus() {} }),
    notify() {}, stop_propagation() {},
    timer: { after(_ms: number, callback: (context: unknown) => void) {
      const fire = () => { pending.delete(fire); callback(cx); };
      pending.add(fire);
      return { cancel: () => pending.delete(fire) };
    } },
  };
  view.init(undefined, cx);
  return {
    render: (tabs = ids): Element => { ids = tabs; return view.render(cx); },
    measureOnce: () => { for (const fire of [...pending]) fire(); },
    pending, cx, viewport, scroll, scrolledTo, picked, overlays,
  };
}

test("resting on a tab of the default bar with another one in the hand brings it to the front", () => {
  const sheet = sheetTabs(["a", "b"]);
  const press = (id: string) => (sheet.render().findById(`tab-${id}`)!.all.find(([key, args]) => key === "on_mouse_down" && args[0] === "left")![1][1] as any)({ click_count: 1 }, sheet.cx);
  const rest = (id: string) => { (sheet.render().findById(`tab-${id}`)!.calls.on_hover[0] as any)(true, sheet.cx); sheet.measureOnce(); return sheet.picked.splice(0); };
  expect(rest("b")).toEqual([]);
  press("a");
  expect(sheet.picked.splice(0)).toEqual(["a"]); // tab.drag
  expect([rest("a"), rest("b")]).toEqual([[], ["a"]]); // tab.drag of it, to the other one
});

test("closing and moving tabs keeps overflow counts and popup targets tied to each tab", () => {
  const sheet = sheetTabs(["a", "b", "c", "d"]);
  const size = (root: Element, id: string, width: number) => {
    const handler = root.findById(id)!.calls.on_size_change[0] as (size: { width: number }, cx: unknown) => void;
    handler({ width }, sheet.cx);
  };
  const clickMore = (root: Element, side: string, count: number) => {
    const button = root.findById(`more-${side}`)!;
    expect(button.calls.accessibility_label).toEqual([`${count} more tabs`]);
    (button.calls.on_click[0] as () => void)();
  };
  const root = sheet.render();
  for (const [id, width] of [["a", 90], ["b", 70], ["c", 25], ["d", 35]] as const) size(root, `tab-slot-${id}`, width);
  Object.assign(sheet.viewport, { x: 120, width: 100 });
  sheet.measureOnce();
  clickMore(sheet.render(), "left", 2);
  expect(sheet.overlays.at(-1)).toEqual(["b", "a"]);

  sheet.render(["b", "c", "d"]);
  sheet.viewport.x = 30;
  sheet.measureOnce();
  const closed = sheet.render();
  expect(closed.findById("more-right")).toBeUndefined();
  clickMore(closed, "left", 1);
  expect(sheet.overlays.at(-1)).toEqual(["b"]);

  sheet.render(["b", "d", "c"]);
  sheet.viewport.x = 0;
  sheet.measureOnce();
  const moved = sheet.render();
  expect(moved.findById("more-left")).toBeUndefined();
  clickMore(moved, "right", 2);
  expect(sheet.overlays.at(-1)).toEqual(["d", "c"]);
});

test("an empty or collapsed strip leaves no retry timer and measures again when laid out", () => {
  const sheet = sheetTabs([]);
  const resize = (root: Element, width: number) => {
    const handler = root.findById("tab-scroll")!.calls.on_size_change[0] as (size: { width: number }, cx: unknown) => void;
    handler({ width }, sheet.cx);
  };
  resize(sheet.render(), 0);
  expect(sheet.pending.size).toBe(0);

  const collapsed = sheet.render(["a"]);
  expect(sheet.pending.size).toBe(1);
  sheet.measureOnce();
  expect(sheet.pending.size).toBe(0);

  const tabResized = collapsed.findById("tab-slot-a")!.calls.on_size_change[0] as (size: { width: number }, cx: unknown) => void;
  tabResized({ width: 100 }, sheet.cx);
  sheet.viewport.width = 50;
  resize(collapsed, 50);
  sheet.measureOnce();
  expect(sheet.render().findById("more-right")).toBeDefined();

  resize(sheet.render(), 30);
  expect(sheet.pending.size).toBe(1);
  sheet.render([]);
  expect(sheet.pending.size).toBe(0);
});

test("one line marks the tab you are in, and no tab is filled, whatever its agents do", () => {
  const root = sheetTabs(["a", "b", "c", "d"], undefined, { a: { status: "working" }, b: { active: true, status: "blocked" }, c: { status: "done" } }).render();
  expect(["a", "b", "c", "d"].map(id => Boolean(root.findById(`tab-${id}`)!.findById("tab-indicator")))).toEqual([false, true, false, false]);
  for (const id of ["a", "b", "c", "d"]) expect(root.findById(`tab-${id}`)!.calls.bg).toBeUndefined();
});

test("a tab is called as the app calls it, not by its number or a name of before", () => {
  const texts = (el: Element): string[] => el.nodes.flatMap((node) => typeof node === "string" ? [node] : node ? texts(node) : []);
  const facts = { a: { name: "1", named: false, title: "Fix the login" }, b: { name: "Claude Code", named: true, automatic: true, title: "web #2" } };
  const bar = sheetTabs(["a", "b"], undefined, facts).render();
  expect(["a", "b"].map((id) => texts(bar.findById(`tab-${id}`)!)[0])).toEqual(["Fix the login", "web #2"]);
  expect(texts(sheetTabs(["a", "b"], ["b"], facts).render())).toEqual(["web #2"]);
});

test("a long overflow menu scrolls to the keyboard selection in both directions", () => {
  const ids = Array.from({ length: 12 }, (_, i) => `tab-${i}`);
  const sheet = sheetTabs(ids, ids);
  const root = sheet.render();
  expect(root.calls.track_scroll).toEqual([sheet.scroll]);
  const press = root.calls.on_key_down[0] as (event: { key: string }, cx: unknown) => void;
  for (const key of ["up", "down", "down", "up", "up", "enter"]) press({ key }, sheet.cx);
  expect(sheet.scrolledTo).toEqual([11, 0, 1, 0, 11]);
  expect(sheet.picked).toEqual(["tab-11"]);
});

test("a tab says how it is going, but not while its machine is away", () => {
  const spins = (root: Element): number => (root.calls.spin ? 1 : 0) + root.nodes.reduce((sum, child) => sum + (child?.nodes ? spins(child) : 0), 0);
  const shown = (machine: string | null) => spins(sheetTabs(["a", "b"], undefined, { space: { machine }, b: { status: "working" } }).render());
  expect([shown(null), shown("devbox"), shown("lab")]).toEqual([1, 1, 0]);
});
