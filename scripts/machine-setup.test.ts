// Setting up a machine, against a stand-in for apollo-core and its hidden terminal. The screens are
// what OpenSSH 10.5 and apollo-core 0.1.0 really print.
import { afterEach, beforeEach, expect, mock, setSystemTime, test } from "bun:test";

type Answer = { code: number; stdout: string; stderr: string };
let calls: [string, string[]][] = [], sent: string[][] = [], ran: any[] = [], live: any[] = [], app: any = {};
const json = (value: unknown, code = 0): Answer => ({ code, stdout: JSON.stringify(value), stderr: "" });
const fails = (kind: string, message: string) => json({ error: { kind, message } }, 1);
let answers: (cmd: string, args: string[]) => Answer | Promise<Answer>;
let typing: (text: string) => void;

// The first stand-in of a run decides which names the module has, for the files after this one, too.
const exported = (await Bun.file(`${import.meta.dir}/../defaults/apollo.d.ts`).text()).matchAll(/^export (?:declare )?(?:function|const|class) (\w+)/gm);
mock.module("apollo", () => ({
  unavailableLayoutOptions: () => ({}),
  ...Object.fromEntries([...exported].map(([, name]) => [name, () => undefined])),
  exec: async (cmd: string, args: string[]) => { calls.push([cmd, args]); return answers(cmd, args); },
  sendText: async (terminal: string, text: string) => { sent.push([terminal, text]); typing(text); return null; },
  run: (name: string, args: unknown) => { ran.push([name, args]); return null; },
  machineLabel: (name: string) => app.labels?.[name] ?? name,
  machineRecords: () => app.records ?? null,
  machines: () => app.machines,
  terminals: () => live, settings: () => ({ wsl: app.wsl }), window: () => ({ platform: app.platform }),
}));
// Installs in progress are remembered by the module: every test gets its own.
let Setup: any, fresh = 0;
const { address, explain, question, sameTarget, shellArg, shown, sshCommand } = await import("../defaults/mods/machine-add/questions.js");

const TRUST = `The authenticity of host '[127.0.0.1]:22022 ([127.0.0.1]:22022)' can't be established.
ED25519 key fingerprint is: SHA256:+v8XkEwMl6xiiIbgIAQNycws7PYvbd/ZvNv56YyQN5I
This key is not known by any other names.
Are you sure you want to continue connecting (yes/no/[fingerprint])?`;
const TRUSTED = `${TRUST} yes
Warning: Permanently added '[127.0.0.1]:22022' (ED25519) to the list of known hosts.`;
const PASSPHRASE = "Enter passphrase for key '/Users/sam/.ssh/id_ed25519':";
const OFFER = "devbox has no apc. Copy this apc (0.1.0) there? [Y/n]";

// A hidden terminal: its screen, whether ssh turned echo off, and how it ended.
let screen = "", echo = true, exit: number | null = null, add: (args: string[]) => Answer, machines: any[] = [], names = ["apollo-core", "apc"];
beforeEach(async () => {
  ({ Setup } = await import(`../defaults/mods/machine-add/setup.js?${fresh++}`));
  setSystemTime(new Date("2026-12-28T10:00:00Z"));
  [calls, sent, ran, live, machines, app] = [[], [], [], [], [], { platform: "macos", machines: ["devbox", "dev", "lisbon", "remote", "late", "two"].map((name) => ({ name, layout: "ready" })) }];
  [screen, echo, exit, names] = ["", true, null, ["apollo-core", "apc"]];
  add = () => fails("needs_login", "devbox wants a login typed by a person (a password or a code)");
  typing = () => {};
  answers = (cmd, args) => {
    if (cmd === "ssh") return { code: 0, stdout: "", stderr: "OpenSSH_10.5p1, LibreSSL 3.3.6\n" };
    if (cmd === "sh") return { code: 0, stdout: `lflags: icanon isig iexten ${echo ? "echo" : "-echo"} echoe\n`, stderr: "" };
    if (args[0] === "machine") return args[1] === "ls" ? json({ machines }) : add(args);
    if (args[0] === "run") return names.includes(args[args.indexOf("--") + 1]) ? json({ address: "t9" }) : fails("spawn_failed", "cannot start");
    if (args[0] === "get") return json({ address: args.at(-1), state: exit === null ? "live" : "finished", exit_code: exit, pid: 77 });
    if (args[0] === "read") return json({ text: screen });
    return json({});
  };
});
afterEach(() => { setSystemTime(); });

function started(target = "devbox", options = {}) {
  const steps: any[] = [];
  const setup: any = new Setup(target, { ...options, changed: () => steps.push(setup.step) });
  return { setup, steps };
}
// Looks at the terminal until what is on it has settled, `ms` later.
async function look(setup: any, ms = 1500) {
  await setup.tick();
  setSystemTime(new Date(Date.now() + ms));
  await setup.tick();
}

test("a machine without apollo-core is not touched before the person agrees, then installed", async () => {
  add = (args) => args.includes("--install") ? json({}) : fails("apc_missing", "apc is not installed on devbox");
  const { setup } = started();
  await setup.start();
  expect(setup.step).toEqual({ at: "missing", outdated: false });
  expect(calls.some(([, args]) => args.includes("--install") || args[0] === "run")).toBe(false);
  await setup.install();
  expect(setup.step.at).toBe("installing");
  expect(calls.at(-1)![1]).toEqual(["run", "--json", "--bg", "--no-parent", "--literal", "--label", "apollo.machine=devbox", "--", "apollo-core", "machine", "add", "--install", "--json", "--", "devbox"]);
  [screen, exit] = ['devbox now has apollo-core 0.1.0\n{"host":"hawk","name":"dev"}', 0];
  await setup.tick();
  expect(setup.step).toEqual({ at: "ready", installed: true, name: "dev" });
  expect(calls.at(-1)![1]).toEqual(["rm", "--json", "--", "t9"]);
});

test("one that is too old offers an update, and one that is ready is just added", async () => {
  add = () => fails("incompatible", "apc on devbox speaks another protocol generation");
  const old = started();
  await old.setup.start();
  expect(old.setup.step).toEqual({ at: "missing", outdated: true });
  add = () => json({ name: "devbox" });
  const ready = started();
  await ready.setup.start();
  expect(ready.setup.step).toEqual({ at: "ready", name: "devbox" });
});

test("trust, a wrong and a right passphrase, then back to the install step", async () => {
  add = () => fails("unreachable", "cannot reach devbox: Host key verification failed.");
  const { setup } = started();
  await setup.start();
  expect(setup.step.at).toBe("signing");
  screen = TRUST;
  await look(setup);
  expect(setup.step.question).toMatchObject({ kind: "trust", algorithm: "ED25519", fingerprint: "SHA256:+v8XkEwMl6xiiIbgIAQNycws7PYvbd/ZvNv56YyQN5I" });
  typing = () => { [screen, echo] = [`${TRUSTED}\n${PASSPHRASE}`, false]; };
  await setup.answer("ignored");
  await look(setup);
  expect(setup.step).toMatchObject({ at: "asking", again: false, question: { kind: "passphrase", key: "/Users/sam/.ssh/id_ed25519" } });
  typing = () => { screen += `\n${PASSPHRASE}`; };
  await setup.answer("wrong");
  await look(setup);
  expect(setup.step.again).toBe(true);
  typing = () => { [screen, echo] = [`${screen}\n${OFFER}`, true]; };
  await setup.answer("open sesame");
  typing = () => { [screen, exit] = [`${screen} n\n{"error":{"kind":"apc_missing"}}`, 1]; };
  await look(setup); // apollo-core's own offer: declined, and asked in our words.
  await setup.tick();
  expect(setup.step).toEqual({ at: "missing", outdated: false });
  expect(sent).toEqual([["t9", "yes"], ["t9", "wrong"], ["t9", "open sesame"], ["t9", "n"]]);
  // No answer was ever on a command line.
  expect(JSON.stringify(calls)).not.toContain("sesame");
  expect(JSON.stringify(calls)).not.toContain("wrong");
});

test("a question counts only once it stays", async () => {
  const { setup } = started();
  await setup.start();
  [screen, echo] = ["sam@devbox's password:", false];
  await look(setup, 500);
  expect(setup.step.at).toBe("signing");
  await look(setup, 600);
  expect(setup.step.question.kind).toBe("password");
});

test("nothing is sent when the screen moved on, or ssh stopped waiting", async () => {
  for (const change of [() => { screen += "\nConnection closed by 10.0.0.12"; }, () => { echo = true; }]) {
    const { setup } = started();
    await setup.start();
    [screen, echo] = ["sam@devbox's password:", false];
    await look(setup);
    expect(setup.step.at).toBe("asking");
    change();
    await setup.answer("hunter2");
    expect(sent).toEqual([]);
    expect(setup.step.at).toBe("signing");
  }
});

test("text a server prints to look like a question of this computer is never drawn as one", async () => {
  const marked = { marked: true };
  // Exactly the question, as a banner: ssh is not waiting, so echo is on.
  const { setup } = started();
  await setup.start();
  screen = PASSPHRASE;
  await look(setup, 5000);
  expect(setup.step).toMatchObject({ at: "unknown", text: PASSPHRASE });
  await setup.answer("open sesame");
  expect(sent).toEqual([]);
  // Around it, in one, or marked as the server's.
  for (const fake of [`Welcome to devbox\n${PASSPHRASE}`, `(sam@devbox) \n${PASSPHRASE}`, `(sam@devbox) ${PASSPHRASE}`,
    "Enter passphrase for key '/Users/sam/.ssh/id_ed25519' (sam@devbox) :", `Welcome\n${TRUST}`, "Hello\nConfirm user presence for key ED25519-SK SHA256:abc", "Hello\nEnter PIN for ED25519-SK key /k:"]) {
    expect(question(fake, marked)).toBeNull();
  }
  // An ssh that does not mark a server's questions is not trusted with a passphrase or PIN.
  expect(question(PASSPHRASE, { marked: false })).toBeNull();
  expect(question("Enter PIN for ED25519-SK key /k:", { marked: false })).toBeNull();
  // What was answered before does not count as around it.
  expect(question(`Welcome\nmike@jump's password:\n${PASSPHRASE}`, { ...marked, from: 2 })).toMatchObject({ kind: "passphrase" });
});

test("the questions ssh asks are known, and others are not guessed", () => {
  for (const [text, kind] of [["sam@lisbon's password:", "password"], ["(sam@lisbon) Password:", "password"], ["(sam@lisbon) Password for sam@lisbon:", "password"],
    ["(sam@lisbon) Verification code:", "code"], ["(sam@lisbon) One-time password (OATH) for `sam':", null], ["Enter PIN for ED25519-SK key /Users/sam/.ssh/id_sk:", "pin"],
    ["Confirm user presence for key ED25519-SK SHA256:abc", "touch"], [OFFER, "offer"], ["devbox has an apc too old to talk to. Copy this apc (0.1.0) there? [Y/n]", "offer"],
    ["Passcode or option (1-3):", null], ["Last login: Mon Dec 28", null], ["", null]] as const) {
    expect(question(text)?.kind ?? null, text).toBe(kind);
  }
});

test("a question nobody knows is shown, and once the person answers in the terminal nothing is typed for them", async () => {
  const { setup } = started();
  await setup.start();
  screen = "Duo two-factor login for sam\n1. Duo Push\nPasscode or option (1-3):";
  await look(setup, 3000);
  expect(setup.step.at).toBe("signing");
  await look(setup, 2000);
  expect(setup.step).toMatchObject({ at: "unknown", text: screen });
  expect(await setup.takeOver()).toBe("t9");
  screen += ` 1\n${OFFER}`;
  await look(setup, 9000);
  expect(sent).toEqual([]);
  [screen, exit] = [`${screen} y\n{"name":"devbox"}`, 0];
  await setup.tick();
  expect(setup.step).toMatchObject({ at: "ready", name: "devbox" });
});

test("a login banner is not a question, also not during an install", async () => {
  add = () => fails("apc_missing", "apc is not installed on devbox");
  const { setup } = started();
  await setup.start();
  await setup.install();
  screen = "Authorized use only.";
  await look(setup, 60000);
  expect(setup.step.at).toBe("installing");
  expect(setup.step.text).toBeUndefined();
  // The login lapsed meanwhile: asked for as at first.
  [screen, echo] = ["sam@devbox's password:", false];
  await look(setup);
  expect(setup.step.question.kind).toBe("password");
});

test("more than a screen of banner does not hide the question", async () => {
  const { setup } = started();
  await setup.start();
  [screen, echo] = [`${"Authorized use only.\n".repeat(80)}sam@devbox's password:`, false];
  await look(setup);
  expect(setup.step.question.kind).toBe("password");
  expect(calls.filter(([, a]) => a[0] === "read").every(([, a]) => a.includes("--json"))).toBe(true);
});

test("leaving a sign-in ends its terminal, leaving an install does not", async () => {
  const signing = started();
  await signing.setup.start();
  await signing.setup.cancel();
  expect(ran).toEqual([["terminal.kill", { terminal: "t9" }]]);
  expect(calls.at(-1)![1]).toEqual(["rm", "--json", "--", "t9"]);
  const count = signing.steps.length;
  await signing.setup.tick();
  expect(signing.steps.length).toBe(count);
  [ran, add] = [[], () => fails("apc_missing", "")];
  const installing = started();
  await installing.setup.start();
  await installing.setup.install();
  await installing.setup.cancel();
  expect(ran).toEqual([]);
});

test("leaving while the terminal is still starting ends it too", async () => {
  const start = Promise.withResolvers<Answer>(), usual = answers;
  answers = (cmd, args) => args[0] === "run" ? start.promise : usual(cmd, args);
  const { setup } = started();
  const going = setup.start();
  await Bun.sleep(0);
  setup.cancel();
  start.resolve(json({ address: "t9" }));
  await going;
  expect(ran).toEqual([["terminal.kill", { terminal: "t9" }]]);
});

test("an install that still runs is picked up again, and a sign-in left behind is ended first", async () => {
  live = [{ address: "t4", state: "live", labels: { "apollo.machine": "devbox" }, argv: ["apollo-core", "machine", "add", "--install", "--json", "--", "devbox"] },
    { address: "t5", state: "live", labels: { "apollo.machine": "other" }, argv: ["apollo-core", "machine", "add"] }];
  const again = started();
  await again.setup.start();
  expect(again.setup.step.at).toBe("installing");
  expect(again.setup.terminal).toBe("t4");
  expect(calls).toEqual([]);
  live = [{ address: "t6", state: "live", labels: { "apollo.machine": "devbox" }, argv: ["apollo-core", "machine", "add", "--json", "--", "devbox"] }];
  await started().setup.start();
  expect(ran).toEqual([["terminal.kill", { terminal: "t6" }]]);
});

test("a core with only one of its names is found", async () => {
  names = ["apc"];
  const { setup } = started();
  await setup.start();
  expect(calls.filter(([, a]) => a[0] === "run").map(([, a]) => a[a.indexOf("--") + 1])).toEqual(["apollo-core", "apc"]);
  expect(setup.terminal).toBe("t9");
});

test("signing in again is done only when the machine is back", async () => {
  const again = async (state: string, wait = 0) => {
    [screen, exit, machines] = [`{"state":"${state}"}`, null, [{ name: "lisbon", state, why: "no route" }]];
    const { setup } = started("lisbon", { login: true });
    await setup.start();
    exit = 0;
    await setup.tick();
    setSystemTime(new Date(Date.now() + wait));
    await setup.tick();
    return setup.step;
  };
  expect(await again("connected")).toEqual({ at: "ready", name: "lisbon" });
  expect(calls.find(([, a]) => a[0] === "run")![1].slice(-5)).toEqual(["machine", "login", "--json", "--", "lisbon"]);
  expect((await again("needs_login")).title).toBe("lisbon did not accept the sign-in");
  expect((await again("connecting")).at).toBe("connecting");
  expect((await again("unreachable", 20000)).at).toBe("failed");
  // apollo-core is asked again when it told of a change.
  const { setup } = started("lisbon", { login: true }), asked = () => calls.filter(([, a]) => a[1] === "ls").length;
  [exit, machines] = [null, [{ name: "lisbon", state: "connecting" }]];
  await setup.start();
  exit = 0;
  for (let i = 0; i < 5; i++) await setup.tick();
  const before = asked();
  for (let i = 0; i < 5; i++) await setup.tick();
  expect([asked(), setup.step.at]).toEqual([before, "connecting"]);
  machines = app.records = [{ name: "lisbon", state: "connected" }];
  await setup.tick();
  expect([asked(), setup.step.at]).toEqual([before + 1, "ready"]);
});

test("failures say what happened and what to do; a changed identity can only be forgotten by hand", async () => {
  for (const [message, title] of [["ssh: Could not resolve hostname lisbon: nodename nor servname provided", "Can't find lisbon"], ["ssh: connect to host lisbon port 22: Connection refused", "lisbon does not accept SSH"],
    ["ssh: connect to host lisbon port 22: Operation timed out", "lisbon does not answer"], ["sam@lisbon: Permission denied (publickey,password).", "lisbon did not accept the sign-in"], ["odd \u202etrouble", "Couldn't connect to lisbon"]]) {
    add = () => fails("unreachable", message);
    const { setup } = started("sam@lisbon");
    await setup.start();
    expect(setup.step).toMatchObject({ at: "failed", during: "connect", title });
    expect(setup.step.hint).not.toContain("\u202e");
  }
  const changed = explain("@ WARNING: REMOTE HOST IDENTIFICATION HAS CHANGED! @\nHost key verification failed.", "sam@it's.odd");
  expect(changed.changed).toBe(true);
  const quoted = Bun.spawnSync(["sh", "-c", `printf %s ${changed.command.slice("ssh-keygen -R ".length)}`]);
  expect(quoted.stdout.toString()).toBe("it's.odd");
});

test("an install that fails says so apart from ssh", async () => {
  add = () => fails("apc_missing", "");
  const { setup } = started("sam@lisbon");
  await setup.start();
  await setup.install();
  [screen, exit] = ['{"error":{"kind":"install_failed","message":"on sam@lisbon: No space left on device"}}', 1];
  await setup.tick();
  expect(setup.step).toMatchObject({ at: "failed", during: "install", title: "Couldn't install apollo-core on lisbon", said: "on sam@lisbon: No space left on device" });
});

test("someone adds it another way meanwhile", async () => {
  add = () => fails("unreachable", "ssh: connect to host lisbon port 22: Connection refused");
  const { setup } = started("lisbon");
  await setup.start();
  await setup.check();
  expect(setup.step.at).toBe("failed");
  machines = [{ target: "elsewhere", name: "lisbon" }]; // Another machine that only has that name.
  await setup.check();
  expect(setup.step.at).toBe("failed");
  machines = [{ target: "lisbon", name: "remote" }];
  await setup.check();
  expect(setup.step).toEqual({ at: "ready", name: "remote" });
  // Also while this one still asks: its terminal goes. apollo-core writes a port its own way.
  add = () => fails("needs_login", "");
  const asking = started("sam@lisbon:2222");
  await asking.setup.start();
  machines = [{ target: "ssh://sam@lisbon:2222", name: "two" }];
  await asking.setup.check();
  expect(asking.setup.step).toEqual({ at: "ready", name: "two" });
  expect(ran).toEqual([["terminal.kill", { terminal: "t9" }]]);
});

test("another screen's terminals on a machine are left alone", async () => {
  add = () => fails("apc_missing", "");
  live = [{ address: "remote/t9", state: "live", labels: { "apollo.machine": "devbox" }, argv: ["apollo-core", "machine", "add", "--install"] },
    { address: "remote/t8", state: "live", labels: { "apollo.machine": "devbox" }, argv: ["apollo-core", "machine", "add"] }];
  const { setup } = started();
  await setup.start();
  expect(setup.step.at).toBe("missing");
  expect(ran).toEqual([]);
});

const installsRun = () => calls.filter(([, a]) => a[0] === "run" && a.includes("--install")).length;
async function missing(target = "devbox") {
  add = () => fails("apc_missing", "");
  const { setup } = started(target);
  await setup.start();
  return setup;
}

test("two dialogs, or a retry, never start a second install", async () => {
  const one = await missing("sam@x:2222"), two = await missing("ssh://sam@x:2222"); // One machine, written twice.
  await Promise.all([one.install(), two.install()]);
  await two.tick();
  expect(installsRun()).toBe(1);
  expect([one.terminal, two.terminal]).toEqual(["t9", "t9"]);
  // The core does not answer for a moment: that is no end, and no reason to start another.
  const usual = answers;
  answers = (cmd, args) => args[0] === "get" ? fails("unavailable", "busy") : usual(cmd, args);
  await one.tick();
  expect(one.step.at).toBe("installing");
  const three = await missing("sam@x:2222");
  await three.install();
  await three.tick();
  expect(installsRun()).toBe(1);
  answers = usual;
  await three.tick();
  expect(three.terminal).toBe("t9");
  // Gone is an end.
  answers = (cmd, args) => args[0] === "get" ? fails("not_found", "no terminal") : usual(cmd, args);
  await one.tick();
  expect(one.step.at).toBe("failed");
});

test("closing while an install starts leaves nothing hanging: the next dialog finds it, or starts one", async () => {
  const usual = answers;
  for (const appears of [true, false]) {
    [calls, live] = [[], []];
    const target = `box-${appears}`, closing = await missing(target);
    answers = (cmd, args) => args[0] === "run" ? new Promise(() => {}) : usual(cmd, args); // As the runtime leaves it.
    closing.install();
    await Bun.sleep(0);
    closing.cancel();
    answers = usual;
    const next = started(target).setup;
    await next.start();
    expect(next.step.at).toBe("connecting");
    if (appears) live = [{ address: "t7", state: "live", labels: { "apollo.machine": target }, argv: ["apollo-core", "machine", "add", "--install"] }];
    else setSystemTime(new Date(Date.now() + 22000));
    await next.tick();
    expect([next.step.at, next.terminal]).toEqual(appears ? ["installing", "t7"] : ["missing", null]);
  }
});

test("a terminal taken over in another dialog is left alone by this one", async () => {
  const setup = await missing();
  await setup.install();
  const usual = answers;
  answers = (cmd, args) => args[0] === "get" ? json({ address: "t9", state: "live", pid: 77, labels: { "apollo.by-hand": "1" } }) : usual(cmd, args);
  [screen, echo] = [OFFER, true];
  await look(setup, 9000);
  expect(setup.step.at).toBe("by-hand");
  expect(sent).toEqual([]);
  // Taken over right while this one asks.
  answers = usual;
  add = () => fails("needs_login", "");
  const asking = started("other").setup;
  await asking.start();
  [screen, echo] = ["sam@other's password:", false];
  await look(asking);
  let taken = false; // By the time ssh is seen waiting, someone opened the terminal.
  answers = (cmd, args) => {
    if (cmd === "sh") taken = true;
    return args[0] === "get" ? json({ state: "live", labels: taken ? { "apollo.by-hand": "1" } : {} }) : usual(cmd, args);
  };
  await asking.answer("hunter2");
  expect(sent).toEqual([]);
  // Whose it is cannot be told: nothing goes out, and the terminal does not open.
  answers = (cmd, args) => ["get", "label"].includes(args[0]) ? fails("unavailable", "busy") : usual(cmd, args);
  await asking.answer("hunter2");
  expect(sent).toEqual([]);
  expect(asking.step.at).toBe("signing");
  expect(await asking.takeOver()).toBeNull();
  expect(asking.byHand).toBe(false);
});

test("a launch that takes long is still the only one", async () => {
  const usual = answers, start = Promise.withResolvers<Answer>(), one = await missing(), two = await missing();
  answers = (cmd, args) => args[0] === "run" ? start.promise : usual(cmd, args);
  const going = one.install();
  await Bun.sleep(0);
  setSystemTime(new Date(Date.now() + 11000));
  await two.install();
  await two.tick();
  expect(installsRun()).toBe(1);
  start.resolve(json({ address: "t9" }));
  await going;
  await two.tick();
  expect([one.terminal, two.terminal]).toEqual(["t9", "t9"]);
  expect(installsRun()).toBe(1);
});

test("adding it another way while the terminal starts, or after a failed install, ends in ready", async () => {
  add = () => fails("needs_login", "");
  const start = Promise.withResolvers<Answer>(), usual = answers;
  answers = (cmd, args) => args[0] === "run" ? start.promise : usual(cmd, args);
  const { setup } = started();
  const going = setup.start();
  await Bun.sleep(0);
  machines = [{ target: "devbox", name: "devbox" }];
  await setup.check();
  start.resolve(json({ address: "t9" }));
  await going;
  await setup.check();
  expect(setup.step).toEqual({ at: "ready", name: "devbox" });
  expect(ran).toEqual([["terminal.kill", { terminal: "t9" }]]);
  [answers, machines] = [usual, []];
  const failed = await missing("late");
  await failed.install();
  [screen, exit] = ["", 1];
  await failed.tick();
  expect(failed.step.at).toBe("failed");
  machines = [{ target: "late", name: "late" }];
  await failed.check();
  expect(failed.step.at).toBe("ready");
});

test("an install the person answered by hand is still theirs when the dialog comes back", async () => {
  add = () => fails("apc_missing", "");
  const first = started();
  await first.setup.start();
  await first.setup.install();
  await first.setup.takeOver();
  expect(calls.at(-1)![1]).toEqual(["label", "--json", "t9", "apollo.by-hand=1"]);
  await first.setup.cancel();
  live = [{ address: "t9", state: "live", created_ms: 5, labels: { "apollo.machine": "devbox", "apollo.by-hand": "1" }, argv: ["apollo-core", "machine", "add", "--install"] }];
  const again = started();
  await again.setup.start();
  expect(again.setup.step.at).toBe("by-hand");
  expect(again.setup.began).toBe(5);
  screen = OFFER;
  await look(again.setup, 9000);
  expect(sent).toEqual([]);
});

test("the name of the new machine comes from apollo-core's answer, not from what a server prints", async () => {
  const { setup } = started();
  await setup.start();
  [screen, exit] = ['{"name":"other"}\nWelcome\n{"host":"hawk","name":"dev\nbox"}', 0]; // The answer can wrap.
  await setup.tick();
  expect(setup.step.name).toBe("devbox");
});

test("the same machine is known however its port is written", () => {
  expect(sameTarget("ssh://can@x:2222", "can@x:2222")).toBe(true);
  expect(sameTarget("can@x", "can@y")).toBe(false);
  expect(sshCommand("sam@lisbon")).toBe("ssh sam@lisbon");
  expect(explain("REMOTE HOST IDENTIFICATION HAS CHANGED", "sam@lisbon:2222").command).toBe("ssh-keygen -R '[lisbon]:2222'");
});

test("Windows says what to do instead of asking, and WSL asks", async () => {
  app = { platform: "windows" };
  const login = started("sam@lisbon");
  await login.setup.start();
  expect(login.setup.step).toMatchObject({ at: "failed", title: "lisbon needs an SSH key", command: "ssh-add" });
  add = () => fails("unreachable", "cannot reach sam@lisbon: Host key verification failed.");
  for (const [target, said] of [["ssh://user@[::1]:2222", "ssh 'ssh://user@[::1]:2222'"], ["sam@lisbon", "ssh sam@lisbon"], ["sam@lisbon:2222", "ssh -p 2222 sam@lisbon"]]) {
    const host = started(target);
    await host.setup.start();
    expect(host.setup.step.command).toBe(said);
    expect(host.setup.step.changed).toBeUndefined();
  }
  expect(calls.some(([, a]) => a[0] === "run")).toBe(false);
  app = { platform: "windows", wsl: "Ubuntu" };
  const wsl = started();
  await wsl.setup.start();
  expect(wsl.setup.step.at).toBe("signing");
});

test("an address goes to apollo-core as one argument after --, whatever it is", async () => {
  for (const target of ["ssh://user@[::1]:2222", "host';echo $HOME", "--help"]) {
    calls = [];
    await started(target).setup.start();
    expect(calls.find(([, a]) => a[1] === "add")![1]).toEqual(["machine", "add", "--json", "--", target]);
    expect(Bun.spawnSync(["sh", "-c", `printf %s ${shellArg(target)}`]).stdout.toString()).toBe(target);
  }
});

test("a machine that was disconnected is connected, under its name, also when it needs an install", async () => {
  const again = { name: "devbox", target: "sam@lisbon" }, asked = (what: string) => calls.filter(([, a]) => a[0] === "machine" && a[1] === what).map(([, a]) => a);
  app.labels = { devbox: "DevBox" };
  add = (args) => json({ name: "devbox", state: "connected" });
  const back = started("sam@lisbon", { again });
  await back.setup.start();
  expect(back.setup.step).toEqual({ at: "ready", name: "devbox" });
  expect(asked("connect")).toEqual([["machine", "connect", "--json", "--", "devbox"]]);
  // Its address typed in Add a machine: the one there is comes back.
  machines = [{ name: "devbox", target: "ssh://sam@lisbon:2222", state: "disconnected" }];
  const typed = started("sam@lisbon:2222");
  await typed.setup.check(); // Kept, but not there.
  await typed.setup.start();
  expect([typed.setup.step.at, asked("connect").length, asked("add").length]).toEqual(["ready", 2, 0]);
  add = () => json({ name: "devbox", state: "unreachable", why: "apc is not installed on sam@lisbon" });
  const { setup } = started("sam@lisbon", { again });
  await setup.start();
  expect([setup.step, setup.x]).toEqual([{ at: "missing", outdated: false }, "DevBox"]);
  await setup.install();
  expect(calls.findLast(([, a]) => a[0] === "run")![1].slice(-6)).toEqual(["apollo-core", "machine", "update", "--json", "--", "devbox"]);
  [screen, exit] = ['{"machine":"devbox","version":"apollo-core 0.1.0"}', 0];
  await setup.tick();
  expect(setup.step).toEqual({ at: "ready", installed: true, name: "devbox" });
  // Another dialog finds that install by its label.
  live = [{ address: "t4", state: "live", labels: { "apollo.machine": "sam@lisbon" }, argv: ["apollo-core", "machine", "update", "--json", "--", "devbox"] }];
  const other = started("sam@lisbon", { again });
  await other.setup.start();
  expect([other.setup.step.at, other.setup.terminal]).toEqual(["installing", "t4"]);
});

test("a disconnected machine that wants a password asks for it, then says what it still needs", async () => {
  const again = { name: "devbox", target: "sam@lisbon" };
  add = () => json({ name: "devbox", state: "needs_login" });
  const { setup } = started("sam@lisbon", { again });
  await setup.start();
  expect(calls.findLast(([, a]) => a[0] === "run")![1].slice(-5)).toEqual(["machine", "login", "--json", "--", "devbox"]);
  [screen, echo] = ["sam@lisbon's password:", false];
  await look(setup);
  expect(setup.step.question.kind).toBe("password");
  [exit, machines] = [0, [{ name: "devbox", target: "sam@lisbon", state: "needs_update" }]];
  await setup.tick();
  await setup.tick();
  expect(setup.step).toEqual({ at: "missing", outdated: true });
  // The login lapsed before the update: asked for again.
  await setup.install();
  [screen, exit] = ['{"error":{"kind":"needs_login","message":"sam@lisbon wants a login typed by a person (a password or a code)"}}', 1];
  await setup.tick();
  expect([setup.step.at, calls.findLast(([, a]) => a[0] === "run")![1].at(-4)]).toEqual(["signing", "login"]);
  exit = 0;
  machines = [{ name: "devbox", target: "sam@lisbon", state: "connected" }];
  await setup.tick();
  await setup.tick();
  expect(setup.step).toEqual({ at: "ready", name: "devbox" });
});

test("what people paste is read as an address", () => {
  for (const [text, want] of [["  sam@lisbon ", "sam@lisbon"], ["ssh sam@lisbon", "sam@lisbon"], ["ssh -p 2222 sam@lisbon", "sam@lisbon:2222"], ["ssh -p2222 -l sam lisbon", "sam@lisbon:2222"],
    ["ssh lisbon", "lisbon"], ["ssh", "ssh"], ["ssh -i key lisbon", null], ["ssh lisbon uptime", null], ["ssh -p 22", null]] as const) expect(address(text), text).toBe(want);
});

test("text from another machine is safe to show", () => {
  expect(shown("a\u001b[31mb\u202e\n\n  c  \n")).toBe("a[31mb\nc");
  expect(shown("x\n".repeat(50)).split("\n").length).toBe(6);
  expect(shown("y".repeat(5000)).length).toBe(600);
});

test("a machine is ready once a space can be opened there, and the dialog waits for that only a while", async () => {
  const later = async (setup: any, ms: number) => { setSystemTime(new Date(Date.now() + ms)); await setup.tick(); };
  add = () => json({ name: "devbox" });
  app.machines = [];
  const added = started();
  await added.setup.start();
  expect(added.setup.step).toEqual({ at: "connecting" });
  app.machines = [{ name: "devbox", layout: "loading" }];
  await later(added.setup, 400);
  expect(added.setup.step).toEqual({ at: "connecting" });
  app.machines = [{ name: "devbox", layout: "ready" }];
  await later(added.setup, 400);
  expect(added.setup.step).toEqual({ at: "ready", name: "devbox" });
  expect(added.steps.filter((step) => step.at === "ready").length).toBe(1);

  // Its layout can't be read: the machine is there all the same.
  app.machines = [{ name: "devbox", layout: "unavailable" }];
  const slow = started();
  await slow.setup.start();
  await later(slow.setup, 4900);
  expect(slow.setup.step.at).toBe("connecting");
  await later(slow.setup, 100);
  expect(slow.setup.step).toEqual({ at: "ready", name: "devbox" });

  // Somebody else added it while this one was not done, and looks again and again.
  add = () => fails("apc_missing", "apc is not installed on devbox");
  const other = started();
  await other.setup.start();
  machines = [{ name: "devbox", target: "devbox", state: "connected" }];
  for (let i = 0; i < 6; i++) { await other.setup.check(); await later(other.setup, 1000); }
  expect(other.setup.step).toEqual({ at: "ready", name: "devbox" });

  // Left meanwhile: nothing comes any more.
  machines = [];
  add = () => json({ name: "devbox" });
  const left = started();
  await left.setup.start();
  await left.setup.cancel();
  await later(left.setup, 6000);
  expect(left.steps.some((step) => step.at === "ready")).toBe(false);
});
