// Setting up one machine: connect, sign in, install herdr-core, ready. No drawing here.
//
// herdr-core says what is missing as JSON, but asks for passwords and trust only in a terminal.
// So signing in and installing run it in a hidden one: this reads its screen, and sends what the
// person answers over the app's own connection to the core.
import { exec, run, sendText, settings, terminals, window } from "herdr";
import { explain, hostOf, question, sameTarget, shortened, shown, sshCommand } from "./questions.js";

const LABEL = "apollo.machine", BY_HAND = "apollo.by-hand";
// Installs started here, by machine: the window hears of a new terminal a moment later.
const installs = new Map();
const SETTLED = 1000, UNKNOWN = 4000, LONG = 15000, BACK = 15000; // ms
const SECRET = ["password", "passphrase", "pin", "code"];

async function hc(args, timeout = 60000) {
  const r = await exec("hc", args, { timeout }).catch((e) => ({ code: 1, stdout: "", stderr: String(e?.message ?? e) }));
  let value = null;
  try { value = JSON.parse(r.stdout || r.stderr); } catch {}
  return { ok: r.code === 0, value, error: value?.error ?? { message: (r.stderr || r.stdout).trim() } };
}
// The answer herdr-core ends with. What a server printed comes before it, whatever it looks like.
function answerIn(screen) {
  const lines = screen.split("\n"), at = lines.findLastIndex((l) => l.startsWith("{"));
  try { return JSON.parse(lines.slice(at).join("")); } catch { return null; }
}
const listed = async () => (await hc(["machine", "ls", "--json"])).value?.machines ?? [];

// Whether ssh is waiting for a secret right now: only then has it turned echo off on its terminal.
// Until it is answered it reads nothing from the network and prints nothing, and what was typed
// before is dropped. So text a server printed to look like such a question never gets an answer.
async function waitsForSecret(pid) {
  const r = await exec("sh", ["-c", 'stty -a < "/dev/$(ps -o tty= -p "$1" | tr -d " ")"', "sh", String(pid)]).catch(() => null);
  return r?.code === 0 && /(^|\s)-echo(\s|;|$)/.test(r.stdout);
}

// herdr-core can't ask on Windows: ssh there does not share a login.
const canAsk = () => window()?.platform !== "windows" || Boolean(settings()?.wsl);

const isInstall = (t) => Boolean(t.argv?.includes("--install"));

export class Setup {
  // `login`: a machine added before, to sign in to again.
  constructor(target, { login = false, changed }) {
    Object.assign(this, { target, login, changed, terminal: null, step: { at: "connecting" } });
  }

  // What to call it in a sentence.
  get x() { return shortened(this.login ? this.target : hostOf(this.target)); }

  to(step) {
    if (this.closed) return;
    this.step = step;
    this.changed();
  }

  fail(during, text) {
    const x = this.x;
    this.to({ at: "failed", during, ...(during === "install"
      ? { title: `Couldn't install herdr-core on ${x}`, hint: `You are connected, but the copy failed. ${x} said:`, said: shown(text, 3) || "Nothing." }
      : explain(text, this.target)) });
  }

  async start() {
    this.to({ at: "connecting" });
    if (await this.resume()) return;
    const left = this.running().find((t) => !isInstall(t));
    if (left) await this.end(left.address);
    if (this.login) return this.open(["login", "--json", "--", this.target]);
    const { ok, value, error } = await hc(["machine", "add", "--json", "--", this.target]);
    if (this.closed) return;
    const text = String(error.message ?? ""), untrusted = text.includes("Host key verification failed");
    if (ok) this.to({ at: "ready", name: value.name });
    else if (error.kind === "hc_missing" || error.kind === "incompatible") this.to({ at: "missing", outdated: error.kind === "incompatible" });
    else if (canAsk() && (untrusted || error.kind === "needs_login")) return this.open(["add", "--json", "--", this.target]);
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
    // Another dialog may have started one while this one looked; nothing waits between the two.
    while (!await this.resume()) if (!installs.has(this.target)) return this.open(["add", "--install", "--json", "--", this.target], true);
  }

  // This machine's hidden terminals on this computer: other screens' are on theirs.
  running() {
    return terminals().filter((t) => t.labels?.[LABEL] === this.target && t.state === "live" && !t.address.includes("/"));
  }

  // Picks up an install that still runs, so there is never a second one.
  async resume() {
    if (this.login) return false;
    const entry = installs.get(this.target), started = await entry;
    let found = this.running().find(isInstall);
    if (!found && started) found = (await hc(["get", "--json", "--", started])).value;
    if (this.closed) return true;
    if (found?.state !== "live") {
      if (installs.get(this.target) === entry) installs.delete(this.target);
      return false;
    }
    this.watch(found.address, true, found);
    return true;
  }

  async open(command, installing = false) {
    this.until = null;
    this.to({ at: installing ? "installing" : "signing" });
    const run = (program) => hc(["run", "--json", "--bg", "--no-parent", "--label", `${LABEL}=${this.target}`, "--", program, "machine", ...command]);
    // `hc` is a link that a Windows zip and some packages leave out, or the only name they give.
    const starting = run("herdr-core").then((r) => r.ok ? r : run("hc"));
    if (installing) installs.set(this.target, starting.then((r) => r.value?.address));
    const { ok, value, error } = await starting;
    if (!ok || !value?.address) return this.fail(installing ? "install" : "sign-in", String(error.message ?? ""));
    this.watch(value.address, installing);
    if (this.closed) this.cancel();
  }

  watch(terminal, installing, { labels, created_ms } = {}) {
    const byHand = Boolean(labels?.[BY_HAND]);
    this.began = created_ms ?? Date.now();
    Object.assign(this, { terminal, installing, screen: null, sent: null, from: 0, last: null, declined: null, byHand });
    this.to({ at: byHand ? "by-hand" : installing ? "installing" : "signing" });
  }

  // Looks at the terminal. The view calls it a few times a second.
  async tick() {
    const terminal = this.terminal;
    if (this.looking || this.closed || !(terminal || this.until)) return;
    this.looking = true;
    try {
      if (!terminal) return await this.back();
      const { ok, value: record, error } = await hc(["get", "--json", "--", terminal]);
      // Not heard is not ended: only a terminal that is gone, or says so, is.
      if (!ok && error.kind !== "not_found") return;
      const { value: read } = await hc(["read", "--json", "--lines", "400", "--", terminal]);
      if (this.closed || this.terminal !== terminal) return;
      const screen = (read?.text ?? "").trimEnd();
      this.pid = record?.pid;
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
    else if (this.installing && still > LONG && !this.step.said && !/[:?)\]>]$/.test(screen)) this.to({ at: "installing", said: true }); // The person may look.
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
      const { value } = await hc(["read", "--json", "--lines", "400", "--", this.terminal]);
      if (this.closed || this.byHand || this.step.screen !== screen) return;
      const waiting = !SECRET.includes(question.kind) || await waitsForSecret(this.pid);
      if (this.closed || this.byHand || this.step.screen !== screen) return;
      if ((value?.text ?? "").trimEnd() !== screen || !waiting) return this.to({ at: this.installing ? "installing" : "signing" });
      this.last = question.text;
      await this.send(question.kind === "trust" ? "yes" : text);
    } finally {
      this.answering = false;
    }
  }

  // The person answers in the terminal itself: from here on nothing is typed for them.
  takeOver() {
    this.byHand = true;
    if (this.terminal) hc(["label", "--json", this.terminal, `${BY_HAND}=1`]); // Also once this dialog was closed.
    this.to({ at: "by-hand" });
    return this.terminal;
  }

  async ended(ok, screen) {
    const { installing, declined, terminal } = this;
    this.terminal = null;
    await hc(["rm", "--json", "--", terminal]);
    if (this.closed) return;
    if (installing) installs.delete(this.target);
    const answer = answerIn(screen);
    if (ok && this.login) {
      // It ends well even when the machine is still not back: its list has the last word.
      this.until = Date.now() + BACK;
      this.to({ at: "connecting" });
    } else if (ok) this.to({ at: "ready", installed: installing, name: answer?.name ?? await this.added() ?? this.target });
    else if (declined) this.to({ at: "missing", outdated: declined.outdated });
    else if (installing && !/Permission denied|Host key verification failed|REMOTE HOST/.test(screen)) this.fail("install", answer?.error?.message ?? screen);
    else this.fail("sign-in", screen);
  }

  // Waits for a machine that was signed in to again.
  async back() {
    const machine = (await listed()).find((m) => m.name === this.target);
    if (this.closed || (machine && !["connected", "needs_login"].includes(machine.state) && Date.now() < this.until)) return;
    this.until = null;
    if (machine?.state === "connected") this.to({ at: "ready", name: this.target });
    else if (machine?.state === "needs_login" && !canAsk()) this.needsKey();
    else this.fail("sign-in", machine?.state === "needs_login" ? "Permission denied" : machine?.why ?? "no answer within 15 s");
  }

  async added() { return (await listed()).find((m) => sameTarget(m.target ?? "", this.target))?.name; }

  // Someone added it another way meanwhile. An install says itself when it is done.
  async check() {
    const waits = () => !this.login && !this.closed && !["connecting", "installing", "ready"].includes(this.step.at) && !this.installing;
    const name = waits() && await this.added();
    if (!name || !waits()) return;
    const { terminal } = this;
    this.terminal = null;
    this.to({ at: "ready", name });
    if (terminal) await this.end(terminal);
  }

  // `terminal.kill` goes out even while the app quits.
  async end(terminal) {
    run("terminal.kill", { terminal });
    await hc(["kill", "--json", "--", terminal]);
    await hc(["rm", "--json", "--", terminal]);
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
