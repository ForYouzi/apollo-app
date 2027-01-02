// Every action a person can do is in the command palette, by a clear name and with its key. This takes
// the actions from where they are (src/commands.rs, the menus, the keys files and the Mac menu bar) and
// looks each up in the palette's list. One that has no place there needs a reason in its LEFT_OUT.
import { expect, test } from "bun:test";
import { readFile } from "node:fs/promises";
import { called } from "./called";

const read = (path: string) => readFile(new URL(`../${path}`, import.meta.url), "utf8");
type Command = { name: string; args: { name: string; required: boolean }[]; about: string };
type Act = { name: string; args: Record<string, any> };

const commands: Command[] = [...(await read("src/commands.rs")).split("pub fn find")[0].matchAll(/^    cmd\("([\w.]+)", &\[(.*?)\],\s*(?:concat!\()?"((?:[^"\\]|\\.)*)/gms)]
  .map(([, name, args, about]) => ({ name, about, args: [...args.matchAll(/(req|opt)\("(\w+)"\)/g)].map(([, kind, name]) => ({ name, required: kind === "req" })) }));

// What is shown now: an agent with a name that t3 started and that started t2, in a named tab of the middle one of three spaces; and t5 in the background.
const world = {
  dark: true, platform: "linux", sort: "priority",
  spaces: [
    { id: "a", name: "docs", tabs: [] },
    { id: "b", name: "storefront", active: true, named: true, tabs: [{ id: "b1", name: "checkout", active: true, named: true }, { id: "b2", name: "2" }, { id: "b3", name: "3", title: "logs", settled: true }] },
    { id: "c", name: "api", tabs: [] }, { id: "devbox/d", name: "infra", machine: "devbox", tabs: [] },
  ] as any[],
  panes: [{ pane: "p1", tab: "b1", terminal: "t1", focused: true, agent_terminal: "t1" }, { pane: "p3", tab: "b2", terminal: "t3" }],
  agents: [
    { address: "t1", pane: "p1", tab: "b1", space: "b", agent_name: "Fix login", status: "working", pinned: false },
    { address: "t3", pane: "p3", tab: "b2", space: "b", title: "✳ Review", status: "idle" }, { address: "t2", pane: "", tab: "", space: "b", status: "idle" },
    { address: "t5", pane: "", tab: "", space: "b", background: true, agent_name: "Night run", status: "working" },
  ],
  terminals: [{ address: "t1", state: "live", parent: "t3", labels: {} }, { address: "t3", state: "live" }, { address: "t2", parent: "t1", state: "live", agent_name: "Second look" }, { address: "t5", state: "live", agent_name: "Night run" }],
  machines: [{ name: null, connected: true }, { name: "devbox", connected: true }, { name: "lab", off: true }],
  known: [{ key: "claude", name: "Claude Code", run: ["claude"], installed: true }, { key: "codex", name: "Codex", run: ["codex"], installed: false }],
  layout: { children: [{ id: "sidebar", size: { px: 268 }, fold: 56, min: 120, max: 480 }, { id: "center", type: "stack", active: "main", children: [{ id: "main", content: { tab: {} } }, { id: "changes", content: { mod: "changes" } }] },
    { id: "panel", hidden: true, children: [{ id: "body", type: "stack", active: "files", children: [{ id: "files", content: { mod: "files" } }] }] }] },
};
const here = () => { const space = world.spaces.find((s) => s.active)!; return { space, tab: space.tabs.find((t: any) => t.active)?.id, pane: "p1", terminal: "t1" }; };

let asked: Act[] = [];
const run = (name: string, args: Record<string, any> = {}) => { asked.push({ name, args }); };
// The worktree dialogs are no commands: they count by what they are for.
const openOverlay = (spec: any) => run(`${spec.mod}.${spec.props?.action}`, {});
class Element { constructor(found: any[] = []) { return new Proxy(this, { get: (_t, key) => (...args: any[]) => { if (key === "on_click") found.push(args[0]); if (key === "when" && args[0]) args[1](new Element(found)); return new Element(found); } }) as any; } }
const clicks: any[] = [], element = () => new Element(clicks);
const apollo: Record<string, any> = {
  ...Object.fromEntries(["spaces", "panes", "agents", "terminals", "machines", "layout"].map((k) => [k, () => ["agents", "terminals"].includes(k) ? called((world as any)[k]) : (world as any)[k]])),
  commands: () => commands, machineRecords: () => [], machineLabel: (name: string) => name, focused: () => ({ terminal: "t1" }),
  layouts: () => ["main", "terminals"], layoutOptions: () => ({}), themes: () => [["apollo"], ["graphite"], ["ink"], ["moss"], ["atom-one-dark"], ["paper", true]].map(([name, light]) => ({ name, light: Boolean(light) })),
  settings: () => ({ dark: world.dark }), shared: (key: string) => key === "agents.sort" ? world.sort : undefined, setShared() {}, theme: () => ({}), keys: () => [], directKey: () => null,
  window: () => ({ platform: world.platform }), win: () => ({ platform: world.platform }), props: () => ({}), run, openOverlay, closeOverlay() {}, appHome: () => "", knownAgents: async () => world.known,
  View: class {}, div: element, svg: element, image: element, h_flex: element, v_flex: element, readdir() {}, readFile() {}, exists() {}, exec() {}, apc() {}, ScrollHandle: { new: () => ({}) }, InputState: {}, Input: {},
  coreMachines: async () => [], DEFAULT_COLOR: "", PALETTE: [], markFill() {}, place: () => "",
};
// A shipped file as it is, with the functions asked for.
async function load(path: string, ...names: string[]) {
  const source = (await read(path)).replace(/^import .*;\n/gm, "").replace(/^export default /gm, "").replace(/^export /gm, "");
  return new Function(...Object.keys(apollo), `${source}\nreturn { ${names.join(", ")} };`)(...Object.values(apollo));
}
const { entries, keyOf, LEFT_OUT, BY_STATE } = await load("defaults/frame/palette/main.js", "entries", "keyOf", "LEFT_OUT", "BY_STATE");
const { items } = await load("defaults/mods/menu/main.js", "items");
const { SidebarMenu } = await load("defaults/mods/sheet-side/menus.js", "SidebarMenu");
const { NewMenu } = await load("defaults/mods/new-menu/main.js", "NewMenu");

const start = () => world.known.filter((a) => a.installed);
const list = () => entries([], start()) as any[];
// An action the way a command means it: what is shown now can be named or left out.
function plain({ name, args }: Act) {
  const now = here(), of = { id: name.startsWith("space.") ? now.space.id : now.tab, space: now.space.id, pane: now.pane, terminal: now.terminal, machine: now.space.machine ?? "" } as Record<string, any>;
  const rest = Object.entries(args ?? {}).filter(([k, v]) => v !== undefined && v !== null && of[k] !== v).sort(([a], [b]) => a < b ? -1 : 1);
  return `${name} ${JSON.stringify(Object.fromEntries(rest))}`;
}
const offered = () => new Set(list().flatMap((e) => (e.steps ? e.steps.map(([name, args]: any) => ({ name, args })) : [e.open ? { name: `worktree.${e.open.props.action}`, args: {} } : e]).map(plain)));
const missing = (acts: Act[]) => { const all = offered(); return [...new Set(acts.filter((a) => !(a.name in LEFT_OUT)).map(plain).filter((a) => !all.has(a)))]; };
// `pane.split:right`, as keys and the Mac menu bar have it.
function action(text: string): Act {
  const [, name, value] = /^([\w.]+)(?::(.*))?$/.exec(text)!, args = commands.find((c) => c.name === name)?.args ?? [];
  if (value === undefined) return { name, args: {} };
  return { name, args: { [/^\d+$/.test(value) && args.some((a) => a.name === "index") ? "index" : args[0].name]: /^\d+$/.test(value) ? Number(value) : value } };
}
const panel = world.layout.children[2] as any;
const noPlace = (all: Command[]) => {
  // Some have a place only now and then: a panel that is there can be hidden, and a terminal whose folder is gone waits for a start.
  // An agent that no other one started goes to the background, not back to that one.
  const terminal = world.terminals[0] as any;
  const two = (world.spaces as any[]).slice(0, 2); // A space on several machines has parts that can be taken out.
  const everything = [true, false].flatMap((usual) => { for (const part of two) part.group = usual ? null : "g-1"; panel.hidden = usual; terminal.waiting = !usual; terminal.parent = usual ? "t3" : null; return list(); });
  for (const part of two) delete part.group; panel.hidden = true; delete terminal.waiting; terminal.parent = "t3";
  const names = new Set(everything.flatMap((e) => [e.name, ...(e.steps ?? []).map(([name]: any) => name)]));
  return all.map((c) => c.name).filter((name) => !names.has(name) && !(name in LEFT_OUT));
};

test("every command is in the palette, or has a reason not to be", () => {
  expect(commands.length).toBeGreaterThan(90);
  world.platform = "macos";
  const mac = new Set(noPlace(commands));
  world.platform = "linux";
  expect(noPlace(commands).filter((name) => mac.has(name))).toEqual([]);
  // A new one fails until it has a place.
  expect(noPlace([...commands, { name: "tab.fly", about: "Fly.", args: [{ name: "id", required: true }] }])).toContain("tab.fly");
  // By a name that somebody chose, not one made of the command.
  expect(list().filter((e) => commands.some((c) => c.name === e.name && c.about === e.words)).map((e) => e.name)).toEqual([]);
  const titles = list().map((e) => e.title);
  expect(titles.filter((title, i) => titles.indexOf(title) !== i)).toEqual([]);
  expect(titles).toContain("Bring back tab: logs");
});

test("a reason is given only for what is not there", () => {
  const names = new Set(list().map((e) => e.name));
  for (const [name, why] of Object.entries(LEFT_OUT)) {
    expect([name, commands.some((c) => c.name === name), names.has(name), String(why).length > 5]).toEqual([name, true, false, true]);
  }
  for (const name of BY_STATE) expect([name, commands.some((c) => c.name === name), name in LEFT_OUT]).toEqual([name, true, false]);
});

const menus: Record<string, () => void> = {
  "a pane": () => fromMenu("pane", { pane: "p1", terminal: "t1" }),
  // With another one beside it, which a step needs.
  "moving a pane": () => { const all = world.panes as any[]; all.push({ ...all.find((p) => p.pane === "p1"), pane: "beside" }); fromMenu("move", { pane: "p1" }); all.pop(); },
  "a tab": () => fromMenu("tab", { id: here().tab, space: here().space.id }),
  "a space": () => { fromMenu("space", { id: here().space.id }, "linked"); fromSidebar("space"); },
  "an agent": () => fromMenu("agent", { terminal: "t1" }),
  "a helper": () => fromMenu("helper", { terminal: "t2" }),
  "one in the background": () => fromMenu("agent", { terminal: "t5" }),
  "a machine": () => { for (const machine of [null, "devbox", "lab"]) fromMenu("machine", { machine }); fromSidebar("machines"); },
  "nothing": () => fromMenu("global", {}),
  "the + button": () => {
    clicks.length = 0;
    const menu = Object.assign(new NewMenu(), { agents: world.known, handle: {}, machine: here().space.machine ?? null });
    menu.render();
    for (const click of clicks) (click as any)({}, { spawn() {}, notify() {} });
  },
};
const fromMenu = (tab: string, target: any, git?: string) => { for (const [, name, args] of items({ tab, target }, git)) if (name !== "menu") name === "worktree" ? openOverlay({ mod: "worktree", props: args }) : run(name, args); };
const fromSidebar = (menu: string) => {
  const it = Object.assign(Object.create(SidebarMenu.prototype), { options: { menu, space: here().space.id }, git: "linked" });
  for (const item of menu === "space" ? it.spaceItems() : it.machines()) item.action();
};

test("the grouping menu has what there is, with what is chosen", () => {
  const items = () => (Object.assign(Object.create(SidebarMenu.prototype), { options: { menu: "group" } }) as any).groupItems() as any[];
  expect(items().map((i) => [i.label, i.checked])).toEqual([["Machine", true], ["Space", false], ["Priority", true], ["Grouped by space", false]]);
  asked = [];
  for (const item of items()) item.action();
  expect(asked.map((a) => [a.name, a.args.by])).toEqual([["sidebar.group", "machine"], ["sidebar.group", "space"], ["agent.sort", "priority"], ["agent.sort", "space"]]);
});

test("what the menus do is in the palette", () => {
  const all = (where: string) => { for (const [of, open] of Object.entries(menus)) { asked = []; open(); expect(asked.length).toBeGreaterThan(1); expect([where, of, missing(asked)]).toEqual([where, of, []]); } };
  all("here");
  (world.terminals[0] as any).parent = null;
  all("with an agent that no other one started");
  (world.terminals[0] as any).parent = "t3";
  const [space] = world.spaces.splice(1, 1, { id: "devbox/b", name: "there", machine: "devbox", active: true, tabs: [{ id: "devbox/b1", active: true, name: "1" }] });
  all("on another machine");
  world.spaces.splice(1, 1, space);
});

test("a pane that is alone in its tab has a way to a tab of its own only when it runs on another machine", () => {
  const titles = (more: object[]) => { world.panes.push(...more as any[]); const found = items({ tab: "move", target: { pane: "p9" } }).map(([title]: any) => title); world.panes.splice(-more.length); return found; };
  const here = { pane: "p9", tab: "b3", terminal: "t9" }, there = { ...here, terminal: "devbox/t9" }, of = { ...here, tab: "devbox/d1", terminal: "devbox/t9" };
  (world.spaces.at(-1) as any).tabs = [{ id: "devbox/d1" }];
  expect([here, there, of, { ...of, terminal: "t9" }, { ...here, terminal: null }].map((pane) => titles([pane]).includes("To a new tab"))).toEqual([false, true, false, true, false]);
  expect(titles([there])).toEqual(["To a new tab", "To another tab…"]);
  expect(titles([here, { ...here, pane: "p8" }])).toContain("To a new tab");
  (world.spaces.at(-1) as any).tabs = [];
});

test("what a key does is in the palette, with that key", async () => {
  for (const [file, platform] of [["defaults/keys.json", "linux"], ["defaults/keys.macos.json", "macos"]]) {
    world.platform = platform;
    const sections: Record<string, Record<string, string>> = JSON.parse(await read(file));
    const bound = Object.entries(sections).flatMap(([section, keys]) => Object.entries(keys).map(([keys, action]) => ({ section, keys, action }))).filter((b) => !b.action.startsWith("send:"));
    expect([file, missing(bound.map((b) => action(b.action)))]).toEqual([file, []]);
    const all = list();
    for (const { action: text } of bound) {
      const { name, args } = action(text);
      if (name in LEFT_OUT) continue;
      const entry = all.find((e) => e.name === name && plain(e) === plain({ name, args }));
      expect([text, bound.filter((b) => b.action === text).some((b) => b.keys === keyOf(entry, bound))]).toEqual([text, true]);
    }
  }
  world.platform = "linux";
});

test("what the Mac menu bar does is in the palette", async () => {
  world.platform = "macos";
  const source = (await read("src/macos.rs")).split("pub(crate) fn menus(")[1].split("#[cfg(test)]")[0];
  const acts = [...source.matchAll(/(?:, |ShellAction::new\()"([a-z_]+\.[a-z_]+(?::\w+)?)"\)/g)].map(([, text]) => action(text));
  expect(acts.length).toBeGreaterThan(30);
  expect(missing(acts)).toEqual([]);
  world.platform = "linux";
});

test("a key that needs another one before it is shown in the palette only", async () => {
  const split = list().find((e) => e.title === "Split right"), key = (...keys: string[]) => keyOf(split, keys.map((keys) => ({ section: "global", keys, action: "pane.split:right" })));
  expect(key("ctrl-b %")).toBe("ctrl-b %");
  expect(key("ctrl-b %", "ctrl-shift-o")).toBe("ctrl-shift-o");
  const empty = list().find((e) => e.name === "terminal.clear");
  expect(keyOf(empty, [{ section: "terminal", keys: "cmd-k", action: "terminal.clear" }])).toBe("cmd-k");
  // The rest of the window asks `directKey`, which leaves such a key out (src/keys.rs). Only the lists of keys have them all.
  const files = [...new Bun.Glob("defaults/{mods,frame}/**/*.js").scanSync(new URL("..", import.meta.url).pathname)];
  const all = [];
  for (const file of files) if (/^import .*\bkeys\b.*from "apollo"/m.test(await read(file))) all.push(file);
  expect(all.sort()).toEqual(["defaults/frame/palette/main.js", "defaults/mods/help/main.js"]);
});
