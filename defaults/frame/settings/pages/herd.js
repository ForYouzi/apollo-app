import { div, svg } from "gpui-kit";
import { v_flex, h_flex, Popup } from "gpui-base";
import { apc, exec, machineLabel, machineRecords, machines, run, updates, settings, setShared, shared, openOverlay, window } from "apollo";

async function herdCommand(args) {
  const r = await apc(["--json", ...args]);
  let value;
  try { value = JSON.parse(r.stdout || r.stderr); } catch {}
  if (r.code === 0 && value) return value;
  throw Object.assign(new Error(value?.error?.message ?? (r.stderr || r.stdout || "apollo-core didn't answer.").trim()),
    { kind: value?.error?.kind });
}

function accessLabel(member) {
  return member.outbound === "everyone" && !member.expires_at ? "Full access" : "Limited access";
}

function herdAddAction(status) {
  if (!status || status.error || status.equivocated || ["removed", "equivocated"].includes(status.sync_state)) return null;
  if (status.joined === false) return "setup";
  if (status.joined && status.admin && status.sync_state === "connected" && !["cut", "expired"].includes(status.relay_state)) return "invite";
  return null;
}

// How a machine is called now: it can get another name while something is done to it.
const machineById = id => id && machineRecords()?.find(m => m.id === id);

export const herdEnabled = () => Boolean(shared("herd.enabled"));

export const herdPage = {
  initHerd() {
    this.machineList = null;
    this.machineBusy = {};
    this.machineResults = {};
    this.wslDistros = [];
  },

  enterHerd(cx) {
    cx.spawn(async (cx) => {
      await Promise.all([this.loadMachines(), window()?.platform === "windows" && this.loadWsl()]);
      cx.notify();
    });
    // Only the herd has to be asked again: apollo-core tells of the machines.
    this.machinePoll = cx.timer.every(3000, (cx) => {
      if (!herdEnabled() || this.section !== "machines" || !window()?.visible || this.herdBusy || Object.keys(this.machineBusy).length) return;
      cx.spawn(async (cx) => {
        await this.loadMachines(false);
        cx.notify();
      });
    });
  },

  // The list as apollo-core told it since it was asked for.
  followMachines() {
    const records = machineRecords(), told = JSON.stringify(records);
    if (told === this.machinesTold || !(records || this.machinesTold)) return;
    this.machinesTold = told;
    if (!records) { // It is gone, and what it was doing with it.
      this.machineList = this.machineList.map(({ updating, ...m }) => m);
      return;
    }
    this.machineList = records;
    this.machineError = null;
  },

  leaveHerd() {
    this.machinePoll?.cancel();
    this.machinePoll = null;
    this.copyReset?.cancel();
    this.copyReset = null;
    this.copied = null;
  },

  cancelHerdEdit() {
    if (!this.machineEdit && !this.herdConfirm) return false;
    this.machineEdit = null;
    this.herdConfirm = null;
    return true;
  },

  copyHerdText(text, cx) {
    cx.write_to_clipboard(text);
    this.copyReset?.cancel();
    this.copied = text;
    this.copyReset = cx.timer.after(1800, (cx) => {
      this.copied = null;
      cx.notify();
    });
    cx.notify();
  },

  openMachineAdd(tab, herdSsh, more) {
    const { width } = globalThis.window.viewport_size();
    const zoom = settings().zoom;
    this.closeWindow();
    openOverlay({
      mod: "machine-add", kind: "dialog", modal: true,
      width: Math.min(more?.rename ? 460 : 920, Math.max(1, width / zoom - 24)),
      props: { from: "settings", tab, herdSsh, ...more },
    });
  },

  loadMachines(list = true) {
    if (!this.machineLoad) {
      this.machineLoad = this.readMachines(list).finally(() => { this.machineLoad = null; });
    }
    return this.machineLoad;
  },

  async readMachines(all) {
    const herd = herdEnabled() ? herdCommand(["network", "status"]).catch(error => ({ error })) : Promise.resolve(null);
    const told = JSON.stringify(machineRecords());
    try {
      if (!all) return;
      const r = await apc(["machine", "ls", "--json"]);
      if (machineRecords() && JSON.stringify(machineRecords()) !== told) return; // Told meanwhile: newer than this answer.
      if (r.code !== 0) throw new Error(r.stderr || r.stdout || "Couldn't read machines.");
      const list = JSON.parse(r.stdout).machines;
      if (!Array.isArray(list)) throw new Error("Couldn't read machines.");
      this.machineList = list;
      this.machineError = null;
    } catch (e) {
      this.machineError = String(e);
    } finally {
      this.herd = await herd;
    }
  },

  async refreshMachines() {
    await this.machineLoad;
    await this.loadMachines();
  },

  async loadWsl() {
    try {
      const w = await exec("wsl.exe", ["--list", "--quiet"]);
      if (w.code !== 0) throw new Error(w.stderr || w.stdout || `wsl.exe exited with ${w.code}`);
      this.wslListError = null;
      this.wslDistros = w.stdout
        .split(/\r?\n/)
        .map((s) => s.replace(/\0/g, "").trim())
        .filter((s, i, all) => s && !["docker-desktop", "docker-desktop-data"].includes(s.toLowerCase()) && all.findIndex((d) => d.toLowerCase() === s.toLowerCase()) === i);
    } catch (e) { this.wslListError = `Couldn't list WSL distros: ${String(e)}`; }
  },

  machineAction(machine, action, cx) {
    if (this.machineBusy[machine]) return;
    this.machineBusy[machine] = action;
    delete this.machineResults[machine];
    this.machineEdit = null;
    this.handle.focus();
    cx.notify();
    const id = machineRecords()?.find(m => m.name === machine)?.id, name = () => machineById(id)?.name ?? machine;
    cx.spawn(async (cx) => {
      try {
        const args = ["machine", action, machine];
        const r = await (action === "update" ? this.updateMachine(id, args, cx) : apc(args));
        let payload = null;
        try { payload = JSON.parse(r.stdout || r.stderr); } catch {}
        if (r.code !== 0) throw new Error(payload?.error?.message || (r.stderr || r.stdout || "It didn't work.").trim());
        const message = action === "update"
          ? `Updated ${machineLabel(name())}${payload?.version ? ` to apc ${payload.version.replace("apollo-core ", "")}` : ""}; its terminals kept running.`
          : `Removed ${machineLabel(machine)}; its terminals keep running there.`;
        if (action === "update") this.machineResults[name()] = { message, ok: true };
        else {
          this.machineNotice = message;
          const { [machine]: _, ...names } = shared("machines.names") ?? {};
          setShared("machines.names", names);
        }
      } catch (e) {
        this.machineResults[name()] = { message: String(e), ok: false };
      } finally {
        await this.refreshMachines();
        delete this.machineBusy[machine];
        cx.notify();
      }
    });
  },

  // `exec` waits ten minutes at most. apollo-core goes on, for an hour at most, and the machine's record says until when.
  async updateMachine(id, args, cx) {
    const record = () => machineById(id), end = Date.now() + 3600000;
    try {
      return await exec("apc", args, { timeout: 600000 });
    } catch (error) {
      if (!record()?.updating) throw error;
      while (record()?.updating && Date.now() < end) await cx.sleep(1000);
      const now = record(), done = now?.state === "connected" && !now.updating && !this.olderCore(now.version, updates().core.version);
      return done ? { code: 0, stdout: JSON.stringify({ version: now.version }) } : { code: 1, stderr: now?.why };
    }
  },

  olderCore(remote, local) {
    const parse = (v) => /^(\d+)\.(\d+)\.(\d+)(?:-([^+]+))?(?:\+.*)?$/.exec(v ?? "");
    const a = parse(remote), b = parse(local);
    if (!a || !b) return false;
    for (let i = 1; i <= 3; i++) {
      if (+a[i] !== +b[i]) return +a[i] < +b[i];
    }
    if (!a[4] || !b[4]) return Boolean(a[4] && !b[4]);
    const x = a[4].split("."), y = b[4].split(".");
    for (let i = 0; i < Math.max(x.length, y.length); i++) {
      if (x[i] === y[i]) continue;
      if (x[i] === undefined || y[i] === undefined) return x[i] === undefined;
      const xn = /^\d+$/.test(x[i]), yn = /^\d+$/.test(y[i]);
      return xn && yn ? +x[i] < +y[i] : xn !== yn ? xn : x[i] < y[i];
    }
    return false;
  },

  machineRow(t, m, localVersion) {
    // Also an update that was started elsewhere: its machine's record says so.
    const busy = this.machineBusy[m.name] ?? (m.updating ? "update" : undefined);
    const edit = this.machineEdit?.machine === m.name ? this.machineEdit : null;
    const state = String(m.state ?? "unknown").replace(/[_-]/g, " ");
    const color = ["connected", "online"].includes(m.state) ? t.ansi2 : ["connecting", "reconnecting"].includes(m.state) ? t.working : t.blocked;
    const result = this.machineResults[m.name];
    const members = herdEnabled() ? this.herd?.members ?? [] : [];
    const shadow = m.shadows_network && members.find(member => member.name === m.shadows_network);
    const controls = h_flex().max_w_full().flex_wrap().gap(6).items_center();
    if (busy) controls.child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900)).child(div().text_size("small").text_color(t.muted).child(busy === "update" ? "Updating…" : "Removing…"));
    else {
      if (m.state === "needs_login") controls.child(this.button(t, `st-m-login-${m.name}`, "Sign in", () => this.openMachineAdd("ssh", undefined, { login: m.name }), "primary"));
      if (shadow) {
        if (!this.herdBusy) controls.child(this.button(t, `st-switch-${m.name}`, "Switch to herd", (_e, cx) => {
          this.herdAction(["machine", "rm", "--ssh", m.name], cx, "ssh:" + m.name);
        }));
      } else if (herdEnabled() && this.herd?.admin && !members.some(member => member.name === m.name)) {
        controls.child(this.button(t, `st-add-herd-${m.name}`, "Add to herd", () => this.openMachineAdd("invite", {
          name: m.name, target: m.target, existing: true,
        })));
      }
      if (this.olderCore(m.version, localVersion)) controls.child(this.button(t, `st-m-update-${m.name}`, "Update", (_e, cx) => this.machineAction(m.name, "update", cx)));
      controls.child(this.button(t, `st-m-rename-${m.name}`, "Rename", () => this.openMachineAdd("ssh", undefined, { rename: m.name, target: m.target })));
      if (!shadow) controls.child(this.button(t, `st-m-off-${m.name}`, "Disconnect", () => run("machine.disconnect", { machine: m.name })));
      if (!shadow && edit?.action !== "rm") controls.child(this.button(t, `st-m-rm-${m.name}`, "Remove", (_e, cx) => {
        this.machineEdit = { machine: m.name, action: "rm" };
        cx.notify();
      }, "danger"));
    }
    const row = v_flex().w_full().min_h(54).px(16).py(12).gap(8)
      .child(h_flex().gap(12).items_center().flex_wrap()
        .child(this.iconBox(t, "server"))
        .child(v_flex().flex_grow(1).flex_basis(130).min_w(0).gap(3)
          .child(h_flex().gap(6).items_center()
            .child(div().text_size("normal").font_medium().text_color(t.foreground).child(machineLabel(m.name)))
            .child(this.pill(t, "SSH")))
          .child(div().text_size("small").line_height(1.3).text_color(t.muted).child(`${m.target ?? ""}${shadow ? " · Also in your herd" : ""} · ${state} · ${m.version ? `apc ${m.version}` : "apc version unknown"}`)))
        .when(m.keeps_running_after_logout === false, el => el.child(div().id(`st-m-logout-${m.name}`)
          .text_color(t.danger).cursor_pointer().tooltip("Agents stop when you disconnect. Click for the fix.")
          .on_click(() => this.openMachineAdd("ssh")).child("⚠")))
        .child(controls.flex_none())
        .child(div().w(7).h(7).flex_none().rounded(4).bg(color)));
    if (busy === "update") row.child(div().text_size("normal").text_color(t.dim).child("Copying this computer's apollo-core. Its terminals keep running."));
    if (edit && !busy) {
      const cancelEdit = (_e, cx) => { this.machineEdit = null; this.handle.focus(); cx.notify(); };
      row.child(this.confirmStrip(t, `st-m-rm-${m.name}-strip`,
        `Remove ${machineLabel(m.name)}? Its terminals keep running there.`, cancelEdit,
        (_e, cx) => this.machineAction(m.name, "rm", cx)));
    }
    if (result) row.child(div().text_size("normal").text_color(result.ok ? t.ansi2 : t.danger).child(result.message));
    const error = this.herdErrors?.["ssh:" + m.name];
    if (error) row.child(this.notice(t, error));
    return row;
  },

  // A machine the person disconnected. A member of the herd has the name it has there, and only an admin removes it.
  offRow(t, { name }) {
    const member = herdEnabled() && this.machineList?.find(m => m.name === name)?.network;
    return this.row(t, machineLabel(name), "Disconnected. Its terminals keep running there.", h_flex().flex_none().gap(6).items_center()
      .child(this.button(t, `st-m-on-${name}`, "Connect", () => run("machine.connect", { machine: name }), "primary"))
      .when(!member, el => el.child(this.button(t, `st-m-rename-${name}`, "Rename", () => run("machine.rename", { machine: name }))))
      .when(!member || this.herd?.admin, el => el.child(this.button(t, `st-m-rm-${name}`, "Remove", () => run("machine.remove", { machine: name }), "danger"))));
  },

  selectWsl(value, cx) {
    const now = this.person.wsl ?? null;
    this.picking = null;
    this.handle.focus();
    if (now === value) {
      cx.notify();
      return;
    }
    // Saved at once: the next start applies it, and Setup installs apc or offers a retry there.
    this.change((p) => {
      if (value === null) delete p.wsl;
      else p.wsl = value;
    }, cx, "wsl");
  },

  wslButton(t) {
    const open = this.picking === "wsl";
    const label = this.person.wsl ? `${this.person.wsl} (WSL)` : "Windows";
    const trigger = h_flex()
      .id("st-wsl-button")
      .min_w(140)
      .px(12)
      .py(5)
      .gap(8)
      .items_center()
      .justify_between()
      .rounded(7)
      .border_1()
      .border_color(open ? t.accent : t.border)
      .bg(t.control)
      .cursor_pointer()
      .hover((s) => s.bg(t.controlHover))
      .child(div().text_size("normal").text_color(t.foreground).child(label))
      .child(svg("mods/workspace-chrome/chevron-down.svg").size(12).text_color(t.muted));
    trigger.on_click((_e, cx) => {
      this.picking = open ? null : "wsl";
      if (open) this.handle.focus();
      cx.notify();
    });
    return Popup.new("st-wsl-popover", trigger)
      .when(open, (el) => el.content(this.wslList(t)));
  },

  wslList(t) {
    const now = this.person.wsl ?? null;
    const distros = [...this.wslDistros];
    if (now && !distros.includes(now)) distros.unshift(now);
    const choices = [[null, "Windows"], ...distros.map((d) => [d, `${d} (WSL)`])];
    return v_flex()
      .id("st-wsl-list")
      .on_mouse_down_out((_e, cx) => { this.picking = null; cx.notify(); })
      .min_w(140)
      .mt(4)
      .p(4)
      .rounded(8)
      .border_1()
      .border_color(t.border)
      .bg(t.card)
      .shadow_md()
      .children(
        choices.map(([value, label]) => {
          const on = now === value;
          return h_flex()
            .id(`st-wsl-${value ?? "windows"}`)
            .px(10)
            .py(6)
            .gap(12)
            .items_center()
            .justify_between()
            .rounded(6)
            .cursor_pointer()
            .hover((s) => s.bg(t.rowHover))
            .on_click((_e, cx) => this.selectWsl(value, cx))
            .child(div().text_size("normal").text_color(on ? t.foreground : t.muted).child(label))
            .when(on, (el) => el.child(svg("mods/workspace-chrome/check.svg").size(12).text_color(t.accent)));
        }),
      );
  },

  machineHeaderAction(t) {
    if (!herdEnabled()) return this.primaryButton(t, "st-m-add", "+ Add a machine", () => this.openMachineAdd("ssh"));
    const action = herdAddAction(this.herd);
    if (action === "setup") return this.primaryButton(t, "st-herd-setup", "Set up", () => this.openMachineAdd());
    return this.primaryButton(t, "st-herd-invite", "+ Add a machine", () => this.openMachineAdd(action === "invite" ? undefined : "ssh"));
  },

  herdStatus(t) {
    const status = this.herd;
    let title = "Reading herd status…";
    let subtitle = "";
    let color = t.dim;
    let paused = false;
    if (status?.error) {
      const unsupported = ["usage", "unknown_method", "method_not_found"].includes(status.error.kind);
      title = unsupported ? "Update apollo-core" : "Herd status unavailable";
      subtitle = unsupported ? "Install the latest apollo-core to use Your herd." : status.error.message;
    } else if (status?.sync_state === "removed") {
      title = "Removed";
      subtitle = "This computer was removed from the herd and needs a new invite to rejoin.";
      color = t.blocked;
    } else if (status?.equivocated || status?.sync_state === "equivocated") {
      title = "Quarantined";
      subtitle = "Network conflict detected";
      color = t.blocked;
    } else if (status?.joined) {
      if (status.relay_state === "cut" || status.relay_state === "expired") {
        paused = true;
        title = "Relay access paused";
        color = t.working;
        subtitle = "Check your account to restore relay access.";
      } else if (status.sync_state === "kx_mismatch") {
        title = "Update needed";
        color = t.working;
        subtitle = "Update apollo-core to sync.";
      } else if (status.sync_state === "connected") {
        title = "Connected";
        color = t.ansi2;
        const relay = status.relays?.[0]?.replace(/^https?:\/\//, "").replace(/\/$/, "");
        subtitle = status.mode === "hosted" ? "Apollo Cloud" : ["Self-hosted", relay].filter(Boolean).join(" · ");
      } else {
        title = "Offline";
        subtitle = "Reconnecting to herd…";
      }
    } else if (status?.joined === false) {
      title = "Set up your herd";
      subtitle = "Connect another computer or your phone.";
    }

    const subRow = h_flex().gap(6).items_center().flex_wrap()
      .when(Boolean(subtitle), el => el.child(div().text_size("small").text_color(t.muted).child(subtitle)));
    return v_flex().gap(5).rounded(11).border_1().border_color(paused ? t.working + "60" : t.subtleBorder)
      .bg(t.card)
      .child(h_flex().w_full().px(16).py(14).gap(12).items_center().justify_between()
        .child(h_flex().gap(10).items_center().flex_1().min_w(0)
          .child(div().size(8).flex_none().rounded_full().bg(color))
          .child(v_flex().gap(3).flex_1().min_w(0)
            .child(div().text_size("normal").font_semibold().text_color(t.foreground).child(title))
            .child(subRow))))
      .when(status?.joined && !status.admin, el => el.child(div().px(16).pb(12).text_size("small").text_color(t.muted).child("Limited access · only herd admins can invite devices and manage access.")));
  },

  herdAction(args, cx, key) {
    if (this.herdBusy) return;
    const errors = this.herdErrors ??= {};
    delete errors[key];
    this.herdBusy = true;
    cx.notify();
    cx.spawn(async cx => {
      try {
        await herdCommand(args);
        await this.refreshMachines();
        if (args[1] === "rm" && !args.includes("--ssh") && this.stack?.at(-1)?.key === args[2]) this.popPage(cx);
      } catch (error) {
        errors[key] = error.message;
      } finally {
        this.herdBusy = false;
        cx.notify();
      }
    });
  },

  memberRow(t, member, machines, device = false) {
    const machine = machines.find(m => m.key === member.key || m.shadows_network === member.name);
    const online = ["connected", "online"].includes(machine?.state) || Boolean(device && member.core_id);
    const limited = member.outbound !== "everyone" || Boolean(member.expires_at);
    const status = member.blocked ? "Blocked" : online ? "Online" : "Offline";
    return h_flex().id("st-device-" + member.key).w_full().min_h(44).px(14).py(9).gap(10).items_center()
      .cursor_pointer().hover(s => s.bg(t.rowHover))
      .on_click((_e, cx) => {
        this.pushDevice(member, cx);
      })
      .child(this.iconBox(t, device ? "smartphone" : "server"))
      .child(v_flex().flex_1().min_w(0).gap(2)
        .child(h_flex().gap(6).items_center()
          .child(div().min_w(0).truncate().text_size("normal").font_medium().text_color(t.foreground).child(member.name))
          .when(limited, el => el.child(this.pill(t, "Limited", "warn"))))
        .child(h_flex().gap(6).items_center().flex_wrap().text_size("small").text_color(t.muted)
          .child(device ? accessLabel(member) : "Your herd")
          .when(Boolean(machine?.version), el => el.child(div().child("· apc " + machine.version)))))
      .child(h_flex().flex_none().items_center().gap(8)
        .child(div().size(7).rounded_full().bg(member.blocked ? t.blocked : online ? t.ansi2 : t.dim))
        .child(div().text_size("small").text_color(t.dim).child(status))
        .child(svg("mods/workspace-chrome/chevron-right.svg").size(14).text_color(t.dim)));
  },

  deviceDetail(t, member) {
    const machines = (this.herd.members ?? []).filter(m => !m.blocked && m.inbound !== "nobody");
    const all = member.outbound === "everyone";
    const limited = !all || Boolean(member.expires_at);
    const scope = new Set((member.outbound ?? "").split(","));
    const selected = machine => all || scope.has(machine.name) || scope.has(machine.key);
    const canChange = this.herd.admin && !this.herdBusy;
    const lastAdmin = member.admin && this.herd.members.filter(m => m.admin && !m.expires_at).length <= 1;
    const key = member.fingerprint ?? member.key;
    const adminKey = "admin:" + member.key;
    const scopeKey = "scope:" + member.key;
    const expiryKey = "expiry:" + member.key;
    const access = (key, args, cx) => this.herdAction(["machine", "access", member.key, ...args], cx, key);
    const error = key => this.herdErrors?.[key];
    const admin = this.toggle(t, "st-device-admin", member.admin, canChange && !lastAdmin && !limited
      ? (_e, cx) => access(adminKey, ["--admin", member.admin ? "off" : "on"], cx) : undefined);
    const accessRows = [
      this.row(t, limited ? "Limited access" : "Full access",
        limited ? "Access can be limited by machine or expiry." : "Every machine, no end", div()),
      this.row(t, "Manage the herd", lastAdmin ? "At least one admin is required." : limited ? "Admins need full access with no expiry." : "", admin),
    ];
    if (error(adminKey)) accessRows.push(div().px(16).py(8).child(this.notice(t, error(adminKey))));
    if (machines.length) {
      const editable = this.herd.admin && !member.admin;
      accessRows.push(v_flex().gap(6).px(16).py(12)
        .child(div().text_size("small").font_medium().text_color(t.muted).child("Can reach these machines"))
        .when(!editable, el => el.child(div().text_size("small").text_color(t.dim)
          .child(machines.filter(selected).map(machine => machine.name).join(", ") || "None")))
        .when(editable, el => el.child(v_flex().children(machines.map(machine => {
          const on = selected(machine);
          return h_flex().id("st-device-scope-" + machine.key).gap(9).items_center()
            .px(8).py(5).rounded(6).text_size("normal").text_color(t.foreground)
            .when(canChange, row => row.cursor_pointer().hover(s => s.bg(t.rowHover)).on_click((_e, cx) => {
              const keys = machines.filter(other => other.key === machine.key ? !on : selected(other)).map(other => other.key);
              const outbound = keys.length === machines.length ? "everyone" : keys.join(",") || "off";
              access(scopeKey, ["--outbound", outbound], cx);
            }))
            .child(div().size(16).flex_none().rounded(4).flex().justify_center().items_center()
              .bg(on ? t.accent : t.control).border_1().border_color(on ? t.accent : t.border)
              .when(on, box => box.child(svg("mods/workspace-chrome/check.svg").size(11).text_color(t.accent_foreground))))
            .child(machine.name);
        }))))
        .when(Boolean(error(scopeKey)), el => el.child(this.notice(t, error(scopeKey)))));
    }
    if (member.expires_at) {
      const days = Math.max(0, Math.ceil((member.expires_at - Date.now() / 1000) / 86400));
      const expiry = this.herd.admin ? h_flex().gap(6).flex_wrap()
        .child(this.button(t, "st-device-extend", "Extend +7d", canChange ? (_e, cx) => {
          const seconds = Math.max(0, Math.ceil(member.expires_at - Date.now() / 1000)) + 604800;
          access(expiryKey, ["--extend", seconds + "s"], cx);
        } : undefined))
        .child(this.button(t, "st-device-no-expiry", "Remove expiry", canChange
          ? (_e, cx) => access(expiryKey, ["--no-expiry"], cx) : undefined)) : div();
      accessRows.push(this.row(t, days ? "Access ends in " + days + (days === 1 ? " day" : " days") : "Access expired", "", expiry));
      if (error(expiryKey)) accessRows.push(div().px(16).py(8).child(this.notice(t, error(expiryKey))));
    }
    return v_flex().gap(20)
      .child(this.group(t, "Access", accessRows))
      .child(this.group(t, "Key", [this.row(t, "Fingerprint", null, h_flex().gap(8).flex_wrap().items_center()
        .child(div().text_size("small").max_w_full().min_w(0).text_color(t.muted).child(key))
        .child(this.button(t, "st-device-copy", this.copied === key ? "Copied" : "Copy",
          (_e, cx) => this.copyHerdText(key, cx))))]))
      .when(this.herd.admin, el => el.child(this.herdDanger(t, "Remove from herd",
        "Remove " + member.name + "? This device will need a new invite to rejoin.",
        ["machine", "rm", member.key])));
  },

  herdDanger(t, title, about, args) {
    const key = "danger:" + args.join(":");
    const confirming = this.herdConfirm === key;
    const error = this.herdErrors?.[key];
    const controls = confirming
      ? this.confirmStrip(t, "st-herd-confirm", null,
          (_e, cx) => { this.herdConfirm = null; cx.notify(); },
          (_e, cx) => {
            if (this.herdConfirm !== key) return;
            this.herdConfirm = null;
            this.herdAction(args, cx, key);
          })
      : this.button(t, "st-herd-danger", title, this.herdBusy
          ? undefined : (_e, cx) => { this.herdConfirm = key; cx.notify(); }, "danger");
    return this.card(t, [
      this.row(t, title, about, controls),
      ...(error ? [div().px(14).py(8).child(this.notice(t, error))] : []),
    ]);
  },

  machines(t) {
    this.followMachines();
    const version = updates().core.version;
    const activeWsl = settings()?.wsl ?? null;
    const selectedWsl = this.person.wsl ?? null;
    const hasWsl = window()?.platform === "windows" && (this.wslDistros.length > 0 || Boolean(selectedWsl) || Boolean(activeWsl));
    const connected = Boolean(version);
    const pendingRestart = hasWsl && selectedWsl !== activeWsl;
    const localAbout = `${activeWsl ? `WSL (${activeWsl}) · ` : ""}${connected || !hasWsl ? "Connected · " : ""}${version ? `apc ${version}` : "apc version unknown"}${pendingRestart ? ` · Restart to switch to ${selectedWsl ?? "Windows"}` : ""}`;
    const restartBtn = this.button(t, "st-wsl-restart", "Restart", () => run("app.restart"));
    const statusDot = div().w(7).h(7).rounded(4).bg(t.ansi2);
    const localControl = hasWsl
      ? h_flex()
          .gap(8)
          .items_center()
          .child(this.wslButton(t))
          .when(pendingRestart, (el) => el.child(restartBtn))
          .when(connected, (el) => el.child(statusDot))
      : statusDot;
    const allMachines = this.machineList ?? [];
    const listed = allMachines.filter(m => !m.temporary && (herdEnabled() || !m.network));
    // The window and apollo-core's list each hear of it first at times.
    const off = [...new Map([...machines().filter(m => m.off), ...listed.filter(m => m.state === "disconnected")].map(m => [m.name, m])).values()];
    const isOff = m => off.some(k => k.name === m.name), remote = listed.filter(m => !isOff(m));
    if (!herdEnabled()) {
      const plainRows = [
        this.row(t, "This computer", localAbout, localControl).id("st-local-machine"),
        ...((hasWsl && this.wslListError) || this.settingsErrors?.wsl ? [this.row(t, "WSL", this.wslListError, div(), "wsl")] : []),
        ...remote.map(m => this.machineRow(t, m, version)),
        ...off.map(m => this.offRow(t, m)),
      ];
      const none = this.machineList && remote.length === 0 && !off.length;
      const needsFooter = !this.machineList || none || this.machineError || this.machineNotice;
      const plainFooter = v_flex().w_full().min_h(52).px(16).py(12).gap(8).justify_center()
        .when(this.machineList === null && !this.machineError, (el) => el.child(h_flex().gap(8).items_center().child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900)).child(div().text_size("small").text_color(t.muted).child("Reading machines…"))))
        .when(none, (el) => el.child(div().text_size("small").text_color(t.muted).child("No other machines yet.")))
        .when(Boolean(this.machineError), (el) => el.child(div().text_size("small").text_color(t.danger).child(this.machineError)))
        .when(Boolean(this.machineNotice), (el) => el.child(div().text_size("small").text_color(t.ansi2).child(this.machineNotice)));
      return this.group(t, "Machines", needsFooter ? [...plainRows, plainFooter] : plainRows);
    }
    const members = this.herd?.members ?? [];
    const hidden = new Set(allMachines.filter(m => m.temporary).map(m => m.key));
    const ssh = remote.filter(m => !m.network);
    const localRow = h_flex().id("st-local-machine").w_full().min_h(44).px(14).py(9).gap(10).items_center()
      .child(this.iconBox(t, "monitor"))
      .child(v_flex().flex_1().min_w(0).gap(2)
        .child(h_flex().gap(6).items_center()
          .child(div().text_size("normal").font_medium().text_color(t.foreground).child(this.herd?.own_name ?? "This computer"))
          .when(Boolean(this.herd?.own_name), el => el.child(this.pill(t, "This computer"))))
        .child(h_flex().gap(6).items_center().flex_wrap().text_size("small").text_color(t.muted)
          .when(Boolean(activeWsl), el => el.child("WSL (" + activeWsl + ") ·"))
          .when(connected || !hasWsl, el => el.child("Connected ·"))
          .child(div().child(version ? "apc " + version : "apc version unknown"))
          .when(pendingRestart, el => el.child("· Restart to switch to " + (selectedWsl ?? "Windows")))))
      .child(div().flex_none().child(localControl));
    const rows = [
      localRow,
      ...((hasWsl && this.wslListError) || this.settingsErrors?.wsl ? [this.row(t, "WSL", this.wslListError, div(), "wsl")] : []),
      ...remote.filter(m => m.network && !members.some(member => member.key === m.key)).map(m => this.row(t, m.name, "Your herd", div())),
      ...members.filter(m => !m.is_self && m.inbound !== "nobody" && !m.blocked && !hidden.has(m.key) && !isOff(m)
        && !ssh.some(s => s.shadows_network === m.name)).map(m => this.memberRow(t, m, remote)),
      ...ssh.map(m => this.machineRow(t, m, version)),
      ...off.map(m => this.offRow(t, m)),
    ];
    const none = this.machineList && remote.length === 0 && !off.length;
    const showFooter = (this.machineList === null && !this.machineError)
      || none
      || Boolean(this.machineError)
      || Boolean(this.machineNotice);
    const footer = showFooter ? [v_flex().w_full().min_h(44).px(16).py(10).gap(6).justify_center()
      .when(this.machineList === null && !this.machineError, (el) => el.child(h_flex().gap(8).items_center().child(svg("mods/workspace-chrome/spinner.svg").size(12).text_color(t.working).spin(900)).child(div().text_size("small").text_color(t.muted).child("Reading machines…"))))
      .when(none, (el) => el.child(div().text_size("small").text_color(t.muted).child("No other machines yet.")))
      .when(Boolean(this.machineError), (el) => el.child(div().text_size("small").text_color(t.danger).child(this.machineError)))
      .when(Boolean(this.machineNotice), (el) => el.child(div().text_size("small").text_color(t.ansi2).child(this.machineNotice)))] : [];
    const devices = members.filter(m => !m.is_self && m.inbound === "nobody");
    return v_flex().gap(20).child(this.herdStatus(t))
      .child(this.group(t, "Machines", [...rows, ...footer], null, "Shown in your sidebar"))
      .when(devices.length > 0, el => el.child(this.group(t, "Other devices",
        devices.map(m => this.memberRow(t, m, allMachines, true)), null, "Not shown in sidebar")))
      .when(this.herd?.joined, el => el.child(this.herdDanger(t, "Leave this herd",
        "This computer will lose access to your herd and need a new invite to rejoin.", ["network", "leave"])));
  },
};
