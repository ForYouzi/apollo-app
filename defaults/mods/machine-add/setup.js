// Setting up one machine: connect, sign in, install apollo-core, ready. No drawing here.
//
// apollo-core says what is missing as JSON, but asks for passwords and trust only in a terminal.
// So signing in and installing run it in a hidden one: this reads its screen, and sends what the
// person answers over the app's own connection to the core.
import { exec, machineLabel, machineRecords, machines, run, sendText, settings, terminals, window } from "apollo";
import { explain, hostOf, question, sameTarget, shortened, shown, sshCommand } from "./questions.js";

const LABEL = "apollo.machine", BY_HAND = "apollo.by-hand";
// Installs started here, by machine: { at, address }. The window hears of a new terminal a moment
// later, and a dialog that closes meanwhile never learns its address.
const installs = new Map();
const SETTLED = 1000, UNKNOWN = 4000, LONG = 15000, BACK = 15000, LAUNCH = 10000, KNOWN = 5000; // ms
const SECRET = ["password", "passphrase", "pin", "code"];

async function apc(args, timeout = 60000) {
  const r = await exec("apc", args, { timeout }).catch((e) => ({ code: 1, stdout: "", stderr: String(e?.message ?? e) }));
  let value = null;
  try { value = JSON.parse(r.stdout || r.stderr); } catch {}
  return { ok: r.code === 0, value, error: value?.error ?? { message: (r.stderr || r.stdout).trim() } };
}
// The answer apollo-core ends with. What a server printed comes before it, whatever it looks like.
function answerIn(screen) {
  const lines = screen.split("\n"), at = lines.findLastIndex((l) => l.startsWith("{"));
  try { return JSON.parse(lines.slice(at).join("")); } catch { return null; }
}
const plain = (target) => target.replace(/^ssh:\/\//, "");
const listed = async () => (await apc(["machine", "ls", "--json"])).value?.machines ?? [];

// Whether ssh is waiting for a secret right now: only then has it turned echo off on its terminal.
// Until it is answered it reads nothing from the network and prints nothing, and what was typed
// before is dropped. So text a server printed to look like such a question never gets an answer.
async function waitsForSecret(pid) {
  const r = await exec("sh", ["-c", 'stty -a < "/dev/$(ps -o tty= -p "$1" | tr -d " ")"', "sh", String(pid)]).catch(() => null);
  return r?.code === 0 && /(^|\s)-echo(\s|;|$)/.test(r.stdout);
}

// apollo-core can't ask on Windows: ssh there does not share a login.
const canAsk = () => window()?.platform !== "windows" || Boolean(settings()?.wsl);

const isByHand = (t) => Boolean(t?.labels?.[BY_HAND]);
export const isInstall = (t) => Boolean(t.argv?.includes("--install") || t.argv?.[2] === "update");
// What a machine apollo-core knows still needs there, in the words of `machine add`.
const lacks = (m) => m.state === "needs_update" ? "incompatible" : /^apc is not installed on /.test(m.why ?? "") ? "apc_missing" : null;

export class Setup {
  // `login`: a machine added before, to sign in to again. `again`: one that was disconnected, by its name.
  constructor(target, { login = false, again = null, changed }) {
    Object.assign(this, { target, login, again, changed, terminal: null, step: { at: "connecting" } });
  }

  // What signs in, or installs with `install`.
  adding(install) {
    if (this.again) return [install ? "update" : "login", "--json", "--", this.again.name];
    return ["add", ...(install ? ["--install"] : []), "--json", "--", this.target];
  }

  // Connects one that was disconnected. What is in the way is said as `machine add` says it.
  async connect() {
    const r = await apc(["machine", "connect", "--json", "--", this.again.name]), m = r.value;
    if (!r.ok || m?.state === "connected") return r;
    return { ok: false, error: { kind: lacks(m) ?? m.state, message: m.why ?? "" } };
  }

  // What to call it in a sentence.
  get x() {
    const known = this.login ? this.target : this.again?.name;
    return shortened(known ? machineLabel(known) : hostOf(this.target));
  }

  to(step) {
    if (this.closed) return;
    this.step = step;
    this.changed();
  }

  // Apollo hears of a machine a moment after apollo-core has it. Ready is said once a space can be opened
  // there, or when that takes too long: `tick` looks again.
  arrive(ready, until = Date.now() + KNOWN) {
    const known = machines().some((m) => m.name === ready.name && m.layout === "ready");
    this.arriving = known || Date.now() >= until ? null : { ready, until };
    if (!this.arriving) this.to(ready);
    else if (!["connecting", "installing"].includes(this.step.at)) this.to({ at: "connecting" });
  }

  fail(during, text) {
    const x = this.x;
    this.to({ at: "failed", during, ...(during === "install"
      ? { title: `Couldn't install apollo-core on ${x}`, hint: `You are connected, but the copy failed. ${x} said:`, said: shown(text, 3) || "Nothing." }
      : explain(text, this.target)) });
  }

  async start() {
    this.to({ at: "connecting" });
    if (!this.login && await this.resumes("start")) return;
    const left = this.running().find((t) => !isInstall(t));
    if (left) await this.end(left.address);
    if (this.login) return this.open(["login", "--json", "--", this.target]);
    this.again ??= (await listed()).find((m) => m.state === "disconnected" && sameTarget(m.target ?? "", this.target)) ?? null;
    if (this.closed) return;
    const { ok, value, error } = await (this.again ? this.connect() : apc(["machine", ...this.adding()]));
    if (this.closed) return;
    const text = String(error.message ?? ""), untrusted = text.includes("Host key verification failed");
    if (ok) this.arrive({ at: "ready", name: value.name });
    else if (error.kind === "apc_missing" || error.kind === "incompatible") this.to({ at: "missing", outdated: error.kind === "incompatible" });
    else if (canAsk() && (untrusted || error.kind === "needs_login")) return this.open(this.adding());
    else if (untrusted) this.to({ at: "failed", during: "sign-in", title: `Can't tell if this is ${this.x}`,
      hint: "It is new to this computer, or its identity changed. Connect once in a terminal, and read what ssh says before you trust it:", command: sshCommand(this.target) });
    else if (error.kind === "needs_login") this.needsKey();
    else this.fail("connect", text);
  }

  needsKey() {
    this.to({ at: "failed", during: "sign-in", title: `${this.x} needs an SSH key`,
      hint: "On Windows, Apollo can't ask for a password. Load your key, then try again:", command: "ssh-add" });
  }

  async install() {
    this.to({ at: "installing" });
    // Another dialog may start one while this one looks: nothing waits between this check and the start.
    do if (await this.resumes("install")) return; while (installs.has(plain(this.target)));
    return this.open(this.adding(true), true);
  }

  // This machine's hidden terminals on this computer: other screens' are on theirs.
  running() {
    return terminals().filter((t) => sameTarget(t.labels?.[LABEL] ?? "", this.target) && t.state === "live" && !t.address.includes("/"));
  }

  // Whether an install of this machine is already there: then this shows that one. While that is
  // not certain nothing is started, and `tick` asks again before it goes on with `then`.
  async resumes(then) {
    this.then = null;
    const key = plain(this.target), entry = installs.get(key);
    let found = this.running().find(isInstall), unsure = false;
    if (!found && entry?.address) {
      const { ok, value, error } = await apc(["get", "--json", "--", entry.address]);
      if (ok) found = value;
      else unsure = error.kind !== "not_found";
    } else if (!found && entry) unsure = Date.now() - entry.at < 2 * LAUNCH + 1000;
    if (this.closed) return true;
    if (found?.state === "live") this.watch(found.address, true, found);
    else if (unsure) this.then = then;
    else if (installs.get(key) === entry) {
      installs.delete(key);
      return false;
    } else return this.resumes(then); // Another dialog started one while this one looked.
    return true;
  }

  async open(command, installing = false) {
    this.until = null;
    this.to({ at: installing ? "installing" : "signing" });
    const run = (program) => apc(["run", "--json", "--bg", "--no-parent", "--literal", "--label", `${LABEL}=${this.target}`, "--", program, "machine", ...command], LAUNCH);
    // A program, also when the person has a template of that name.
    // `apc` is a link that a Windows zip and some packages leave out, or the only name they give.
    const entry = { at: Date.now(), address: null }, key = plain(this.target);
    if (installing) installs.set(key, entry);
    let { ok, value, error } = await run("apollo-core");
    if (!ok) ({ ok, value, error } = await run("apc"));
    entry.address = value?.address ?? null;
    if (!ok || !entry.address) {
      if (installs.get(key) === entry) installs.delete(key);
      return this.fail(installing ? "install" : "sign-in", String(error.message ?? ""));
    }
    this.watch(value.address, installing);
    if (this.closed) this.cancel();
  }

  watch(terminal, installing, { labels, created_ms } = {}) {
    const byHand = isByHand({ labels });
    this.began = created_ms ?? Date.now();
    Object.assign(this, { terminal, installing, screen: null, sent: null, from: 0, last: null, declined: null, byHand });
    this.to({ at: byHand ? "by-hand" : installing ? "installing" : "signing" });
  }

  // Looks at the terminal. The view calls it a few times a second.
  async tick() {
    const terminal = this.terminal;
    if (this.looking || this.closed || !(terminal || this.until || this.then || this.arriving)) return;
    this.looking = true;
    try {
      if (this.arriving) return this.arrive(this.arriving.ready, this.arriving.until);
      if (this.then) return await this[this.then]();
      if (!terminal) return await this.back();
      const { ok, value: record, error } = await apc(["get", "--json", "--", terminal]);
      // Not heard is not ended: only a terminal that is gone, or says so, is.
      if (!ok && error.kind !== "not_found") return;
      const { value: read } = await apc(["read", "--json", "--lines", "400", "--", terminal]);
      if (this.closed || this.terminal !== terminal) return;
      const screen = (read?.text ?? "").trimEnd();
      this.pid = record?.pid;
      // Taken over in another dialog, or before this one opened.
      if (isByHand(record) && !this.byHand) {
        this.byHand = true;
        this.to({ at: "by-hand" });
      }
      if (record?.state === "live") await this.look(screen);
      else await this.ended(record?.exit_code === 0, screen);
    } finally {
      this.looking = false;
    }
  }

  async look(screen) {
    if (screen !== this.screen) {
      // Half a question can be on screen: it counts once it stays.
      Object.assign(this, { screen, since: Date.now() });
      return;
    }
    const still = Date.now() - this.since;
    if (this.byHand || !screen || screen === this.sent || this.step.screen === screen || still < SETTLED) return;
    let asked = question(screen, { from: this.from, marked: await marksServers() });
    if (SECRET.includes(asked?.kind) && !(await waitsForSecret(this.pid))) asked = null;
    if (this.closed || this.byHand || screen !== this.screen) return;
    if (asked?.kind === "offer") {
      // Installing has its own step, asked in our words, and rides the login that is now open.
      this.declined = asked;
      await this.send("n");
    } else if (asked) this.to({ at: "asking", screen, question: asked, again: asked.text === this.last });
    // A login banner stays too, so a question looks like one, or stays long.
    else if (still > (/[:?)\]>]$/.test(screen) ? UNKNOWN : this.installing ? Infinity : LONG)) this.to({ at: "unknown", screen, text: shown(screen.split("\n").slice(this.from).join("\n")) });
  }

  async send(text) {
    this.sent = this.screen;
    this.from = this.screen.split("\n").length;
    this.to({ at: this.installing ? "installing" : "signing" });
    await sendText(this.terminal, text).catch(() => this.fail("sign-in", "The answer could not be sent."));
  }

  // The person's answer, only to the question they read: if the screen moved on, nothing goes out.
  async answer(text) {
    const { at, screen, question } = this.step;
    if (at !== "asking" || this.answering) return;
    this.answering = true;
    try {
      const { value } = await apc(["read", "--json", "--lines", "400", "--", this.terminal]);
      const waiting = !SECRET.includes(question.kind) || await waitsForSecret(this.pid);
      const { ok, value: record } = await apc(["get", "--json", "--", this.terminal]); // Last: whose terminal it is now.
      if (this.closed || this.byHand || isByHand(record) || this.step.screen !== screen) return;
      if (!ok || (value?.text ?? "").trimEnd() !== screen || !waiting) return this.to({ at: this.installing ? "installing" : "signing" });
      this.last = question.text;
      await this.send(question.kind === "trust" ? "yes" : text);
    } finally {
      this.answering = false;
    }
  }

  // The person answers in the terminal itself: from here on nothing is typed for them.
  async takeOver() {
    const { terminal } = this;
    if (!terminal) return null;
    // Every dialog on this terminal sees the label. Without it another could still type, so it does not open.
    const { ok } = await apc(["label", "--json", terminal, `${BY_HAND}=1`]);
    if (!ok || this.terminal !== terminal) return null;
    this.byHand = true;
    this.to({ at: "by-hand" });
    return terminal;
  }

  async ended(ok, screen) {
    const { installing, declined, terminal } = this;
    this.terminal = null;
    await apc(["rm", "--json", "--", terminal]);
    if (this.closed) return;
    this.installing = false;
    if (installing) installs.delete(plain(this.target));
    const answer = answerIn(screen);
    if (ok && (this.login || (this.again && !installing))) {
      // It ends well even when the machine is still not back: its list has the last word.
      this.until = Date.now() + BACK;
      this.told = null;
      this.to({ at: "connecting" });
    } else if (ok) this.arrive({ at: "ready", installed: installing, name: this.again?.name ?? answer?.name ?? await this.added() ?? this.target });
    else if (declined) this.to({ at: "missing", outdated: declined.outdated });
    // An update asks nothing: sign in, then the choice to install is there again.
    else if (installing && this.again && answer?.error?.kind === "needs_login" && canAsk()) return this.open(this.adding());
    else if (installing && !/Permission denied|Host key verification failed|REMOTE HOST/.test(screen)) this.fail("install", answer?.error?.message ?? screen);
    else this.fail("sign-in", screen);
  }

  // Waits for a machine that was signed in to again: asks once, when apollo-core tells of a change, and in the end.
  async back() {
    const told = JSON.stringify(machineRecords());
    if (told === this.told && Date.now() < this.until) return;
    this.told = told;
    const name = this.again?.name ?? this.target, machine = (await listed()).find((m) => m.name === name), needs = this.again && machine && lacks(machine);
    if (this.closed) return;
    if (needs) {
      this.until = null;
      return this.to({ at: "missing", outdated: needs === "incompatible" });
    }
    if (machine && !["connected", "needs_login"].includes(machine.state) && Date.now() < this.until) return;
    this.until = null;
    if (machine?.state === "connected") this.arrive({ at: "ready", name });
    else if (machine?.state === "needs_login" && !canAsk()) this.needsKey();
    else this.fail("sign-in", machine?.state === "needs_login" ? "Permission denied" : machine?.why ?? "no answer within 15 s");
  }

  async added() { return (await listed()).find((m) => sameTarget(m.target ?? "", this.target) && (this.again ? m.state === "connected" : m.state !== "disconnected"))?.name; }

  // Someone added it another way meanwhile. An install says itself when it is done.
  async check() {
    const waits = () => !this.login && !this.closed && !this.installing && !this.arriving && (this.terminal || ["missing", "failed"].includes(this.step.at));
    const name = waits() && await this.added();
    if (!name || !waits()) return;
    const { terminal } = this;
    this.terminal = null;
    this.arrive({ at: "ready", name });
    if (terminal) await this.end(terminal);
  }

  // `terminal.kill` goes out even while the app quits.
  async end(terminal) {
    run("terminal.kill", { terminal });
    await apc(["kill", "--json", "--", terminal]);
    await apc(["rm", "--json", "--", terminal]);
  }

  // Leaves. An install goes on, and is found again by its label.
  cancel() {
    this.closed = true;
    const terminal = this.terminal;
    this.terminal = null;
    if (terminal && !this.installing) return this.end(terminal);
  }
}

let marks = null;
// Whether ssh here marks what a server asks with (user@host).
function marksServers() {
  marks ??= exec("ssh", ["-V"]).then((r) => Number((r.stderr + r.stdout).match(/OpenSSH_(?:for_Windows_)?(\d+)/)?.[1]) >= 9, () => false);
  return marks;
}
