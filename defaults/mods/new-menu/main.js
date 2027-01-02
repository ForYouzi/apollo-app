import { View, div, svg, image } from "gpui-kit";
import { h_flex, v_flex } from "gpui-base";
import { theme, spaces, panes, machines, machineLabel, machineRecords, knownAgents, run, openOverlay, closeOverlay, props, window, directKey, settings, shared, setShared } from "apollo";

// The last agents each machine reported, shown at once while knownAgents() checks again.
const KNOWN = "new-menu.agents", INSTALLING = "agents.installing";

function formatShortcut(keys, mac) {
  const labels = mac
    ? { control: "⌃", alt: "⌥", shift: "⇧", platform: "⌘", function: "Fn" }
    : { control: "Ctrl", alt: "Alt", shift: "⇧", platform: "Super", function: "Fn" };
  const modifier = new Map([
    ["ctrl", "control"], ["alt", "alt"], ["shift", "shift"], ["fn", "function"],
    ["cmd", "platform"], ["super", "platform"], ["win", "platform"],
    ["secondary", mac ? "platform" : "control"],
  ]);
  const keyLabels = new Map([...Object.entries(labels), ["escape", "Esc"], ["pageup", "Page Up"], ["pagedown", "Page Down"]]);
  const lowerAscii = text => text.replace(/[A-Z]/g, letter => letter.toLowerCase());

  return (keys ?? "").split(/\p{White_Space}+/u).filter(Boolean).map(stroke => {
    const parts = stroke.split("-");
    const held = new Set();
    let key;
    for (let i = 0; i < parts.length; i++) {
      const part = parts[i];
      const lower = lowerAscii(part);
      const mod = modifier.get(lower);
      if (mod) {
        held.add(mod);
      } else if (i === parts.length - 1) {
        if (/^[A-Z]$/.test(part)) held.add("shift");
        key = lower;
      } else if (parts[i + 1] === "" && stroke.endsWith("-")) {
        key = "-";
        break;
      } else if (parts[i + 1].length > 1 && parts[i + 1].startsWith(">")) {
        key = part;
        i++;
      } else {
        return stroke;
      }
    }
    // A modifier-only stroke presses the first held key in GPUI's priority order.
    if (key === undefined) {
      key = ["shift", "control", "alt", "platform", "function"].find(mod => held.has(mod));
      if (key === undefined) return stroke;
      held.delete(key);
    }
    const first = [...key][0] ?? "";
    const label = keyLabels.get(key) ?? first.toUpperCase() + key.slice(first.length);
    return [...Object.keys(labels).filter(mod => held.has(mod)).map(mod => labels[mod]), label].join(mac ? "" : " ");
  }).join(", ");
}

function shortcut(name) {
  return formatShortcut(directKey(name), window()?.platform === "macos");
}

// Where the focused program is: it can run on another machine than the space that its tab is in.
function inFront() {
  const front = panes().find(p => p.focused), machine = front?.terminal?.includes("/") ? front.terminal.split("/")[0] : "";
  const away = front?.terminal && machine !== (spaces().find(s => s.active)?.machine ?? "");
  return { folder: front?.cwd, ...(away && { machine }) };
}

export default class NewMenu extends View {
  init(_props, cx) {
    this.choose(spaces().find(s => s.active)?.machine ?? null, cx);
    this.handle = cx.focus_handle();
    this.handle.focus();
  }

  // Where a new tab starts: on the machine of what is in front, until another one is picked here.
  choose(machine, cx) {
    const where = machine ?? "";
    this.machine = machine;
    this.failed = false;
    this.agents = shared(KNOWN)?.[where] ?? [];
    cx.spawn(async cx => {
      let agents = null;
      try {
        // Settings → Agents started these installers here: the last minute's answer may be too old.
        const installing = machine ? [] : shared(INSTALLING) ?? [];
        agents = await knownAgents({ on: machine ?? undefined, fresh: installing.length > 0 });
        const left = installing.filter(key => agents.some(a => a.key === key && !a.installed));
        if (left.length < installing.length) setShared(INSTALLING, left);
        setShared(KNOWN, { ...shared(KNOWN), [where]: agents });
      } catch {}
      if (this.machine !== machine) return;
      if (agents) this.agents = agents; else this.failed = true;
      cx.notify();
    });
  }

  // The machines that a space can have a part on: this computer and those that are connected now. Devices of an
  // Apollo Network keep their spaces for themselves.
  places(space) {
    if (!space) return [];
    const network = name => machineRecords()?.find(m => m.name === name)?.network;
    if (space.machine && network(space.machine)) return [];
    const far = machines().filter(m => m.name && m.connected && !network(m.name)).map(m => m.name);
    // With a part on another machine in front, this computer is a choice, too, also while that one is away.
    return far.length || space.machine ? [null, ...far] : [];
  }

  row(id, icon, name, action, hint = "", enabled = true) {
    const t = theme();
    return h_flex().id(id).h(31).px(9).gap(10).rounded(7).items_center().flex_none()
      .text_color(enabled ? t.foreground : t.dim).when(enabled, el => el.hover(s => s.bg(t.selected)))
      .on_click(() => { if (enabled) { closeOverlay(props().overlay); action(); } })
      .child(icon).child(div().flex_1().child(name)).child(div().text_size("small").text_color(t.dim).child(hint));
  }
  render() {
    const t = theme();
    const space = spaces().find(s => s.active);
    const places = this.places(space), elsewhere = (this.machine ?? null) !== (space?.machine ?? null);
    const at = { space: space?.id, ...(elsewhere && { machine: this.machine ?? "" }) };
    const startAgent = agent => run("tab.new", { ...at, argv: agent.run });
    const place = machine => {
      const on = (this.machine ?? null) === machine;
      return h_flex().id(`on-${machine ?? "local"}`).h(24).px(8).gap(5).min_w(0).flex_initial().items_center().rounded(7).border_1().border_color(on ? t.accent : t.border).cursor_pointer()
        .text_size("small").text_color(on ? t.foreground : t.muted).when(!on, el => el.hover(s => s.bg(t.hover))).on_click((_e, cx) => { this.choose(machine, cx); cx.notify(); })
        .child(svg(`mods/workspace-chrome/${machine ? "server" : "monitor"}.svg`).size(12).flex_none()).child(div().min_w(0).truncate().child(machine ? machineLabel(machine) : "Here"));
    };
    // Settings → Agents turns agents off here.
    const hidden = new Set(settings().hidden_agents ?? []), on = this.agents.filter(a => !hidden.has(a.key));
    const installed = on.filter(a => a.installed);
    const choices = this.failed ? installed : [...installed, ...on.filter(a => !a.installed).slice(0, 2)];
    const said = this.failed || !choices.length;
    // Every row is 31 high; 175 is the rest: 4 rows, the 30 high heading, the line and the padding.
    return v_flex().min_h(0).w_full().h(Math.min(510, 175 + (places.length ? 36 + Math.ceil(places.length / 3) * 28 : 0) + (choices.length + (said ? 1 : 0)) * 31)).bg(t.popover).p(5).text_size("normal")
      .id("new-menu").track_focus(this.handle)
      .on_key_down((e) => {
        if (e.modifiers.control || e.modifiers.platform || e.modifiers.alt) return;
        const agent = /^[1-9]$/.test(e.key) ? installed[Number(e.key) - 1] : null;
        if (!agent) return;
        closeOverlay(props().overlay);
        startAgent(agent);
      })
      .when(places.length > 0, el => el.child(v_flex().flex_none().px(9).pt(4).pb(8).gap(6)
        .child(div().truncate().text_size("small").text_color(t.dim).child(`New tab in ${space.name} on`))
        .children(Array.from({ length: Math.ceil(places.length / 3) }, (_, i) => h_flex().gap(4).children(places.slice(i * 3, i * 3 + 3).map(place))))))
      .child(this.row("terminal", svg("icons/shell.svg").size(14), "Terminal", () => run("tab.new", at), elsewhere ? "" : shortcut("tab.new")))
      .child(div().h(30).flex_none().px(9).pt(8).text_size("small").text_color(t.dim).child("Start an agent"))
      .child(v_flex().flex_1().min_h(0).overflow_y_scrollbar()
        .children(choices.map((a, i) => this.row(a.key, a.tint ? svg(a.icon).size(14).text_color(t.foreground) : image(a.icon).size(14), a.name,
          () => startAgent(a), a.installed ? (i < 9 ? String(i + 1) : "") : "not installed", a.installed)))
        .when(said, el => el.child(h_flex().h(31).flex_none().items_center().px(9).text_size("small").text_color(t.dim).child(this.failed ? "Could not check installed agents" : this.agents.length ? "Every agent is turned off" : "Checking installed agents…"))))
      .child(div().h(1).mx(4).my(5).bg(t.border))
      .child(this.row("space", svg("mods/workspace-chrome/plus.svg").size(14), "New space", () => run("space.new"), shortcut("space.new")))
      .child(this.row("worktree", svg("mods/workspace-chrome/branch.svg").size(14), "New worktree…", () => openOverlay({ mod: "worktree", kind: "dialog", width: 460, height: 280, props: { space: space?.id, ...inFront(), action: "new" } }), "", Boolean(space)))
      .child(this.row("worktree-open", svg("mods/workspace-chrome/branch.svg").size(14), "Open worktree\u2026", () => openOverlay({ mod: "worktree", kind: "dialog", width: 560, height: 480, props: { space: space?.id, ...inFront(), action: "open" } }), "", Boolean(space)));
  }
}
