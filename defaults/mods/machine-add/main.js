// Add a device to your herd or connect a machine over SSH.
import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input, Scrollbar } from "gpui-base";
import { apc, exec, home, machineLabel, machineRecords, readTextFile, settings, shared, terminals, theme, props, closeOverlay, run } from "apollo";
import { HerdAdd } from "./herd.js";
import { SetupBox, iconButton, quietButton } from "./box.js";
import { address, FIND_CORE, shellArg } from "./questions.js";
import { RenameMachine } from "./rename.js";
import { isInstall, Setup } from "./setup.js";

const I = (name) => `mods/workspace-chrome/${name}.svg`;

// An Include's files, as ssh finds them: ~ is home, a relative path is
// under ~/.ssh, and a pattern matches files (through sh; none where there's no sh).
async function includeFiles(value) {
  const paths = (value.match(/"[^"]*"|\S+/g) ?? [])
    .map((p) => p.replace(/^"|"$/g, ""))
    .map((p) => (p.startsWith("~/") ? `${home()}/${p.slice(2)}` : p.startsWith("/") || /^[a-z]:[\\/]/i.test(p) ? p : `${home()}/.ssh/${p}`));
  const files = [];
  for (const p of paths) {
    if (!/[*?[]/.test(p)) {
      files.push(p);
      continue;
    }
    // From a Windows program, Git's sh gets the pattern already expanded, one
    // argument per file, unless a space made it quoted: then sh expands it, and
    // takes a backslash as an escape. So read every argument, never split one
    // at its spaces, and give sh slashes.
    const glob = /^[a-z]:/i.test(p) ? p.replace(/\\/g, "/") : p;
    const r = await exec("sh", ["-c", 'IFS=; for p in "$@"; do for f in $p; do [ -f "$f" ] && printf "%s\\n" "$f"; done; done', "sh", glob]).catch(() => null);
    files.push(...(r?.stdout ?? "").split("\n").filter(Boolean));
  }
  return files;
}

// Host entries people can pick: named ones, not patterns, from the file
// and the files it includes (ssh stops 16 deep).
async function parseConfig(text, hosts = [], depth = 0) {
  let cur = null;
  for (const raw of (text ?? "").split("\n")) {
    const m = raw.trim().match(/^([^\s#=]+)\s*=?\s*(.*)$/);
    if (!m) continue;
    const [key, value] = [m[1].toLowerCase(), m[2].trim()];
    if (key === "host" || key === "match") {
      const names = key === "host" ? value.split(/\s+/).filter((h) => h && !/[*?!]/.test(h) && !hosts.some((x) => x.alias === h || x.aliases.includes(h))) : [];
      cur = names.length ? { alias: names[0], aliases: names.slice(1), hostname: null, user: null } : null;
      if (cur) hosts.push(cur);
    } else if (key === "include" && depth < 16) {
      for (const f of await includeFiles(value)) await parseConfig(await readTextFile(f).catch(() => null), hosts, depth + 1);
    } else if (cur && key === "hostname") cur.hostname = value;
    else if (cur && key === "user") cur.user = value;
  }
  return hosts;
}

function rgb(hex) {
  const value = hex.slice(1, 7);
  return [0, 2, 4].map(offset => parseInt(value.slice(offset, offset + 2), 16));
}

function mix(from, to, amount) {
  const end = rgb(to);
  return "#" + rgb(from).map((value, i) =>
    Math.round(value + (end[i] - value) * amount).toString(16).padStart(2, "0")
  ).join("");
}

function luminance(color) {
  const [r, g, b] = rgb(color).map(value => {
    const channel = value / 255;
    return channel <= 0.04045 ? channel / 12.92 : ((channel + 0.055) / 1.055) ** 2.4;
  });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b;
}

function contrast(a, b) {
  const light = Math.max(a, b);
  const dark = Math.min(a, b);
  return (light + 0.05) / (dark + 0.05);
}

// Keep the surface and text colors in sync with Settings, which loads separately.
export function surfaces(t) {
  // Some layouts use a terminal background that cannot carry chrome text.
  const foregroundLuminance = luminance(t.foreground);
  const base = [t.background, t.popover, t.surface].find(color =>
    color && contrast(foregroundLuminance, luminance(color)) >= 4.5
  ) ?? t.background;
  const dark = luminance(base) < 0.179;
  const tintInk = contrast(foregroundLuminance, luminance(base)) >= 4.5
    ? t.foreground : dark ? "#ffffff" : "#000000";
  const tint = amount => mix(base, tintInk, amount);
  const canvas = dark ? base : tint(0.033);
  const card = dark ? tint(0.055) : base;
  const canvasLuminance = luminance(canvas);
  const cardLuminance = luminance(card);
  const ink = cardLuminance < 0.179 ? "#ffffff" : "#000000";
  const readable = color => {
    if (!color) return ink;
    for (let step = 0; step < 10; step++) {
      const candidate = step === 0 ? color : mix(color, ink, step / 10);
      const light = luminance(candidate);
      if (contrast(light, canvasLuminance) >= 4.5 && contrast(light, cardLuminance) >= 4.5) return candidate;
    }
    return ink;
  };
  const foreground = readable(t.foreground);
  const muted = readable(t.muted);
  const dim = readable(tint(dark ? 0.55 : 0.61));
  const danger = readable(t.blocked);
  const control = tint(dark ? 0.11 : 0.055);
  const controlHover = tint(dark ? 0.17 : 0.095);
  return { canvas, card, control, controlHover, foreground, muted, dim, danger };
}

const herdEnabled = () => Boolean(shared("herd.enabled"));

export default class MachineAdd extends View {
  init(_props, cx) {
    const options = props();
    if (options?.part) return; // The bar of the terminal dialog: nothing to keep.
    this.fromSettings = options?.from === "settings";
    this.herdOn = herdEnabled();
    this.tab = !this.herdOn || options?.tab === "ssh" ? "ssh" : "herd";
    this.hosts = null;
    this.added = [];
    this.box = null; // The machine being set up, in the list's place.
    this.problem = null; // Why what was typed is no address.
    this.refreshing = false;
    this.typed = "";
    this.input = InputState.new({ placeholder: "user@host" });
    this.input.on("change", (_e, cx) => { this.typed = this.input.value(); this.problem = null; cx.notify(); });
    this.input.on("submit", (_e, cx) => this.add(this.typed, cx));
    this.inputFocused = false;
    this.input.on("focus", (_e, cx) => { this.inputFocused = true; cx.notify(); });
    this.input.on("blur", (_e, cx) => { this.inputFocused = false; cx.notify(); });
    this.macs = {}; // target -> { name, core } for an added Mac
    this.opened = {};
    this.handle = cx.focus_handle();
    if (options?.rename) {
      this.rename = new RenameMachine(options.rename, options.target ?? null, (cx) => this.dismiss(cx));
      return;
    }
    this.handle.focus();
    if (options?.login) this.open(options.login, true, cx);
    else if (options?.connect) this.open(options.connect.target, false, cx, options.connect);
    else if (options?.address) this.add(options.address, cx);
    else if (this.tab === "herd") this.herd = new HerdAdd(this, options, cx);
    else cx.timer.after(150, () => { if (this.tab === "ssh" && !this.box) this.input.focus(); });
    cx.spawn(async (cx) => {
      this.hosts = await parseConfig(await readTextFile(`${home()}/.ssh/config`).catch(() => null));
      await this.refresh();
      cx.notify();
    });
    cx.timer.every(3000, (cx) => {
      if ((!this.box && !this.added.length) || this.refreshing) return;
      // Asked again only when apollo-core told of a change, or the setup came to another step.
      const told = JSON.stringify([machineRecords(), this.box?.setup.step.at]);
      if (told === this.told) return;
      this.told = told;
      this.refreshing = true;
      cx.spawn(async (cx) => {
        try {
          await this.refresh();
          await this.box?.setup.check();
          cx.notify();
        } finally {
          this.refreshing = false;
        }
      });
    });
  }

  async refresh() {
    const r = await apc(["machine", "ls", "--json"]).catch(() => null);
    try {
      this.added = r?.code === 0 ? (JSON.parse(r.stdout).machines ?? []).filter((m) => !m.temporary && !m.network && m.state !== "disconnected") : [];
    } catch {
      this.added = [];
    }
  }

  isAdded(target) {
    return this.added.some((m) => m.target === target || m.name === target || m.host === target);
  }

  add(text, cx) {
    if (!text.trim() || this.box) return;
    this.tab = "ssh";
    const target = address(text);
    if (!target) {
      this.problem = "Only -p and -l work here. Put other SSH options in ~/.ssh/config, then add the machine by its name there.";
      cx.notify();
      return;
    }
    this.open(target, false, cx);
  }

  // Shows one machine's setup in the list's place, and keeps it going.
  open(target, login, cx, again = null) {
    const setup = new Setup(target, { login, again, changed: () => { this.changed = true; this.box?.arrived(); } });
    this.box = new SetupBox(setup, this, cx);
    this.box.arrived();
    let look = 0;
    this.watch = cx.timer.every(200, (cx) => {
      const { box } = this;
      if (!box) return;
      if (look++ % 2) cx.spawn(() => box.setup.tick());
      const { step } = box.setup;
      // The clock of an install moves once a second.
      if (this.changed) {
        this.changed = false;
        if (step.at === "ready") cx.spawn(async (cx) => {
          await this.refresh();
          if (!setup.login) await this.checkMac(step.name);
          cx.notify();
        });
      } else if (step.at !== "installing" || look % 5) return;
      cx.notify();
    });
    cx.spawn(() => setup.start());
    cx.notify();
  }

  // Back to the list. A sign-in ends; an install goes on, and its row says so.
  leave(cx) {
    if (!this.box || this.box.setup.login) return this.dismiss(cx);
    const { step } = this.box.setup;
    this.watch?.cancel?.();
    this.box.close();
    this.box = null;
    if (step.at === "ready") {
      this.input.set_value("");
      this.typed = "";
    }
    this.input.focus();
    cx.spawn(async (cx) => { await this.refresh(); cx.notify(); });
    cx.notify();
  }

  installing(target) {
    return terminals().some((t) => t.state === "live" && t.labels?.["apollo.machine"] === target && isInstall(t));
  }

  // The address in the ssh config, for a machine added by its name there.
  addressOf(target) {
    const host = this.hosts?.find((h) => h.alias === target);
    if (host) return [host.user, host.hostname].filter(Boolean).join("@");
    return this.added.find((m) => m.name === target)?.target ?? target;
  }

  // macOS asks on its own screen before anything reads Desktop, Documents
  // or Downloads, and the asking program waits: say so once, with the way
  // to allow it for good.
  async checkMac(target) {
    const m = this.added.find((x) => x.target === target || x.name === target);
    if (!m) return;
    const r = await exec("sh", ["-c", `uname; ${FIND_CORE}; echo "\${p:-$HOME/.local/bin/apollo-core}"`], { on: m.name }).catch(() => null);
    const [os, core] = (r?.stdout ?? "").trim().split("\n");
    if (os === "Darwin") this.macs[target] = { name: m.name, core: core ?? "~/.local/bin/apollo-core" };
  }

  logoutCard(t, m) {
    const command = `sudo loginctl enable-linger -- ${shellArg(m.logout_linger_user ?? "<user>")}`;
    return v_flex().id(`ma-logout-${m.name}`).mx(10).mb(8).p(12).gap(8).rounded(10)
      .bg(t.blocked + "14").border_1().border_color(t.blocked + "40")
      .child(div().text_size("normal").font_semibold().text_color(t.foreground).child(`Agents on ${machineLabel(m.name)} stop when you disconnect`))
      .child(div().text_size("normal").line_height(1.4).text_color(t.muted)
        .child("The server ends your programs when your last login closes, for example when your laptop sleeps."))
      .child(div().text_size("normal").text_color(t.muted).child(`Run this on ${machineLabel(m.name)} once:`))
      .child(h_flex().gap(8).items_center()
        .child(div().flex_1().min_w(0).text_size("small").text_color(t.foreground).child(command))
        .child(quietButton(t, `ma-logout-copy-${m.name}`, this.copiedCommand === command ? "Copied" : "Copy", t.canvas,
          (_e, cx) => { cx.write_to_clipboard(command); this.copiedCommand = command; cx.notify(); })));
  }

  macCard(t, target) {
    const mac = this.macs[target];
    return v_flex()
      .mx(10)
      .mb(8)
      .p(12)
      .gap(8)
      .rounded(10)
      .bg(t.blocked + "14")
      .border_1()
      .border_color(t.blocked + "40")
      .child(div().text_size("normal").font_semibold().text_color(t.foreground).child(`${machineLabel(mac.name)} is a Mac: allow its folders once`))
      .child(
        div()
          .text_size("normal")
          .line_height(1.4)
          .text_color(t.muted)
          .child("macOS asks on the Mac's own screen before an agent reads Desktop, Documents or Downloads, and waits until someone answers. Give apollo-core Full Disk Access there and it never asks again: in the list, press + and pick this file:"),
      )
      .child(div().px(8).py(4).rounded(6).bg(t.canvas).border_1().border_color(t.border).text_size("small").text_color(t.foreground).child(mac.core))
      .child(
        h_flex()
          .gap(8)
          .items_center()
          .child(
            quietButton(t, `ma-mac-${target}`, `Open the setting on ${machineLabel(mac.name)}`, t.canvas, (_e, cx) => {
              exec("open", ["x-apple.systempreferences:com.apple.preference.security?Privacy_AllFiles"], { on: mac.name }).catch(() => null);
              this.opened[target] = true;
              cx.notify();
            }),
          )
          .when(Boolean(this.opened[target]), (el) => el.child(div().text_size("small").text_color(t.dim).child("It's open on the Mac's screen."))),
      );
  }

  dismiss(cx) {
    if (this.dismissing) return;
    const id = props().overlay;
    const finish = () => {
      closeOverlay(id);
      if (this.fromSettings) run("app.settings", { section: "machines" });
    };
    this.dismissing = true;
    if (!this.herd) { finish(); return; }
    cx.spawn(async (cx) => {
      // Said once for every invite: the person can leave all the same.
      if (await this.herd.close() || this.warned === this.herd.ticket) return finish();
      this.warned = this.herd.ticket;
      this.dismissing = false;
      if (this.box) this.leave(cx);
      this.selectTab("herd", cx);
      cx.notify();
    });
    cx.notify();
  }

  close() {
    return Promise.all([this.herd?.close(), this.box?.close()]);
  }

  selectTab(tab, cx) {
    if (this.tab === tab) return;
    this.tab = tab;
    if (tab === "ssh") this.input.focus();
    else {
      this.input.blur();
      this.handle.focus();
      this.herd ??= new HerdAdd(this, {}, cx);
    }
    cx.notify();
  }

  tabs(t) {
    return h_flex().gap(3).p(3).rounded(8).bg(t.canvas)
      .children([["herd", "Your herd"], ["ssh", "Over SSH"]].map(([tab, label]) =>
        h_flex().id("ma-tab-" + tab).flex_1().h(29).gap(7).items_center().justify_center().rounded(6)
          .cursor_pointer().hover(s => s.bg(t.controlHover))
          .when(this.tab === tab, el => el.bg(t.control).text_color(t.foreground))
          .when(this.tab !== tab, el => el.text_color(t.muted))
          .on_click((_e, cx) => this.selectTab(tab, cx))
          .child(div().text_size("normal").font_medium().child(label))
          .when(tab === "herd" && this.herd?.status?.joined === false, el => el.child(div().px(5).rounded(4).bg(t.accent + "24")
            .text_color(t.accent).text_size("small").child("Recommended")))));
  }

  key(e, cx) {
    if (e.key === "escape") { this.leave(cx); cx.stop_propagation(); }
  }

  row(t, target, label, sub) {
    const st = this.installing(target);
    const done = this.isAdded(target);
    const machine = this.added.find(m => m.target === target || m.name === target || m.host === target);
    const right = done
      ? h_flex().gap(5).items_center().text_size("small").text_color(t.ansi2).child(svg(I("circle-check")).size(13)).child("Added")
      : st
        ? h_flex().gap(6).items_center().text_size("small").text_color(t.muted).child(svg(I("spinner")).size(12).text_color(t.working).spin(900)).child("Installing")
        : div()
              .id(`ma-add-${target}`)
              .px(10)
              .h(26)
              .flex()
              .items_center()
              .rounded(7)
              .border_1()
              .border_color(t.input)
              .bg(t.control)
              .text_size("small")
              .font_medium()
              .cursor_pointer()
              .hover((s) => s.bg(t.controlHover))
              .on_click((_e, cx) => this.add(target, cx))
              .child("Add");
    const idle = !done; // One that installs shows how far it is.
    return v_flex()
      .flex_none()
      .child(
        h_flex()
          .id(`ma-row-${target}`)
          .h(40)
          .px(10)
          .gap(10)
          .items_center()
          .rounded(8)
          .when(idle, (el) => el.cursor_pointer().hover(s => s.bg(t.controlHover)).on_click((_e, cx) => this.add(target, cx)))
          .child(svg(I("server")).size(15).text_color(t.muted))
          .child(div().flex_none().text_size("normal").text_color(t.foreground).child(label))
          .child(div().flex_1().min_w(0).truncate().text_size("small").text_color(t.dim).child(sub ?? ""))
          .child(right),
      )
      .when(Boolean(this.macs[machine?.name]), (el) => el.child(this.macCard(t, machine.name)))
      .when(machine?.keeps_running_after_logout === false, el => el.child(this.logoutCard(t, machine)));
  }

  ssh(t) {
    const hosts = this.hosts ?? [];
    return v_flex().min_h(0)
      .child(div().pt(16).pb(6).text_size("small").font_medium().text_color(t.dim).child(hosts.length ? "From your ssh config" : "Your ssh config lists no hosts"))
      .child(
        v_flex()
          .id("ma-hosts")
          .max_h(280)
          .min_h(0)
          .flex_shrink(1)
          .overflow_y_scroll()
          .children(
            this.hosts === null
              ? [div().px(10).py(8).text_size("normal").text_color(t.dim).child("Reading ~/.ssh/config…")]
              : hosts.filter(h => !this.isAdded(h.alias)).map((h) => this.row(t, h.alias, h.alias, [h.user, h.hostname].filter(Boolean).join("@") || (h.aliases.length ? `also ${h.aliases.join(", ")}` : ""))),
          ),
      )
      .when(this.added.length > 0, el => el.child(v_flex().id("ma-added").max_h(280).min_h(0).overflow_y_scroll()
        .children(this.added.map(m => this.row(t, m.target, machineLabel(m.name), m.target)))))
      .child(div().pt(14).pb(6).text_size("small").font_medium().text_color(t.dim).child("Or type how ssh reaches it"))
      .child(
        h_flex()
          .gap(8)
          .child(
            Input.new(this.input)
              .flex_1()
              .h(34)
              .px(10)
              .gap(6)
              .items_center()
              .rounded(8)
              .border_1()
              .border_color(this.inputFocused ? t.accent : t.input)
              .bg(t.canvas)
              .text_size("normal")
              .text_color(t.foreground),
          )
          .child(
            div()
              .id("ma-add-typed")
              .h(34)
              .px(14)
              .flex()
              .items_center()
              .rounded(8)
              .bg(t.accent)
              .text_color(t.accent_foreground)
              .text_size("normal")
              .font_medium()
              .when(!this.typed.trim(), (el) => el.opacity(0.4))
              .cursor_pointer().hover(s => s.opacity(0.9))
              .on_click((_e, cx) => this.add(this.typed, cx))
              .child("Add"),
          ),
      )
      .when(Boolean(this.problem), (el) => el.child(div().pt(6).text_size("small").line_height(1.3).text_color(t.danger).child(this.problem)));
  }

  // Over the live terminal, when the person answers there: whose it is, and a way out.
  terminalBar(t) {
    const { name, overlay } = props();
    return h_flex().size_full().px(14).gap(9).items_center().bg(t.canvas).border_b(1).border_color(t.border)
      .child(svg(I("terminal")).size(14).flex_none().text_color(t.muted))
      .child(div().flex_1().min_w(0).truncate().text_size("normal").font_medium().text_color(t.foreground).child(`Answer ${name} here`))
      .child(iconButton(t, "ma-terminal-close", "x", "Close the terminal", () => closeOverlay(overlay)));
  }

  // What a machine that was just added needs once.
  notes(t) {
    const { step } = this.box.setup;
    if (step.at !== "ready") return [];
    const machine = this.added.find((m) => m.name === step.name);
    return [this.macs[step.name] && this.macCard(t, step.name), machine?.keeps_running_after_logout === false && this.logoutCard(t, machine)].filter(Boolean);
  }

  setup(t) {
    const notes = this.notes(t), { login } = this.box.setup;
    return v_flex().id("machine-add").track_focus(this.handle)
      .on_key_down((e, cx) => this.key(e, cx))
      .on_action("overlay.close", (_e, cx) => { this.leave(cx); cx.stop_propagation(); })
      .on_size_change((size, cx) => { this.width = size.width / (settings()?.zoom || 1); cx.notify(); })
      .w_full().min_h(0).max_h(620)
      .p(16).gap(12).bg(t.canvas).text_color(t.foreground)
      .child(h_flex().flex_none().gap(6).items_center()
        .when(!login, el => el.child(iconButton(t, "ma-back", "chevron-left", "Back to the list", (_e, cx) => this.leave(cx)).ml(-6)))
        .child(div().flex_1().min_w(0).truncate().text_size("big").font_semibold().child(login ? "Sign in" : "Add a machine"))
        .child(iconButton(t, "ma-esc", "x", login ? "Close Sign in" : "Close Add a machine", (_e, cx) => this.dismiss(cx))))
      .child(this.box.render(t, this.width !== undefined && this.width < 560))
      .when(notes.length > 0, el => el.child(v_flex().relative().w_full().min_h(0).flex_shrink(1)
        .child(v_flex().id("ma-notes").w_full().min_h(0).flex_shrink(1).overflow_y_scroll().children(notes))
        .child(Scrollbar.vertical("ma-notes").mode("always").absolute().inset_0())));
  }

  render() {
    const colors = theme();
    const t = { ...colors, ...surfaces(colors) };
    if (props()?.part) return this.terminalBar(t);
    if (this.box) return this.setup(t);
    if (this.rename) return v_flex().id("machine-add").track_focus(this.handle)
      .on_key_down((e, cx) => { if (e.key === "escape") { this.dismiss(cx); cx.stop_propagation(); } })
      .on_action("overlay.close", (_e, cx) => { this.dismiss(cx); cx.stop_propagation(); })
      .w_full().min_h(0).p(16).bg(t.canvas).text_color(t.foreground).child(this.rename.render(t));
    const title = this.tab === "ssh" ? "Add a machine" : this.herd?.title ?? "Add a machine";
    return v_flex().id("machine-add").track_focus(this.handle)
      .on_key_down((e, cx) => this.key(e, cx))
      .on_action("overlay.close", (_e, cx) => { this.dismiss(cx); cx.stop_propagation(); }).w_full().min_h(0)
      .max_h(620)
      .overflow_y_scroll().p(16).gap(10).bg(t.canvas).text_color(t.foreground)
      .child(h_flex().gap(10).items_center()
        .when(this.fromSettings, el => el.child(div().id("ma-settings-back").px(8).py(4).rounded(6)
          .text_size("normal").text_color(t.dim).cursor_pointer().hover(s => s.bg(t.controlHover).text_color(t.foreground))
          .on_click((_e, cx) => this.dismiss(cx)).child(this.herdOn ? "‹ Your herd" : "‹ Machines")))
        .when(this.fromSettings, el => el.child(div().text_size("normal").text_color(t.dim).child("/")))
        .child(div().flex_1().min_w(0).truncate().text_size("big").font_semibold().child(title))
        .child(div().id("ma-esc").size(28).min_w(28).rounded(7).flex().items_center().justify_center().text_color(t.dim)
          .cursor_pointer().role("button").accessibility_label("Close Add a machine")
          .hover(s => s.bg(t.controlHover).text_color(t.foreground)).on_click((_e, cx) => this.dismiss(cx))
          .child(svg(I("x")).size(15))))
      .when(this.dismissing, el => el.child(div().text_size("small").text_color(t.muted).child("Closing…")))
      .when(!this.dismissing, el => el.when(this.herdOn, row => row.child(this.tabs(t)))
        .child(this.tab === "ssh" ? this.ssh(t) : this.herd.render(t)));
  }
}
