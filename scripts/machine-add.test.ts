import { expect, test } from "bun:test";
import { chmod, mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";

const { address, FIND_CORE } = await import("../defaults/mods/machine-add/questions.js");
const source = (await readFile(new URL("../defaults/mods/machine-add/main.js", import.meta.url), "utf8"))
  .replace("export function surfaces", "function surfaces");

// The dialog around a setup; the setup itself is in machine-setup.test.ts.
function setup(answers: (args: string[]) => string = () => "Darwin\n/remote/apollo-core\n") {
  const heard = { asked: 0, records: null as any };
  const opened: any[] = [], closed: string[] = [], probes: unknown[] = [], machines: any[] = [];
  const timers: ((cx: any) => void)[] = [], tasks: Promise<unknown>[] = [];
  let live: any[] = [];
  class Setup {
    step: any = { at: "connecting" };
    checks = 0; ticks = 0; cancelled = false;
    login: boolean; changed: () => void;
    constructor(public target: string, options: any) { this.login = options.login; this.changed = options.changed; opened.push(this); }
    async start() {}
    async tick() { this.ticks++; }
    async check() { this.checks++; }
  }
  const isInstall = (t: any) => t.argv.includes("--install");
  class SetupBox {
    arrivals = 0;
    constructor(public setup: any, public owner: any) {}
    arrived() { this.arrivals++; }
    async close() { this.setup.cancelled = true; }
  }
  const values = {
    View: class {}, div() {}, svg() {}, v_flex() {}, h_flex() {}, Scrollbar: {}, iconButton() {}, quietButton() {}, HerdAdd: class {}, isInstall, Setup, SetupBox, address, RenameMachine: class {},
    InputState: { new: () => ({ on() {}, focus() {}, set_value() {} }) }, Input: {}, settings: () => ({ zoom: 1 }), terminals: () => live,
    home: () => "/home/test", readTextFile: async () => null, shared: () => false,
    theme() {}, props: () => ({ tab: "ssh", overlay: "add" }), closeOverlay: (id: string) => closed.push(id), run() {},
    machineRecords: () => heard.records, exec: async (_cmd: string, args: string[], options: any) => { probes.push(options.on); return { stdout: answers(args) }; }, FIND_CORE,
    apc: async () => { heard.asked++; return { code: 0, stdout: JSON.stringify({ machines }) }; },
  };
  const MachineAdd = new Function(...Object.keys(values), source.replace(/^import .*;\n/gm, "").replace("export default class MachineAdd", "return class MachineAdd"))(...Object.values(values));
  const view = new MachineAdd();
  const cx = {
    notify() {}, stop_propagation() {}, focus_handle: () => ({ focus() {} }), spawn(fn: any) { tasks.push(Promise.resolve(fn(cx))); },
    timer: { after() {}, every(_ms: number, fn: any) { timers.push(fn); return { cancel() { timers.splice(timers.indexOf(fn), 1); } }; } },
  };
  view.init({}, cx);
  const settled = async () => { while (tasks.length) await Promise.all(tasks.splice(0)); };
  return { view, cx, heard, opened, closed, probes, machines, settled, install(t: any) { live = [t]; },
    async poll(times = 1) { for (let i = 0; i < times; i++) { [...timers].forEach((fn) => fn(cx)); await settled(); } } };
}

test("Add sets up what was typed, in the list's place, one machine at a time", async () => {
  const s = setup();
  s.view.add(" ssh -p 2222 sam@lisbon ", s.cx);
  expect(s.opened.map((o) => [o.target, o.login])).toEqual([["sam@lisbon:2222", false]]);
  s.view.add("other", s.cx);
  expect(s.opened.length).toBe(1);
  await s.poll(4);
  expect(s.opened[0].ticks).toBe(2);
});

test("an ssh command Apollo cannot read says so and connects to nothing", () => {
  const s = setup();
  s.view.add("ssh -i key sam@lisbon", s.cx);
  expect(s.opened).toEqual([]);
  expect(s.view.problem).toContain("~/.ssh/config");
});

test("Esc and back leave the setup for the list, × closes, and both end it", async () => {
  const back = setup();
  back.view.add("lisbon", back.cx);
  back.view.key({ key: "escape" }, back.cx);
  expect(back.view.box).toBeNull();
  expect(back.opened[0].cancelled).toBe(true);
  expect(back.closed).toEqual([]);
  back.view.key({ key: "escape" }, back.cx);
  expect(back.closed).toEqual(["add"]);
  const closing = setup();
  closing.view.add("lisbon", closing.cx);
  closing.view.dismiss(closing.cx);
  expect(closing.closed).toEqual(["add"]);
  await closing.view.close();
  expect(closing.opened[0].cancelled).toBe(true);
});

test("signing in again has no list to go back to", () => {
  const s = setup();
  s.view.open("lisbon", true, s.cx);
  s.view.key({ key: "escape" }, s.cx);
  expect(s.closed).toEqual(["add"]);
});

test("a machine that is ready is listed, and a Mac is asked for its folders", async () => {
  const s = setup();
  s.view.add("sam@lisbon", s.cx);
  s.machines.push({ target: "sam@lisbon", name: "lisbon" }, { target: "sam@porto", name: "porto", state: "disconnected" });
  s.opened[0].step = { at: "ready", name: "lisbon" };
  s.opened[0].changed();
  await s.poll();
  expect(s.view.isAdded("sam@lisbon")).toBe(true);
  expect(s.view.isAdded("sam@porto")).toBe(false); // Add connects it again.
  expect(s.view.macs.lisbon).toEqual({ name: "lisbon", core: "/remote/apollo-core" });
  expect(s.probes).toEqual(["lisbon"]);
  expect(s.opened[0].checks).toBe(1); // Added in another terminal meanwhile: the setup looks for it.
});

test("the list asks apollo-core again only when it told of a change", async () => {
  const s = setup();
  s.view.add("sam@lisbon", s.cx);
  await s.poll(9);
  const before = s.heard.asked;
  await s.poll(9);
  expect([s.heard.asked, s.view.added.length]).toEqual([before, 0]);
  s.machines.push({ target: "sam@lisbon", name: "lisbon", state: "connected" });
  s.heard.records = [...s.machines];
  await s.poll(9);
  expect([s.heard.asked, s.view.added.length]).toEqual([before + 1, 1]);
});

test.skipIf(process.platform === "win32")("a machine's apollo-core is found by either name, and another program called apc is none", async () => {
  const home = await mkdtemp(join(tmpdir(), "apollo core "));
  const program = async (path: string, says: string, code = 0) => {
    await mkdir(join(home, path, ".."), { recursive: true });
    await writeFile(join(home, path), `#!/bin/sh\necho '${says}'\nexit ${code}\n`);
    await chmod(join(home, path), 0o755);
  };
  const asked = async () => {
    const s = setup((args) => Bun.spawnSync(["sh", ...args], { env: { HOME: home, PATH: `${home}/bin:/usr/bin:/bin` } }).stdout.toString().replace(/^.*\n/, "Darwin\n"));
    s.view.added = [{ name: "lisbon" }];
    await s.view.checkMac("lisbon");
    return s.view.macs.lisbon.core.replace(home, "~");
  };
  try {
    expect(await asked()).toBe("~/.local/bin/apollo-core"); // None: where the installer puts it.
    await program("bin/apc", "APC PDU 1.2.3");
    expect(await asked()).toBe("~/.local/bin/apollo-core");
    for (const [says, code] of [["apollo-core 0.1.0", 1], ["apollo-core", 0], ["apollo-core 0.1", 0], ["apollo-core x.y.z", 0], ["apollo-core 0.1.0 tools", 0], ["my apollo-core 0.1.0", 0], ["apollo-core 0.1.0\nmore", 0]] as const) {
      await program("bin/apc", says, code);
      expect([says, await asked()]).toEqual([says, "~/.local/bin/apollo-core"]);
    }
    await program(".local/bin/apc", "apollo-core 0.1.0-rc.1");
    expect(await asked()).toBe("~/.local/bin/apc");
    await program("bin/apc", "apollo-core 0.1.0");
    expect(await asked()).toBe("~/bin/apc");
    await program(".local/bin/apollo-core", "apollo-core 0.1.0");
    expect(await asked()).toBe("~/.local/bin/apollo-core");
  } finally { await rm(home, { recursive: true, force: true }); }
});

test("a machine whose install goes on without the dialog says so in the list", () => {
  const s = setup();
  s.install({ state: "live", labels: { "apollo.machine": "devbox" }, argv: ["apollo-core", "machine", "add", "--install"] });
  expect(s.view.installing("devbox")).toBe(true);
  expect(s.view.installing("build")).toBe(false);
});

// The ssh config reading with real files and a real sh, started the way Apollo
// starts programs, so a Windows home (C:\Users\...) behaves as it does there.
async function hostsUnder(prefix: string) {
  const home = await mkdtemp(join(tmpdir(), prefix));
  try {
    await mkdir(join(home, ".ssh", "config.d"), { recursive: true });
    const config = "Include config.d/*\nHost direct\n";
    await writeFile(join(home, ".ssh", "config"), config);
    await writeFile(join(home, ".ssh", "config.d", "a-work"), "Host work\n  HostName 10.0.0.1\n");
    await writeFile(join(home, ".ssh", "config.d", "b-lab"), "Host lab\n");
    const values = {
      View: class {}, div() {}, svg() {}, TextView: {}, v_flex() {}, h_flex() {}, InputState: {}, Input: {},
      apc() {}, theme() {}, props: () => ({ tab: "ssh" }), closeOverlay() {}, openOverlay() {},
      home: () => home,
      readTextFile: (file: string) => readFile(file, "utf8"),
      exec: async (program: string, args: string[]) => {
        const p = Bun.spawnSync([program, ...args]);
        return { code: p.exitCode, stdout: p.stdout.toString(), stderr: p.stderr.toString() };
      },
    };
    const body = source.replace(/^import .*;\r?\n/gm, "").replace("export default class MachineAdd", "class MachineAdd");
    const parseConfig = new Function(...Object.keys(values), `${body}; return parseConfig;`)(...Object.values(values));
    return (await parseConfig(config)).map((h: any) => [h.alias, h.hostname]);
  } finally {
    await rm(home, { recursive: true, force: true });
  }
}

test("every file a wildcard Include matches is listed", async () => {
  expect(await hostsUnder("apollo-ssh-")).toEqual([["work", "10.0.0.1"], ["lab", null], ["direct", null]]);
});

test("a wildcard Include is listed under a home with a space", async () => {
  expect(await hostsUnder("apollo ssh ")).toEqual([["work", "10.0.0.1"], ["lab", null], ["direct", null]]);
});

const herdSource = await readFile(new URL("../defaults/mods/machine-add/herd.js", import.meta.url), "utf8");

// `there`: what looks for apollo-core on another machine, answered as that machine does.
function herdSetup(respond: (args: string[], options: { on?: string }) => unknown, status: Record<string, unknown> = { joined: true, admin: true },
  there: (program: string, args: string[]) => any = (program) => program === "sh" && { code: 0, stdout: "/home/sam/.local/bin/apollo-core\n" }) {
  const programs: string[] = [];
  const calls: string[][] = [];
  const closed: string[] = [];
  const returned: unknown[][] = [];
  const saved = new Map();
  const tasks: Promise<void>[] = [];
  const timers: ((cx: any) => void)[] = [];
  const buttons = new Map<string, () => void>();
  const polygons: number[][][] = [];
  let visible = true;
  const cx = {
    notify() {}, stop_propagation() {}, write_to_clipboard(_value: string) {},
    open_url() {},
    spawn(task: (cx: any) => Promise<void>) { tasks.push(task(cx)); },
    timer: { every(_ms: number, tick: (cx: any) => void) { timers.push(tick); } },
  };
  function element() {
    let id = "";
    const el: any = new Proxy({}, {
      get: (_, method) => {
        if (method === "id") return (value: string) => { id = value; return el; };
        if (method === "on_click") return (click: any) => { buttons.set(id, () => click(null, cx)); return el; };
        if (method === "when") return (show: boolean, build: any) => show ? build(el) : el;
        return () => el;
      },
    });
    return el;
  }
  const values = {
    View: class {}, div: element, h_flex: element, v_flex: element, svg: element,
    PathBuilder: { fill: () => ({ add_polygon: (points: number[][]) => polygons.push(points), build: () => polygons }) },
    Input: { new: element },
    InputState: { new: () => {
      let value = "";
      return { on() {}, set_value(next: string) { value = next; }, value: () => value };
    } },
    setShared: (key: string, value: unknown) => saved.set(key, value),
    window: () => ({ visible }),
    FIND_CORE,
    exec: async (program: string, all: string[], options: { on?: string }) => {
      const [_, ...args] = all;
      if (options.on) {
        const found = await there(program, all);
        if (found) return found;
        programs.push(program);
      }
      calls.push(args);
      const data = await (args.join(" ") === "network status" ? status
        : args.join(" ") === "server status" ? { core: { name: "desktop" } }
          : respond(args, options));
      return { code: (data as any)?.error ? 1 : 0, stdout: JSON.stringify(data) };
    },
  };
  const HerdAdd = new Function(...Object.keys(values), herdSource.replace(/^import .*;\n/gm, "").replace("export class HerdAdd", "return class HerdAdd"))(...Object.values(values));
  const MachineAdd = new Function("View", "props", "closeOverlay", "run", source.replace(/^import .*;\n/gm, "").replace("export default class MachineAdd", "return class MachineAdd"))(
    values.View, () => ({ overlay: "add" }), (id: string) => closed.push(id),
    (command: string, args: unknown) => returned.push([command, args]),
  );
  const view = new MachineAdd();
  view.herd = new HerdAdd(view, {}, cx);
  async function settled() {
    while (tasks.length) await Promise.all(tasks.splice(0));
  }
  return { view, herd: view.herd, calls, programs, closed, returned, saved, cx, buttons, polygons, settled,
    setVisible(value: boolean) { visible = value; },
    tick() { timers.forEach(timer => timer(cx)); },
  };
}

const fullInvite = { id: "full", token: "apollo-invite/1:full", expires_at: 4_000_000_000, admin: true };
const herdTheme = { muted: "#ccc", accent: "#abc", foreground: "#eee" };

test("dismissing waits for a slow invite to be created and cancels it before closing", async () => {
  const creation = Promise.withResolvers<typeof fullInvite>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup(args => {
    if (args.length === 1) { started.resolve(); return creation.promise; }
    return { cancelled: 1 };
  });
  await started.promise;
  screen.view.key({ key: "escape" }, screen.cx);
  expect(screen.closed).toEqual([]);
  expect(screen.calls).toEqual([["network", "status"], ["invite"]]);
  creation.resolve(fullInvite);
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["invite", "--cancel", "full"]);
  expect(screen.closed).toEqual(["add"]);
});

test("an invite that could not be cancelled stays on screen and says so, once", async () => {
  for (const close of ["herd-invite-cancel", "escape"]) {
    let fails = true;
    const screen = herdSetup(args => args.length === 1 ? fullInvite : fails ? { error: { message: "no answer" } } : { cancelled: 1 });
    screen.view.tab = "herd";
    await screen.settled();
    const leave = () => {
      screen.herd.inviteSheet(herdTheme);
      if (close === "escape") screen.view.key({ key: "escape" }, screen.cx); else screen.buttons.get(close)!();
    };
    leave();
    await screen.settled();
    expect(screen.closed).toEqual([]);
    expect(screen.herd.error).toBe("The invite was not cancelled and still works: no answer");
    expect([screen.herd.ticket.id, screen.view.dismissing]).toEqual(["full", false]);
    if (close === "escape") fails = false; // The person can always leave, and it is tried again.
    leave();
    await screen.settled();
    expect(screen.calls.filter(args => args[1] === "--cancel")).toHaveLength(2);
    expect(screen.closed).toEqual(["add"]);
  }
});

test("every invite that could not be cancelled is told of once", async () => {
  let made = 0, cancels = true;
  const screen = herdSetup(args => args.length === 1 ? { ...fullInvite, id: "i" + ++made } : args[1] === "--cancel" ? cancels ? { cancelled: 1 } : { error: { message: "no answer" } } : {});
  screen.view.tab = "herd";
  await screen.settled();
  const leave = async () => { screen.view.key({ key: "escape" }, screen.cx); await screen.settled(); };
  cancels = false;
  await leave();
  expect(screen.closed).toEqual([]);
  cancels = true;
  screen.herd.invite(screen.cx);
  await screen.settled();
  expect([screen.herd.ticket.id, screen.herd.error]).toEqual(["i2", null]);
  cancels = false;
  await leave();
  expect([screen.closed, screen.herd.error]).toEqual([[], "The invite was not cancelled and still works: no answer"]);
  await leave();
  expect(screen.closed).toEqual(["add"]);
});

test("nothing follows an invite that was closed while it was renewed", async () => {
  const first = Promise.withResolvers<unknown>();
  let cancels = 0;
  const screen = herdSetup(args => args.length === 1 || args[1] === "--no-admin" ? fullInvite : args[1] === "--cancel" ? ++cancels === 1 ? first.promise : { error: { message: "no answer" } } : {});
  screen.view.tab = "herd";
  await screen.settled();
  screen.herd.invite(screen.cx, true);
  screen.view.key({ key: "escape" }, screen.cx);
  while (screen.view.dismissing) await new Promise(done => setTimeout(done));
  first.resolve({ cancelled: 1 });
  await screen.settled();
  expect(screen.calls.filter(args => args[0] === "invite" && args[1] !== "--cancel")).toHaveLength(1);
  expect([screen.herd.ticket, screen.herd.error, screen.herd.busy]).toEqual([null, null, false]);
});

test("an invite made while the dialog closes is shown when it could not be cancelled", async () => {
  const creation = Promise.withResolvers<typeof fullInvite>(), started = Promise.withResolvers<void>();
  const screen = herdSetup(args => {
    if (args.length > 1) return { error: { message: "no answer" } };
    started.resolve();
    return creation.promise;
  });
  screen.view.tab = "ssh";
  screen.view.input = { blur() {} };
  screen.view.handle = { focus() {} };
  await started.promise;
  screen.view.key({ key: "escape" }, screen.cx);
  creation.resolve({ ...fullInvite, qr_svg: '<svg viewBox="0 0 48 48"><path fill="black" d="M4 5h1v1h-1z"/></svg>' } as any);
  await screen.settled();
  expect([screen.closed, screen.view.tab, screen.herd.ticket.qr?.side]).toEqual([[], "herd", 192]);
});

test("dismissing waits for the temporary SSH add and removes it without joining", async () => {
  const adding = Promise.withResolvers<{ name: string }>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup(args => {
    if (args.length === 1) return fullInvite;
    if (args[1] === "add") { started.resolve(); return adding.promise; }
    return {};
  });
  await screen.settled();
  screen.herd.invite(screen.cx, false, { name: "lab", target: "lab" });
  await started.promise;
  screen.view.key({ key: "escape" }, screen.cx);
  expect(screen.closed).toEqual([]);
  expect(screen.calls).not.toContainEqual(["machine", "rm", "--ssh", "herd-setup-full"]);
  adding.resolve({ name: "herd-setup-full" });
  await screen.settled();
  expect(screen.calls.filter(args => args[0] === "machine")).toEqual([
    ["machine", "add", "--hidden", "--name", "herd-setup-full", "--", "lab"],
    ["machine", "rm", "--ssh", "herd-setup-full"],
  ]);
  expect(screen.calls.some(args => args[0] === "join")).toBe(false);
  expect(screen.closed).toEqual(["add"]);
});

test("failed SSH joining removes the temporary route and retains a copyable fallback", async () => {
  const screen = herdSetup((args, options) => {
    if (args.length === 1) return fullInvite;
    if (args[0] === "join") {
      expect(options.on).toBe("herd-setup-full");
      return { error: { message: "unreachable" } };
    }
    return {};
  });
  await screen.settled();
  screen.herd.invite(screen.cx, false, { name: "lab", target: "lab" });
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["machine", "rm", "--ssh", "herd-setup-full"]);
  screen.herd.inviteSheet(herdTheme);
  let copied = "";
  screen.cx.write_to_clipboard = (value: string) => { copied = value; };
  screen.buttons.get("herd-copy")?.();
  expect(copied).toBe("apc join apollo-invite/1:full --name lab");
});

test("joining over SSH runs the apollo-core that is on the machine, on Windows too, or none", async () => {
  const joined = async (there: (program: string, args: string[]) => any) => {
    const screen = herdSetup(args => args.length === 1 ? fullInvite : {}, undefined, there);
    await screen.settled();
    screen.herd.invite(screen.cx, false, { name: "lab", target: "lab", existing: true });
    await screen.settled();
    return [screen.programs, screen.calls.some(args => args[0] === "join"), screen.herd.sshFallback ?? null];
  };
  expect(await joined(program => program === "sh" && { code: 0, stdout: "/opt/my tools/apc\n" })).toEqual([["/opt/my tools/apc"], true, null]);
  // Only one whole path is an answer.
  for (const stdout of ["\n", "apc\n", "./apc\n", "Welcome!\n/opt/apc\n", "/opt/apc\n/opt/apc\n", "/opt/apc"]) expect([stdout, await joined(() => ({ code: 0, stdout }))]).toEqual([stdout, [[], false, "lab"]]);
  expect(await joined(() => ({ code: 1, stdout: "/opt/apc\n" }))).toEqual([[], false, "lab"]);
  const folder = "C:\\Users\\Sam S\\AppData\\Local\\Programs\\apollo-core\\";
  const windows = (own: string, says: any = {}) => (program: string, args: string[]) => {
    if (program === "sh") throw new Error("cannot start sh: not found");
    if (program === "cmd") return { code: 0, stdout: "C:\\Users\\Sam S\\AppData\\Local\r\n", ...says.folder };
    if (args[0] !== "--version") return null;
    if (program !== folder + own) throw new Error("cannot start " + program);
    return { code: 0, stdout: "apollo-core 0.1.0\r\n", ...says.version };
  };
  for (const own of ["apollo-core.exe", "apc.exe"]) expect(await joined(windows(own))).toEqual([[folder + own], true, null]);
  expect(await joined(windows("other.exe"))).toEqual([[], false, "lab"]);
  for (const says of [{ version: { code: 1 } }, { version: { stdout: "apollo-core 0.1.0 of another kind\r\n" } }, { version: { stdout: "apollo-core 0.1.0\r\nmore\r\n" } }, { folder: { code: 1 } }, { folder: { stdout: "%LOCALAPPDATA%\r\n" } }])
    expect([says, await joined(windows("apollo-core.exe", says))]).toEqual([says, [[], false, "lab"]]);
});

test("a cancelled invite is not used any more, also when cancelling did not work", async () => {
  const reached = Promise.withResolvers<void>(), goesOn = Promise.withResolvers<void>();
  let cancels = true; // The first one, which this dialog opens with.
  const screen = herdSetup(args => args.length === 1 ? fullInvite : args[1] === "--cancel" ? cancels ? {} : { error: { message: "no answer" } } : {}, undefined,
    async program => { if (program !== "sh") return null; reached.resolve(); await goesOn.promise; return { code: 0, stdout: "/opt/apollo-core\n" }; });
  screen.view.tab = "herd";
  await screen.settled();
  screen.herd.invite(screen.cx, false, { name: "lab", target: "lab", existing: true });
  await reached.promise;
  cancels = false;
  screen.view.key({ key: "escape" }, screen.cx);
  while (screen.view.dismissing) await new Promise(done => setTimeout(done));
  goesOn.resolve(); // The dialog is back with its error before the look at the machine ends.
  await screen.settled();
  expect(screen.calls.some(args => args[0] === "join")).toBe(false);
  expect([screen.closed, screen.herd.sshFallback, screen.herd.error]).toEqual([[], null, "The invite was not cancelled and still works: no answer"]);
});

test("a limited invite replaces the old code and pauses polling while hidden", async () => {
  const screen = herdSetup(args => args[0] === "invite" && args.length === 1 ? {
    ...fullInvite, qr_svg: '<svg viewBox="0 0 48 48"><path fill="black" d="M4 5h1v1h-1z"/></svg>',
  } : args[1] === "--no-admin" ? { ...fullInvite, id: "limited", admin: false } : { invites: [] });
  await screen.settled();
  expect(screen.polygons).toEqual([[[16, 20], [20, 20], [20, 24], [16, 24]]]);
  screen.herd.scope.add("local-key");
  screen.herd.expiry = "2h";
  screen.herd.limited = true;
  // The replaced code must be cancelled before the next one is minted.
  screen.herd.invite(screen.cx, true);
  await screen.settled();
  expect(screen.calls.slice(-2)).toEqual([
    ["invite", "--cancel", "full"], ["invite", "--no-admin", "--outbound", "local-key", "--ttl", "2h"],
  ]);
  screen.setVisible(false);
  screen.tick();
  expect(screen.calls.at(-1)?.[1]).toBe("--no-admin");
  screen.setVisible(true);
  screen.tick();
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["invite", "--list"]);
});

test("non-admin members dismiss discovery without starting the invite or reading the hostname", async () => {
  const screen = herdSetup(() => { throw new Error("unexpected command"); }, { joined: true, admin: false });
  await screen.settled();
  screen.herd.overview(herdTheme);
  expect(screen.buttons.has("herd-invite")).toBe(false);
  screen.herd.invite(screen.cx);
  expect(screen.calls).toEqual([["network", "status"]]);
  expect(screen.saved.get("herd.discoveryDismissed")).toBe(true);
});

test("failed login cancellation clears the pending approval and permits another login", async () => {
  const wait = Promise.withResolvers<unknown>();
  const waiting = Promise.withResolvers<void>();
  const screen = herdSetup(args => {
    if (args[2] === "start") return { url: "http://127.0.0.1/approve", user_code: "TEST" };
    if (args[2] === "wait") { waiting.resolve(); return wait.promise; }
    return { error: { message: "no pending login" } };
  }, { joined: false, admin: false, login_configured: true });
  await screen.settled();
  expect(screen.herd.startName.value()).toBe("desktop");
  screen.herd.login(screen.cx);
  await waiting.promise;
  screen.herd.cancelApproval(screen.cx);
  wait.resolve({ error: { message: "cancelled" } });
  await screen.settled();
  expect(screen.herd.loginPending).toBe(false);
  expect(screen.herd.approval).toBeNull();
  expect(screen.herd.error).toBe("no pending login");
});

test("signing in starts only when apollo-core was given an address", async () => {
  const screen = herdSetup(() => { throw new Error("unexpected command"); }, { joined: false, admin: false, login_configured: false });
  await screen.settled();
  screen.herd.login(screen.cx);
  await screen.settled();
  expect(screen.calls.some(args => args[1] === "login")).toBe(false);
  expect([Boolean(screen.herd.loginPending), screen.herd.error]).toEqual([false, "Signing in needs an address. Set cloud_url in apollo-core's config, then open this again."]);
});

test("an invite joins, and one of another program is refused before apollo-core is asked", async () => {
  const screen = herdSetup(() => ({ joined: true }), { joined: false, admin: false });
  await screen.settled();
  for (const other of ["other-invite/2:abc", "apc join other-invite/2:abc", "hello"]) {
    screen.herd.code.set_value(other);
    screen.herd.join(screen.cx);
    expect(screen.herd.error).toStartWith("This is not an invite of Apollo.");
  }
  await screen.settled();
  expect(screen.calls.some(args => args[0] === "join")).toBe(false);
  screen.herd.code.set_value(" apc join apollo-invite/1:abc_-9 --name lab ");
  screen.herd.join(screen.cx);
  await screen.settled();
  expect(screen.calls.at(-1)).toEqual(["join", "--name", "desktop", "--", "apollo-invite/1:abc_-9"]);
  expect([screen.herd.error, screen.closed]).toEqual([null, ["add"]]);
});

test("Escape from the Settings hand-off cancels the invite and returns to Your herd", async () => {
  const cancelled = Promise.withResolvers<{ cancelled: number }>();
  const started = Promise.withResolvers<void>();
  const screen = herdSetup(args => {
    if (args.length === 1) return fullInvite;
    started.resolve();
    return cancelled.promise;
  });
  screen.view.fromSettings = true;
  await screen.settled();
  screen.view.key({ key: "escape" }, screen.cx);
  await started.promise;
  expect(screen.calls.at(-1)).toEqual(["invite", "--cancel", "full"]);
  expect(screen.closed).toEqual([]);
  expect(screen.returned).toEqual([]);
  cancelled.resolve({ cancelled: 1 });
  await screen.settled();
  expect(screen.closed).toEqual(["add"]);
  expect(screen.returned).toEqual([["app.settings", { section: "machines" }]]);
});

test("Rename opens on the name alone, and says why one is not taken", async () => {
  const calls: string[][] = [], events: Record<string, (e: any, cx: any) => void> = {};
  let typed = "lisbon", answer: any = { code: 0, stdout: "{}" }, focused = 0, closed = 0, names: any = {};
  const ran: unknown[] = [];
  const src = (await readFile(new URL("../defaults/mods/machine-add/rename.js", import.meta.url), "utf8")).replace(/^import .*;\n/gm, "").replace(/^export /gm, "");
  const inputs = { InputState: { new: () => ({ on(e: string, fn: any) { events[e] = fn; }, value: () => typed, set_selected_range() {}, focus() { focused++; } }) },
    apc: async (args: string[]) => { calls.push(args); return answer; }, machineLabel: (name: string) => names[name] ?? name,
    shared: () => names, setShared: (_key: string, value: any) => { names = value; }, run: (...args: unknown[]) => ran.push(args) };
  const RenameMachine = new Function(...Object.keys(inputs), `${src}; return RenameMachine;`)(...Object.values(inputs));
  const tasks: Promise<unknown>[] = [], cx: any = { notify() {}, spawn(fn: any) { tasks.push(fn(cx)); } };
  const view = new RenameMachine("lisbon", "sam@lisbon", () => closed++);
  const type = (text: string) => { typed = text; events.change!({}, cx); };
  expect(focused).toBe(1);
  // The same name: nothing to do. An empty one: nothing happens.
  events.submit!({}, cx);
  expect([calls.length, closed]).toEqual([0, 1]);
  type("  ");
  view.save(cx);
  expect([calls.length, closed]).toEqual([0, 1]);
  answer = { code: 1, stderr: JSON.stringify({ error: { kind: "name_taken", message: "x" } }) };
  type("Dev Box");
  view.save(cx);
  view.save(cx); // While it saves, once is enough.
  await Promise.all(tasks);
  expect(calls).toEqual([["machine", "rename", "--json", "--", "lisbon", "dev-box"]]);
  expect(view.problem).toBe("Another machine is already called dev-box.");
  expect(closed).toBe(1);
  type("devbox");
  expect(view.problem).toBeNull();
  answer = { code: 0, stdout: "{}" };
  view.save(cx);
  await Promise.all(tasks);
  expect(calls.at(-1)).toEqual(["machine", "rename", "--json", "--", "lisbon", "devbox"]);
  expect([closed, names]).toEqual([2, {}]);
  // Upper case stays, here: apollo-core gets small letters.
  type("Dev Box");
  view.save(cx);
  await Promise.all(tasks);
  expect([calls.at(-1)!.at(-1), names]).toEqual(["dev-box", { "dev-box": "Dev Box" }]);
  const asked = calls.length;
  type("Lisbon");
  view.save(cx);
  expect([calls.length - asked, ran.at(-1)]).toEqual([0, ["machine.rename", { machine: "lisbon", name: "Lisbon" }]]);
  answer = { code: 1, stderr: JSON.stringify({ error: { kind: "invalid_params", message: 'bad name "bad/host": use 1-32 of a-z 0-9 - _ .' } }) };
  type("Bad/Host");
  view.save(cx);
  await Promise.all(tasks);
  expect(view.problem!.startsWith("Use up to 32")).toBe(true);
});
