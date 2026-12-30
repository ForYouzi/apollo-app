import { test, expect, mock, setSystemTime } from "bun:test";

// What a click in the Settings window writes to settings.json, without a window or a core.
// settings.json as the mod sees it through readTextFile / writeTextFile.
const disk: {
  raw: string | null;
  writes: number;
  fail?: string;
  readFail?: string;
  race?: string;
  beforeWrite?: () => Promise<void>;
  toasts: any[];
} = { raw: null, writes: 0, toasts: [] };

function resetDisk(raw: string | null, { fail, readFail, race }: Pick<typeof disk, "fail" | "readFail" | "race"> = {}) {
  Object.assign(disk, { raw, writes: 0, fail, readFail, race, beforeWrite: undefined, toasts: [] });
  shown.name = "example";
}

function delayNextWrite() {
  let signalStarted!: () => void;
  let release!: () => void;
  const started = new Promise<void>((resolve) => { signalStarted = resolve; });
  const released = new Promise<void>((resolve) => { release = resolve; });
  disk.beforeWrite = () => {
    disk.beforeWrite = undefined;
    signalStarted();
    return released;
  };
  return { started, release };
}
const shown = {
  name: "example",
  options: {
    zebra: { kind: "switch", label: "Zebra", default: false },
    apple: { kind: "switch", label: "Apple", default: true },
    mode: { kind: "choice", label: "Sidebar button", default: "rail", choices: [
      { value: "rail", label: "Rail" }, { value: "hide", label: "Hide" },
    ] },
  },
};
const element: any = new Proxy({}, {
  get: () => () => element,
});
type Rendered = {
  items: (Rendered | string)[];
  id?: string;
  click?: (event: unknown, cx: unknown) => void;
};

function recordElement() {
  const node: Rendered = { items: [] };
  const proxy: any = new Proxy(node, {
    get(target, method) {
      if (method in target || method === "id" || method === "click") {
        if (method === "id" && !target.id) return (id: string) => { target.id = id; return proxy; };
        return Reflect.get(target, method);
      }
      if (method === "child") return (item: Rendered | string) => { node.items.push(item); return proxy; };
      if (method === "children") return (items: Rendered[]) => { node.items.push(...items); return proxy; };
      if (method === "when") return (yes: boolean, build: (el: Rendered) => void) => { if (yes) build(proxy); return proxy; };
      if (method === "on_click") return (action: Rendered["click"]) => { node.click = action; return proxy; };
      return () => proxy;
    },
  });
  return proxy;
}

function* renderedItems(node: Rendered | string): Iterable<Rendered | string> {
  yield node;
  if (typeof node !== "string") for (const child of node.items) yield* renderedItems(child);
}

function control(tree: Rendered | string, id: string) {
  return Array.from(renderedItems(tree)).find((item): item is Rendered => typeof item !== "string" && item.id === id);
}

function activeLayout(tree: Rendered, name: string) {
  const tile = `st-l-${name}`;
  const section = tree.items.find((item) => control(item, tile));
  expect(section).toBeDefined();
  return section!;
}

let record = false;
let shownThemes: { name: string; light: boolean; colors: Record<string, string> }[] = [];
let platform = "linux";
let herdEnabled = true;
const overlayChanges: unknown[][] = [];
let slowUpdate: (() => void) | undefined;
let wslList: { code: number; stdout: string; stderr: string } | Error;
const commands: string[] = [];
const ran: [string, any][] = [];
let knownList: any[] | Error = [];
const knownAsked: unknown[] = [];
let openSpaces: { id: string; active?: boolean; machine?: string }[] = [];
const status = {
  app: { version: "0.1.0", latest: null as string | null, available: null as string | null, ready: null, updates: false },
  core: { version: "0.1.22", ready: null as string | null },
  mode: "auto", off_because: null as string | null,
};
let otherLayouts: Record<string, { title?: string }> = {};
const makeElement = () => record ? recordElement() : element;
let activeOptions: Record<string, string> = {};
let unavailable: Record<string, unknown> = {};
let records: any[] | null = null;
let offMachines: { name: string; off: boolean }[] = [];
let herdApc: ((args: string[]) => Promise<{ code: number; stdout: string; stderr: string }>) | undefined;
mock.module("gpui-kit", () => ({ View: class {}, div: makeElement, svg: makeElement, image: makeElement, PathBuilder: {} }));
mock.module("gpui-base", () => ({
  h_flex: makeElement, v_flex: makeElement, TextView: {}, Popup: { new: (id: string, trigger: Rendered) => makeElement().id(id).child(trigger) },
  Scrollbar: { new: makeElement, vertical: makeElement },
  ScrollHandle: { new: () => ({ release() {} }) }, InputState: { new: makeElement }, Input: { new: makeElement }, Button: { new: makeElement },
}));
mock.module("apollo", () => ({
  terminals: () => [], sendText: async () => null, machineLabel: (name: string) => name, machines: () => offMachines, machineRecords: () => records, agents: () => [],
  theme: () => ({ background: "#17191d", foreground: "#eeeeef", border: "#ffffff18", blocked: "#f0705f" }), themes: () => shownThemes, fonts: () => [], settings: () => ({ zoom: 1 }),
  playSound: () => {}, props: () => ({ overlay: "settings" }),
  closeOverlay: (id: string) => overlayChanges.push(["close", id]),
  openOverlay: (spec: unknown) => overlayChanges.push(["open", spec]),
  nextCommand: () => new Promise(() => {}),
  window: () => ({ platform, visible: true }),
  updates: () => status,
  apc: async (args: string[]) => herdApc ? herdApc(args) : ({ code: 0, stdout: '{"machines":[]}', stderr: "" }),
  exec: async (command: string) => {
    if (command === "apc") slowUpdate?.();
    if (wslList instanceof Error) throw wslList;
    return wslList;
  },
  layout: () => otherLayouts[shown.name] ?? shown,
  layouts: () => ["example", ...Object.keys(otherLayouts)],
  spaces: () => openSpaces,
  knownAgents: async (options: unknown) => {
    knownAsked.push(options);
    if (knownList instanceof Error) throw knownList;
    return knownList;
  },
  run: (cmd: string, args: { name: string }) => {
    commands.push(cmd);
    ran.push([cmd, args]);
    if (cmd === "layout.switch") shown.name = args.name;
  },
  layoutOptions: () => activeOptions,
  unavailableLayoutOptions: () => unavailable,
  shared: (key: string) => key === "herd.enabled" ? herdEnabled : shown.name,
  home: () => "/home", appHome: () => "/home", setShared: () => {},
  notify: (n: any) => { disk.toasts.push(n); },
  readTextFile: async () => {
    if (disk.readFail) throw new Error(disk.readFail);
    return disk.raw;
  },
  writeTextFile: async (_path: string, text: string, expected: string | null) => {
    disk.writes++;
    if (disk.beforeWrite) await disk.beforeWrite();
    if (disk.fail) throw new Error(disk.fail);
    if (disk.race !== undefined) {
      disk.raw = disk.race;
      disk.race = undefined;
    }
    if (expected !== disk.raw) throw new Error("changed since read");
    disk.raw = text;
  },
}));
const { default: Settings } = await import("../defaults/frame/settings/main.js");
const { palette } = await import("../defaults/frame/settings/ui.js");
const { surfaces } = await import("../defaults/mods/machine-add/main.js");

function contrastRatio(a: string, b: string) {
  const luminance = (hex: string) => [0.2126, 0.7152, 0.0722].reduce((sum, weight, i) => {
    const offset = 1 + i * 2;
    const channel = parseInt(hex.slice(offset, offset + 2), 16) / 255;
    return sum + weight * (channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4);
  }, 0);
  const [dark, light] = [luminance(a), luminance(b)].sort((x, y) => x - y);
  return (light + 0.05) / (dark + 0.05);
}

test.each([
  ["Graphite", { background: "#17191d", popover: "#25272b", foreground: "#eeeeef", muted: "#98999b", border: "#ffffff18", blocked: "#f0705f" }],
  ["Paper", { background: "#ffffff", popover: "#ffffff", foreground: "#1b1b1e", muted: "#69696b", border: "#00000017", blocked: "#c93c2c" }],
])("%s keeps Settings and Add a machine readable", (_name, theme) => {
  const settingsColors = palette(theme);
  const addColors = surfaces(theme);
  for (const colors of [settingsColors, addColors]) {
    for (const surface of [colors.canvas, colors.card]) {
      for (const text of [colors.foreground, colors.muted, colors.dim, colors.danger]) {
        expect(contrastRatio(text, surface)).toBeGreaterThanOrEqual(4.5);
      }
    }
  }
  expect(settingsColors).toMatchObject(addColors);
});

function settled(invoke: (cx: unknown) => void) {
  return new Promise<void>((done) => {
    invoke({ spawn: (task: (cx: unknown) => Promise<void>) => task({ notify: done }) });
  });
}

async function change(raw: string | null, edit: (q: Record<string, any>) => void, fail?: string, readFail?: string) {
  resetDisk(raw, { fail, readFail });
  const view = new Settings();
  await settled((cx) => view.change(edit, cx));
  return { view, toasts: disk.toasts };
}

test("Apollo offers a Releases link separately from core updates, even with checks disabled", () => {
  record = true;
  commands.length = 0;
  status.app.latest = status.app.available = "0.1.1";
  status.core.ready = "0.1.23";
  try {
    const view = new Settings();
    const tree = view.updates({});
    expect([...renderedItems(tree)]).toContain("Download");
    control(tree, "st-app-update")!.click!(null, {});
    control(tree, "st-core-update")!.click!(null, {});
    expect(commands).toEqual(["app.update", "app.update_core"]);
    status.off_because = "APOLLO_APP_NO_UPDATE";
    const disabled = view.updates({});
    expect(control(disabled, "st-core-update")).toBeUndefined();
    expect(control(disabled, "st-check-updates")).toBeUndefined();
    expect(control(disabled, "st-app-update")?.click).toBeFunction();
  } finally {
    status.app.latest = status.app.available = status.core.ready = status.off_because = null;
    record = false;
  }
});

test("shared auto and notify both show Notify only; Off keeps manual checks", async () => {
  resetDisk('{"updates":"auto","other":true}');
  const view = new Settings();
  const selected: string[] = [];
  const segmented = view.segmented.bind(view);
  view.segmented = (t, id, options, value, select) => {
    selected.push(value);
    return segmented(t, id, options, value, select);
  };
  record = true;
  try {
    for (const mode of ["auto", "notify", "off"]) {
      status.mode = mode;
      const tree = view.updates({});
      expect(control(tree, "st-updates-Automatic")).toBeUndefined();
      expect(control(tree, "st-check-updates")?.click).toBeFunction();
      if (mode === "auto") {
        expect(disk.writes).toBe(0);
        expect(disk.raw).toBe('{"updates":"auto","other":true}');
      }
      const next = mode === "off" ? "Notify only" : "Off";
      await settled(cx => control(tree, `st-updates-${next}`)!.click!(null, cx));
      expect(JSON.parse(disk.raw!)).toEqual({ updates: mode === "off" ? "notify" : "off", other: true });
    }
    expect(selected).toEqual(["notify", "notify", "off"]);
  } finally {
    record = false;
    status.mode = "auto";
  }
});

test("Alerts saves System, sends a test and restores the in-app default", async () => {
  resetDisk(null);
  const view = new Settings();
  view.person = {};
  record = true;
  commands.length = 0;
  try {
    const tree = view.alerts({});
    expect([...renderedItems(tree)]).toContain("Apollo's sound");
    await settled(cx => control(tree, "st-notifications-System")!.click!(null, cx));
    expect(JSON.parse(disk.raw!)).toEqual({ notifications: "system" });
    control(tree, "st-test-notification")!.click!(null, {});
    expect(commands).toEqual(["app.test_notification"]);
    await settled(cx => control(view.alerts({}), "st-notifications-In-app")!.click!(null, cx));
    expect(JSON.parse(disk.raw!)).toEqual({});
  } finally {
    record = false;
  }
});

test("Alerts leaves what only settings.json can say as it is", async () => {
  resetDisk('{"notifications":"off","start_folder":"~/code","history_mb":50,"sounds":{"off_for":["codex"]}}');
  const view = new Settings();
  await view.load();
  record = true;
  try {
    await settled(cx => control(view.alerts({}), "st-sounds")!.click!(null, cx));
  } finally {
    record = false;
  }
  expect(JSON.parse(disk.raw!)).toEqual({ notifications: "off", start_folder: "~/code", history_mb: 50, sounds: { off_for: ["codex"], enabled: false } });
});

const codex = { key: "codex", name: "Codex", icon: "icons/codex.svg", run: ["codex"], installed: false, install: { command: "curl codex | sh", argv: ["/bin/sh", "-c", "curl codex | sh"] } };

test("Agents saves the ones turned off, and only offers to install what is missing", async () => {
  resetDisk('{"font_size": 15}');
  knownList = [{ key: "claude", name: "Claude Code", run: ["claude"], installed: true, install: codex.install }, codex, { key: "pig", name: "PiG", run: ["pig"], installed: false }];
  knownAsked.length = 0;
  record = true;
  try {
    const view = new Settings();
    view.person = {};
    // Remembered from before: it may be the list of WSL or of Windows.
    view.agentList = knownList;
    expect(control(view.agents({}), "st-agent-codex")).toBeDefined();
    expect(control(view.agents({}), "st-install-codex")).toBeUndefined();
    await settled(cx => view.checkAgents(cx));
    expect(knownAsked).toEqual([{ fresh: true }]);
    const tree = view.agents({});
    expect(["claude", "codex", "pig"].map(key => Boolean(control(tree, `st-install-${key}`)))).toEqual([false, true, false]);
    expect([...renderedItems(tree)]).toContain("curl codex | sh");
    await settled(cx => control(tree, "st-agent-pig")!.click!(null, cx));
    await settled(cx => control(view.agents({}), "st-agent-codex")!.click!(null, cx));
    expect(JSON.parse(disk.raw!)).toEqual({ font_size: 15, hidden_agents: ["codex", "pig"] });
    await settled(cx => control(view.agents({}), "st-agent-codex")!.click!(null, cx));
    await settled(cx => control(view.agents({}), "st-agent-pig")!.click!(null, cx));
    expect(JSON.parse(disk.raw!)).toEqual({ font_size: 15 });
    for (const hidden_agents of [{}, 123, "codex"]) {
      resetDisk(JSON.stringify({ hidden_agents }));
      view.person = { hidden_agents } as any;
      await settled(cx => control(view.agents({}), "st-agent-pig")!.click!(null, cx));
      expect(JSON.parse(disk.raw!)).toEqual({ hidden_agents: ["pig"] });
    }
  } finally {
    record = false; knownList = [];
  }
});

test("a failed agent check says so and can be tried again", async () => {
  knownList = Error("shell failed");
  record = true;
  try {
    const view = new Settings();
    view.person = {};
    view.agentList = [codex];
    await settled(cx => view.checkAgents(cx));
    const tree = view.agents({});
    expect(control(tree, "st-install-codex")).toBeUndefined();
    expect([...renderedItems(tree)]).toContain("Could not check which agents are installed.");
    knownList = [codex];
    await new Promise<void>(done => {
      let notified = 0;
      control(tree, "st-agents-retry")!.click!(null, { notify() {}, spawn: (task: (cx: unknown) => Promise<void>) => task({ notify: () => { if (!notified++) done(); } }) });
    });
    expect(control(view.agents({}), "st-install-codex")).toBeDefined();
    expect(control(view.agents({}), "st-agents-retry")).toBeUndefined();
  } finally {
    record = false; knownList = [];
  }
});

test("Install shows its command in a new tab on this computer, wherever the person is", () => {
  const install = (list: typeof openSpaces) => {
    openSpaces = list; ran.length = 0; overlayChanges.length = 0;
    new Settings().installAgent(codex);
    expect(overlayChanges).toEqual([["close", "settings"]]);
    return ran[0];
  };
  const tab = { name: "Install Codex", folder: "/home", argv: codex.install.argv };
  try {
    expect(install([{ id: "a" }, { id: "b", active: true }])).toEqual(["tab.new", { ...tab, space: "b" }]);
    expect(install([{ id: "far", active: true, machine: "vps" }, { id: "a" }])).toEqual(["tab.new", { ...tab, space: "a" }]);
    for (const none of [[], [{ id: "far", active: true, machine: "vps" }]]) expect(install(none)).toEqual(["space.new", { ...tab, machine: "" }]);
  } finally {
    openSpaces = [];
  }
});

test("a theme with the name of a layout can be picked", () => {
  record = true;
  otherLayouts = { apollo: {} };
  shownThemes = [["apollo", false], ["ink", false], ["paper", true]].map(([name, light]) => ({ name, light, colors: {} }) as typeof shownThemes[number]);
  try {
    const picker = new Settings().themePicker({}, false);
    expect(["apollo", "ink", "paper"].map((name) => Boolean(control(picker, `st-t-${name}`)))).toEqual([true, true, false]);
  } finally {
    record = false; otherLayouts = {}; shownThemes = [];
  }
});

test("Settings has no page about usage data and offers no feedback", () => {
  record = true;
  try {
    const view = new Settings();
    expect(control(view.navigation({}, false), "st-s-updates")).toBeDefined();
    for (const gone of ["st-feedback", "st-s-privacy"]) expect(control(view.navigation({}, false), gone)).toBeUndefined();
    expect(view.layoutTitle("main")).toBe("Apollo");
    expect(view.layoutTitle("terminals")).toBe("Terminals");
  } finally {
    record = false;
  }
});

test("unavailable positions keep their row, explain why, and cannot be clicked", () => {
  record = true;
  unavailable = {
    zebra: { blocked: { off: ["usage"] }, active: "on" },
    mode: { blocked: { hide: ["panel"] }, active: "rail" },
  };
  try {
    const view = new Settings();
    const tree = view.layoutOptionRows({});
    const strings = [...renderedItems(tree)].filter((item) => typeof item === "string");
    expect(strings).toContain("Zebra");
    expect(strings).toContain("Requires mod: usage.");
    expect(strings).toContain("Requires mod: panel.");
    expect(control(tree, "st-opt-zebra-0")).toBeDefined();
    expect(control(tree, "st-opt-zebra-0")?.click).toBeUndefined();
    expect(control(tree, "st-opt-zebra-1")?.click).toBeFunction();
    expect(control(tree, "st-opt-mode-0")?.click).toBeFunction();
    expect(control(tree, "st-opt-mode-1")?.click).toBeUndefined();
  } finally {
    record = false;
    unavailable = {};
  }
});

test("a change writes settings.json, keeping what else it holds", async () => {
  const { view, toasts } = await change('{"font_size": 15}', (q) => { q.wsl = "Ubuntu"; });
  expect(JSON.parse(disk.raw!)).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(view.person).toEqual({ font_size: 15, wsl: "Ubuntu" });
  expect(toasts).toEqual([]);
});

type Choice = (value: string, cx: unknown) => void;

function captureChoice(view: InstanceType<typeof Settings>, render: () => void) {
  let choose!: Choice;
  view.layoutOptionPicker = (_t: unknown, _id: string, _options: unknown, _selected: unknown, action: Choice) => {
    choose = action;
    return element;
  };
  render();
  return (value: string) => settled((cx) => choose(value, cx));
}

async function clickFirstOption(raw: string, race?: string, clicks = 1) {
  resetDisk(raw, { race });
  const view = new Settings();
  const labels: string[] = [];
  const actions: ((event: unknown, cx: unknown) => void)[] = [];
  view.row = (_t: unknown, label: string) => { labels.push(label); return element; };
  view.toggle = (_t: unknown, _id: string, _on: boolean, action: (event: unknown, cx: unknown) => void) => {
    actions.push(action);
    return element;
  };
  captureChoice(view, () => view.layoutOptionRows({}));
  expect(labels).toEqual(["Zebra", "Apple", "Sidebar button"]);
  await Promise.all(Array.from({ length: clicks }, () => settled((cx) => actions[0](null, cx))));
  return view;
}

function layoutChoice(view: InstanceType<typeof Settings>) {
  view.row = () => element;
  view.toggle = () => element;
  return captureChoice(view, () => view.layoutOptionRows({}));
}

test("the shipped layout shows its defaults and keeps saved choices", async () => {
  const main = await Bun.file(new URL("../defaults/layouts/main.json", import.meta.url)).json();
  const saved = { pane_gaps: "8", sidebar_button: "hide", space_marks: "letter" };
  resetDisk(JSON.stringify({ layouts: { main: saved } }));
  shown.name = "main";
  otherLayouts = { main };
  try {
    const view = new Settings();
    const selected: Record<string, string> = {};
    view.layoutOptionPicker = (_t, id, _choices, value) => {
      selected[id.slice("st-opt-".length)] = value;
      return element;
    };
    view.layoutOptionRows({});
    expect(selected).toMatchObject({ pane_gaps: "off", sidebar_button: "rail", space_marks: "color" });
    await view.load();
    activeOptions = view.person.layouts.main;
    view.layoutOptionRows({});
    expect(selected).toMatchObject(saved);
    expect(disk.writes).toBe(0);
  } finally {
    otherLayouts = {};
    activeOptions = {};
    resetDisk(null);
  }
});

test("the Layout card follows a pick and brings its options with it", () => {
  resetDisk(null);
  otherLayouts = Object.fromEntries(Array.from({ length: 11 }, (_, i) => [
    `other-${i}`, { title: `Other ${i}` },
  ]));
  record = true;
  try {
    const view = new Settings();
    view.previews = {};
    view.layoutTitles = Object.fromEntries(Object.entries(otherLayouts).map(([name, { title }]) => [name, title]));
    const cx = { spawn() {}, notify() {} };
    const first = view.layoutPicker({}, cx);
    const firstActive = activeLayout(first, "example");
    expect(Array.from(renderedItems(firstActive))).toContain("Zebra");
    expect(control(firstActive, "st-opt-zebra")).toBeDefined();
    expect(control(firstActive, "st-l-other-0")).toBeUndefined();
    expect(Array.from(renderedItems(first))).toContain("11");
    const next = control(first, "st-l-other-0");
    expect(next).toBeDefined();
    next!.click!(null, cx);

    const second = view.layoutPicker({}, cx);
    const active = activeLayout(second, "other-0");
    expect(Array.from(renderedItems(active))).toContain("Other 0");
    expect(Array.from(renderedItems(active))).toContain("This layout has no options.");
    expect(control(second, "st-opt-zebra")).toBeUndefined();
    expect(control(active, "st-l-example")).toBeUndefined();
    expect(Array.from(renderedItems(second))).toContain("11");

    otherLayouts = { "other-0": otherLayouts["other-0"], "other-1": otherLayouts["other-1"] };
    const third = Array.from(renderedItems(view.layoutPicker({}, cx)));
    expect(third).toContain("2");
  } finally {
    record = false;
    otherLayouts = {};
  }
});

test("an option click can save when settings.json is empty", async () => {
  resetDisk("");
  await layoutChoice(new Settings())("hide");
  expect(JSON.parse(disk.raw!)).toEqual({ layouts: { example: { mode: "hide" } } });
  expect(disk.toasts).toEqual([]);
});

test("overlapping clicks keep the layout each control was rendered for", async () => {
  resetDisk('{"layouts":{"example":{"mode":"rail"},"other":{"mode":"hide"}},"keep":1}');
  const view = new Settings();
  const example = layoutChoice(view);
  const write = delayNextWrite();
  const pending = example("hide");
  await write.started;
  shown.name = "other";
  const other = layoutChoice(view);
  const second = other("rail");
  write.release();
  await Promise.all([pending, second]);
  expect(JSON.parse(disk.raw!)).toEqual({ layouts: { example: { mode: "hide" }, other: { mode: "rail" } }, keep: 1 });
  expect(disk.toasts).toEqual([]);
});

test("an option click retries a conflict and preserves unrelated choices", async () => {
  const raw = '{"layouts":{"example":{"retired":"keep"},"other":{"mode":"full"}},"outside":1}';
  const raced = '{"layouts":{"example":{"retired":"keep"},"other":{"mode":"full"}},"outside":2}';
  await clickFirstOption(raw, raced);
  expect(disk.writes).toBe(2);
  expect(JSON.parse(disk.raw!)).toEqual({
    layouts: { example: { retired: "keep", zebra: true }, other: { mode: "full" } },
    outside: 2,
  });
  expect(disk.toasts).toEqual([]);
});

test("two switch clicks before reload flip the latest saved value twice", async () => {
  await clickFirstOption('{"layouts":{"example":{"zebra":"retired","keep":1}}}', undefined, 2);
  expect(JSON.parse(disk.raw!)).toEqual({ layouts: { example: { zebra: false, keep: 1 } } });
  expect(disk.writes).toBeGreaterThanOrEqual(2);
  expect(disk.toasts).toEqual([]);
});

test("an option click leaves malformed settings maps alone", async () => {
  for (const raw of ['{"layouts":[]}', '{"layouts":{"example":[]}}']) {
    const view = await clickFirstOption(raw);
    expect(disk.raw).toBe(raw);
    expect(disk.writes).toBe(0);
    expect(view.settingsErrors["layout:example:zebra"]).toContain("must be an object");
  }
});

test("a broken settings.json is never written over, and says so", async () => {
  for (const raw of ['{"font_size": 15, "theme": "x",}', "null", "[]", "42", "{broken"]) {
    const { toasts } = await change(raw, (q) => { q.wsl = "Ubuntu"; });
    expect(disk.writes).toBe(0);
    expect(toasts).toEqual([{ title: "settings.json has errors: fix it first", level: "error" }]);
  }
});

test("a write that keeps failing is reported, not dropped", async () => {
  const { view, toasts } = await change("{}", (q) => { q.wsl = "Ubuntu"; }, "disk full");
  expect(disk.writes).toBe(3);
  expect(toasts).toEqual([{ title: "Not saved to settings.json", body: "disk full", level: "error" }]);
  expect(view.person?.wsl).toBeUndefined();
});

test("a settings.json that can't be read, or an edit that throws, says why", async () => {
  const unread = await change("{}", (q) => { q.wsl = "Ubuntu"; }, undefined, "permission denied");
  expect(disk.writes).toBe(0);
  expect(unread.toasts).toEqual([{ title: "Cannot read settings.json", body: "permission denied", level: "error" }]);

  const thrown = await change("{}", () => { throw new Error("no such section"); });
  expect(disk.writes).toBe(0);
  expect(thrown.toasts).toEqual([{ title: "Cannot read settings.json", body: "no such section", level: "error" }]);
});

test("Settings surfaces distro list failures and recovers without losing the selected distro", async () => {
  const view = new Settings();
  view.person = { wsl: "Ubuntu" };
  view.wslDistros = [];
  platform = "windows";
  try {
    wslList = new Error("wsl.exe unavailable");
    await view.loadWsl();
    expect(view.wslListError).toContain("Couldn't list WSL distros: Error: wsl.exe unavailable");
    expect(view.person.wsl).toBe("Ubuntu");
    wslList = { code: 1, stdout: "", stderr: "WSL is starting" };
    await view.loadWsl();
    expect(view.wslListError).toContain("WSL is starting");
    wslList = { code: 0, stdout: "Ubuntu\r\n日本語\r\nubuntu\r\ndocker-desktop\r\n", stderr: "" };
    await view.loadWsl();
    expect(view.wslListError).toBeNull();
    expect(view.wslDistros).toEqual(["Ubuntu", "日本語"]);
  } finally {
    platform = "linux";
  }
});

test("WSL is Windows-only and starts on the Windows host", () => {
  const view = new Settings();
  view.person = {};
  view.wslDistros = ["Ubuntu"];
  view.machineList = [];
  record = true;
  try {
    platform = "windows";
    const tree = view.machines({});
    expect([...renderedItems(control(tree, "st-wsl-button")!)]).toContain("Windows");
    expect(control(tree, "st-wsl-restart")).toBeUndefined();
    view.person.wsl = "Ubuntu";
    for (platform of ["linux", "macos"]) {
      const other = view.machines({});
      expect(control(other, "st-wsl-button")).toBeUndefined();
      expect(control(other, "st-wsl-restart")).toBeUndefined();
    }
  } finally {
    record = false;
    platform = "linux";
  }
});

test("Settings WSL Restart runs app.restart without requesting an update", () => {
  const view = new Settings();
  view.person = { wsl: "Ubuntu" };
  view.wslDistros = ["Ubuntu"];
  view.machineList = [];
  commands.length = 0;
  record = true;
  platform = "windows";
  try {
    const restart = control(view.machines({}), "st-wsl-restart");
    expect(restart?.click).toBeFunction();
    restart!.click!(null, {});
    expect(commands).toEqual(["app.restart"]);
  } finally {
    record = false;
    platform = "linux";
  }
});

test("Settings saves the chosen distro at once and keeps what else settings.json holds", async () => {
  resetDisk('{"font":"Geist","core":"/home/Name With Space/apc"}');
  const view = new Settings();
  view.handle = { focus() {} };
  await view.load();
  await settled((cx) => view.selectWsl("Ubuntu", cx));
  const expected = { font: "Geist", core: "/home/Name With Space/apc", wsl: "Ubuntu" };
  expect(view.person).toEqual(expected);
  expect(JSON.parse(disk.raw!)).toEqual(expected);
});

test("Settings saves Windows as no distro", async () => {
  resetDisk('{"font":"Geist","wsl":"Ubuntu"}');
  const view = new Settings();
  view.handle = { focus() {} };
  await view.load();
  await settled((cx) => view.selectWsl(null, cx));
  expect(view.person).toEqual({ font: "Geist" });
  expect(JSON.parse(disk.raw!)).toEqual({ font: "Geist" });
});

test("Your herd says when relay access is paused, and gates setup and invites by core state", () => {
  const view = new Settings();
  const t = { dim: "#aaa", working: "#aa0", border: "#333", background: "#111" };
  record = true;
  try {
    view.herd = { joined: true, admin: true, relay_state: "cut", sync_state: "connected" };
    let tree = view.herdStatus(t);
    expect(Array.from(renderedItems(tree))).toContain("Relay access paused");
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();

    view.herd = { joined: true, admin: false, mode: "hosted", sync_state: "connected" };
    tree = view.herdStatus(t);
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();
    expect(Array.from(renderedItems(tree))).toContain("Limited access · only herd admins can invite devices and manage access.");

    view.herd.admin = true;
    expect(control(view.machineHeaderAction(t), "st-herd-invite")?.click).toBeDefined();
    view.herd = { joined: false };
    expect(control(view.machineHeaderAction(t), "st-herd-setup")?.click).toBeDefined();
  } finally { record = false; }
});

test("limited and last-admin devices cannot change the admin toggle", () => {
  const view = new Settings();
  const desktop = { key: "desktop", name: "Desktop", inbound: "everyone", outbound: "everyone", admin: true };
  const phone = { key: "phone", name: "Phone", inbound: "nobody", outbound: "desktop", expires_at: 4_000_000_000, admin: false };
  const t = { muted: "#ccc", blocked: "#f00", border: "#333", background: "#111" };
  view.herd = { admin: true, members: [desktop, phone] };
  record = true;
  try {
    const limited = view.deviceDetail(t, phone);
    expect(control(limited, "st-device-admin")?.click).toBeUndefined();
    expect(control(limited, "st-device-scope-desktop")?.click).toBeDefined();
    expect(control(limited, "st-device-extend")?.click).toBeDefined();
    expect(control(view.deviceDetail(t, desktop), "st-device-admin")?.click).toBeUndefined();

    phone.outbound = "everyone";
    phone.expires_at = 0;
    const calls: string[][] = [];
    view.herdAction = (args: string[]) => calls.push(args);
    control(view.deviceDetail(t, phone), "st-device-admin")?.click?.(null, null);
    expect(calls).toEqual([["machine", "access", "phone", "--admin", "on"]]);

    view.herd.admin = false;
    const readOnly = view.deviceDetail(t, phone);
    expect(control(readOnly, "st-device-admin")?.click).toBeUndefined();
    expect(control(readOnly, "st-herd-danger")).toBeUndefined();
  } finally { record = false; }
});

test("Your herd keeps SSH add available when it cannot offer setup or invites", () => {
  const view = new Settings();
  view.person = {};
  view.machineList = [];
  const tabs: string[] = [];
  view.openMachineAdd = (tab: string) => tabs.push(tab);
  const t = { working: "#aa0", border: "#333", background: "#111" };
  record = true;
  try {
    for (const status of [
      undefined,
      { error: { kind: "usage" } },
      { joined: true, admin: false, sync_state: "connected" },
      { joined: true, admin: true, sync_state: "offline" },
      { joined: true, admin: true, sync_state: "connected", relay_state: "cut" },
      { joined: true, admin: true, sync_state: "removed" },
      { joined: true, admin: true, sync_state: "connected", equivocated: true },
    ]) {
      view.herd = status;
      const tree = view.machines(t);
      expect(control(tree, "st-herd-setup")).toBeUndefined();
      expect(control(tree, "st-m-add-ssh")).toBeUndefined();
      const headerBtn = view.machineHeaderAction(t);
      expect(headerBtn).toBeDefined();
      headerBtn!.click!(null, {});
    }
    expect(tabs).toEqual(Array(7).fill("ssh"));

    for (const status of [{ joined: false }, { joined: true, admin: true, sync_state: "connected" }]) {
      view.herd = status;
      expect(control(view.machines(t), "st-m-add-ssh")).toBeUndefined();
    }
  } finally { record = false; }
});

test("a disconnected machine can be connected, renamed and removed in Settings", () => {
  const view = new Settings();
  view.person = {};
  view.machineList = [];
  const t = { working: "#aa0", border: "#333", background: "#111", muted: "#ccc", foreground: "#fff", accent: "#abc", blocked: "#f00" };
  record = true;
  try {
    expect(control(view.machines(t), "st-m-on-lab")).toBeUndefined();
    offMachines = [{ name: "lab", off: true }];
    commands.length = 0;
    const tree = view.machines(t);
    for (const button of ["on", "rename", "rm"]) control(tree, `st-m-${button}-lab`)!.click!(null, {});
    expect(commands).toEqual(["machine.connect", "machine.rename", "machine.remove"]);
    // apollo-core keeps it, so its list has it too: one row, and none of the buttons of a connected one.
    view.machineList = [{ name: "lab", target: "sam@lab", state: "disconnected" }, { name: "sandbox", target: "x", state: "disconnected", temporary: true }];
    view.machineBusy = {};
    view.machineResults = {};
    view.herd = { joined: true, members: [{ name: "lab", key: "k", inbound: "everyone" }] };
    for (const known of [[{ name: "lab", off: true }], []]) {
      offMachines = known;
      const rows = view.machines(t);
      for (const id of ["st-m-off-lab", "st-device-k", "st-m-on-sandbox"]) expect(control(rows, id)).toBeUndefined();
      expect(Array.from(renderedItems(rows)).filter(text => text === "lab")).toHaveLength(1);
      expect(control(rows, "st-m-on-lab")?.click).toBeDefined();
    }
  } finally { record = false; offMachines = []; }
});

test("a member of the network that was disconnected keeps its name, and only an admin removes it", () => {
  const view = new Settings(), t = { muted: "#ccc", foreground: "#fff", accent: "#abc", blocked: "#f00", border: "#333", background: "#111" };
  view.person = {};
  record = true;
  records = [{ name: "peer", state: "disconnected", network: true, key: "k" }];
  try {
    for (const [admin, removes] of [[true, true], [false, false], [undefined, false]]) {
      view.herd = admin === undefined ? null : { joined: true, admin, members: [{ name: "peer", key: "k", inbound: "everyone" }] };
      const rows = view.machines(t);
      expect(["on", "rename", "rm"].map(button => Boolean(control(rows, `st-m-${button}-peer`)))).toEqual([true, false, removes]);
    }
    // With Your herd off it has the row it had before: this page tells no member from another machine then.
    herdEnabled = false;
    offMachines = [{ name: "peer", off: true }];
    const rows = view.machines(t);
    expect(["on", "rename", "rm"].map(button => Boolean(control(rows, `st-m-${button}-peer`)))).toEqual([true, true, true]);
  } finally { record = false; records = null; herdEnabled = true; offMachines = []; }
});

test("Settings asks for the machines once and follows what apollo-core tells of them", async () => {
  const view = new Settings(), t = { muted: "#ccc", foreground: "#fff", accent: "#abc", border: "#333", background: "#111" };
  const asked: string[][] = [], every: ((cx: any) => void)[] = [], tasks: Promise<void>[] = [];
  const cx: any = { notify() {}, spawn: (run: any) => { tasks.push(run(cx)); }, timer: { every: (_ms: number, run: any) => { every.push(run); return { cancel() {} }; } } };
  const settle = async () => { while (tasks.length) await Promise.all(tasks.splice(0)); };
  Object.assign(view, { person: {}, section: "machines", machineBusy: {}, machineResults: {}, wslDistros: [] });
  herdApc = async (args) => { asked.push(args); return { code: 0, stdout: '{"machines":[{"name":"lab","state":"connecting"}]}', stderr: "" }; };
  record = true;
  try {
    for (const [herd, more] of [[false, []], [true, [["--json", "network", "status"]]]] as const) {
      [herdEnabled, asked.length, every.length] = [herd, 0, 0];
      view.enterHerd(cx);
      await settle();
      expect(asked).toContainEqual(["machine", "ls", "--json"]);
      asked.length = 0;
      for (const tick of every) tick(cx);
      await settle();
      expect(asked).toEqual(more as any);
    }
    view.machineError = "gone";
    records = [{ name: "lab", state: "connected", target: "sam@lab" }];
    const rows = [...renderedItems(view.machines(t))];
    expect(rows).toContain("sam@lab · connected · apc version unknown");
    expect(rows).not.toContain("gone");
    view.machineList = []; // What was asked for later counts until apollo-core tells more.
    view.machines(t);
    expect(view.machineList).toEqual([]);
  } finally { [record, herdEnabled, herdApc, records] = [false, true, undefined, null]; }
});

test("an update that takes longer than a command may is followed to its end", async () => {
  for (const [version, message, ok] of [["0.1.22", "Updated lab to apc 0.1.22; its terminals kept running.", true], ["0.0.1", "Error: It didn't work.", false]] as const) {
    const view = new Settings(), steps = ["copying", "restarting", null];
    Object.assign(view, { machineBusy: {}, machineResults: {}, handle: { focus() {} }, loadMachines: async () => {} });
    wslList = new Error("apc took longer than 600 s and was stopped");
    records = [{ id: "a", name: "lab", state: "connected", version: "0.0.1" }];
    slowUpdate = () => { records = [{ id: "a", name: "lab", state: "connected", version: "0.0.1", updating: "copying" }]; };
    const cx: any = { notify() {}, async sleep() {
      const updating = steps.shift();
      records = [{ id: "a", name: "lab", state: "connected", version: updating ? "0.0.1" : version, updating }];
      expect(view.machineResults).toEqual({});
    } };
    try {
      await new Promise<void>(done => view.machineAction("lab", "update", { ...cx, spawn: (run: any) => { run(cx).then(done); } }));
      expect(view.machineResults).toEqual({ lab: { message, ok } });
      slowUpdate = undefined;
      records = null; // It never started: what `exec` says counts.
      await new Promise<void>(done => view.machineAction("lab", "update", { ...cx, spawn: (run: any) => { run(cx).then(done); } }));
      expect(view.machineResults.lab.message).toContain("took longer than 600 s");
    } finally { records = null; slowUpdate = undefined; }
  }
});

test("an update is followed under another name, and ends when apollo-core is gone or its hour is over", async () => {
  const update = async (sleep: (n: number) => void) => {
    const view = new Settings();
    let n = 0;
    Object.assign(view, { machineBusy: {}, machineResults: {}, handle: { focus() {} }, loadMachines: async () => {} });
    wslList = new Error("apc took longer than 600 s and was stopped");
    records = [{ id: "a", name: "lab", state: "connected", version: "0.0.1", updating: "copying" }];
    const cx: any = { notify() {}, async sleep() { if (n > 9) throw new Error("for ever"); sleep(n++); } };
    await new Promise<void>(done => view.machineAction("lab", "update", { ...cx, spawn: (run: any) => { run(cx).then(done); } }));
    return [view.machineResults, view.machineBusy];
  };
  const failed = { message: "Error: It didn't work.", ok: false };
  try {
    expect(await update(n => { records = [{ id: "b", name: "lab", state: "connected", version: "0.0.1" }, { id: "a", name: "den", state: "connected", version: n ? "0.1.22" : "0.0.1", updating: n ? null : "restarting" }]; }))
      .toEqual([{ den: { message: "Updated den to apc 0.1.22; its terminals kept running.", ok: true } }, {}]);
    expect(await update(() => { records = null; })).toEqual([{ lab: failed }, {}]);
    expect(await update(() => setSystemTime(new Date(Date.now() + 3600001)))).toEqual([{ lab: failed }, {}]);
  } finally { records = null; setSystemTime(); }
});

test("what is asked for before an event does not hide it, and no update goes on without apollo-core", async () => {
  const view = new Settings(), t = { muted: "#ccc", foreground: "#fff", accent: "#abc", border: "#333", background: "#111" };
  Object.assign(view, { person: {}, machineBusy: {}, machineResults: {}, wslDistros: [] });
  const old = [{ name: "lab", state: "connecting" }];
  let answer!: (r: any) => void;
  herdApc = () => new Promise(done => { answer = done; });
  herdEnabled = false;
  record = true;
  try {
    records = old;
    const load = view.loadMachines();
    records = [{ name: "lab", state: "connected", target: "sam@lab", updating: "copying" }];
    view.machines(t);
    answer({ code: 0, stdout: JSON.stringify({ machines: old }), stderr: "" });
    await load;
    expect([...renderedItems(view.machines(t))]).toContain("Updating…");
    records = null;
    const rows = [...renderedItems(view.machines(t))];
    expect(rows).not.toContain("Updating…");
    expect(rows).toContain("sam@lab · connected · apc version unknown");
  } finally { [record, herdEnabled, herdApc, records] = [false, true, undefined, null]; }
});

test("an update shows while apollo-core is at it, whoever started it, and says the version it brought", async () => {
  const view = new Settings();
  const t = { muted: "#ccc", accent: "#abc", border: "#333", background: "#111" };
  Object.assign(view, { machineBusy: {}, machineResults: {}, handle: { focus() {} }, loadMachines: async () => {} });
  const machine = { name: "lab", target: "sam@lab", state: "connected", version: "0.0.1" };
  const texts = (m: object) => Array.from(renderedItems(view.machineRow(t, m)));
  record = true;
  wslList = { code: 0, stdout: '{"machine":"lab","version":"apollo-core 0.1.0"}', stderr: "" } as any;
  try {
    expect(texts(machine)).not.toContain("Updating…");
    for (const updating of ["checking", "copying", "restarting"]) expect(texts({ ...machine, updating, percent: 42 })).toContain("Updating…");
    let task: Promise<void> | undefined;
    view.machineAction("lab", "update", { notify() {}, spawn(run: (cx: any) => Promise<void>) { task = run({ notify() {} }); } });
    expect(texts(machine)).toContain("Copying this computer's apollo-core. Its terminals keep running.");
    await task;
    expect(texts(machine)).toContain("Updated lab to apc 0.1.0; its terminals kept running.");
  } finally { record = false; }
});

test("legacy SSH remove stays compatible and switching requires a confirmed herd member", async () => {
  const view = new Settings();
  const t = { muted: "#ccc", accent: "#abc", border: "#333", background: "#111" };
  const machine = { name: "lab", target: "user@lab", state: "connected", shadows_network: "lab-peer" };
  const member = { name: "lab-peer", key: "peer" };
  view.machineBusy = {};
  view.machineResults = {};
  view.handle = { focus() {} };
  view.loadMachines = async () => {};
  let task: Promise<void> | undefined;
  const cx = { notify() {}, spawn(run: (cx: any) => Promise<void>) { task = run(cx); } };
  const calls: string[][] = [];
  herdApc = async (args) => { calls.push(args); return { code: 0, stdout: "{}", stderr: "" }; };
  record = true;
  try {
    view.herd = { joined: false };
    expect(control(view.machineRow(t, machine), "st-switch-lab")).toBeUndefined();
    view.machineAction("lab", "rm", cx);
    await task;
    expect(calls).toEqual([["machine", "rm", "lab"]]);

    view.herd = { admin: true, joined: true, members: [member] };
    const shadowed = view.machineRow(t, machine);
    expect(control(shadowed, "st-m-rm-lab")).toBeUndefined();
    control(shadowed, "st-switch-lab")?.click?.(null, cx);
    await task;
    expect(calls.at(-1)).toEqual(["--json", "machine", "rm", "--ssh", "lab"]);
  } finally { record = false; herdApc = undefined; }
});

test("Escape dismisses the picker, confirm strip, and device page before closing Settings", () => {
  const view = new Settings();
  const cx = { notify() {} };
  view.handle = { focus() {} };
  view.stack = [{ key: "desktop", name: "Desktop" }];
  view.picking = "wsl";
  view.herdConfirm = "danger:machine:rm:desktop";
  overlayChanges.length = 0;

  view.dismiss(cx);
  expect(view.picking).toBeNull();
  expect(view.herdConfirm).toBeTruthy();
  expect(view.stack).toHaveLength(1);
  view.dismiss(cx);
  expect(view.herdConfirm).toBeNull();
  expect(view.stack).toHaveLength(1);
  view.dismiss(cx);
  expect(view.stack).toHaveLength(0);
  expect(overlayChanges).toEqual([]);
  view.dismiss(cx);
  expect(overlayChanges).toEqual([["close", "settings"]]);
});

test("leaving the herd requires a separate confirmation control", () => {
  const view = new Settings();
  const cx = { notify() {} };
  const actions: string[][] = [];
  const args = ["network", "leave"];
  view.herdAction = (args: string[]) => actions.push(args);
  const render = () => view.herdDanger({ blocked: "#f00" }, "Leave this herd", "Requires a new invite.", args);
  record = true;
  try {
    const first = render();
    expect(control(first, "st-herd-confirm-confirm")).toBeUndefined();
    const trigger = control(first, "st-herd-danger")!.click!;
    trigger(null, cx);
    trigger(null, cx);
    const armed = render();
    expect(control(armed, "st-herd-danger")).toBeUndefined();
    expect(actions).toEqual([]);
    const confirm = control(armed, "st-herd-confirm-confirm")!.click!;
    control(armed, "st-herd-confirm-cancel")!.click!(null, cx);
    confirm(null, cx);
    expect(actions).toEqual([]);
    trigger(null, cx);
    control(render(), "st-herd-confirm-confirm")!.click!(null, cx);
    expect(actions).toEqual([args]);
  } finally { record = false; }
});

test("broken settings.json shows a warning with the current section", async () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1280, height: 820 }) } });
  view.stack = [];
  view.section = "alerts";
  view.handle = { focus() {} };
  const cx = { notify() {} };
  record = true;
  try {
    resetDisk("{broken");
    await view.load();
    expect([...renderedItems(view.render(cx))]).toContain("settings.json has errors. Check settings.error before making changes.");
    resetDisk('{"sounds":{"enabled":false}}');
    await view.load();
    expect([...renderedItems(view.render(cx))]).not.toContain("settings.json has errors. Check settings.error before making changes.");
  } finally {
    record = false;
    Object.assign(globalThis, { window: previous });
  }
});

test("Add a machine closes Settings before opening the settings hand-off", () => {
  const view = new Settings();
  const previous = globalThis.window;
  Object.assign(globalThis, { window: { viewport_size: () => ({ width: 1280, height: 820 }) } });
  overlayChanges.length = 0;
  try {
    view.openMachineAdd("invite", { name: "lab" });
    expect(overlayChanges).toEqual([
      ["close", "settings"],
      ["open", expect.objectContaining({
        mod: "machine-add", kind: "dialog",
        props: { from: "settings", tab: "invite", herdSsh: { name: "lab" } },
      })],
    ]);
    view.openMachineAdd("ssh", undefined, { login: "lab" });
    expect(overlayChanges.at(-1)).toEqual(["open", expect.objectContaining({ mod: "machine-add", props: { from: "settings", tab: "ssh", login: "lab" } })]);
    view.openMachineAdd("ssh", undefined, { rename: "lab", target: "can@lab" });
    expect(overlayChanges.at(-1)).toEqual(["open", expect.objectContaining({ width: 460, props: { from: "settings", tab: "ssh", rename: "lab", target: "can@lab" } })]);
  } finally { Object.assign(globalThis, { window: previous }); }
});

test("every text of the interface is small, normal or big, in the interface font", async () => {
  const { Glob } = await import("bun");
  const root = new URL("../defaults/", import.meta.url).pathname, fixed: string[] = [];
  for (const file of new Glob("{mods,frame}/**/*.js").scanSync(root)) {
    const text = await Bun.file(root + file).text();
    for (const [use] of text.matchAll(/\.text_size\(\s*[\d.]+\s*\)|\.font_family\("[^"]*"\)|\.text_(xs|sm|base|lg|xl)\(\)/g)) fixed.push(`${file}: ${use}`);
  }
  expect(fixed).toEqual([]);
});
