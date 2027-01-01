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
  panes: () => [], run(command: string) { commands.push(command); }, openOverlay() {}, theme: () => ({}),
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
