// Context menus (Apollo's items). Opened as a popup with
// props { tab: "pane" | "tab" | "space" | "agent" | "helper" | "machine" | "global", target }.
// Whatever is here is in the command palette too.
// ↑/↓ move, Enter runs, Esc closes. An item is [label, command, args];
// a command "worktree" opens the worktree dialog instead, and "menu" shows other entries here.

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { agents, machines, machineRecords, run, props, closeOverlay, openOverlay, theme, directKey, window, terminals, spaces, panes, exec } from "apollo";

// Where a space is now: its first terminal's live folder, else where it was made.
function place(s) {
  const tabs = new Set((s.tabs ?? []).map((c) => c.id));
  // Not that of a program of another machine, which one of its tabs shows.
  const here = (p) => ((p.terminal ?? "").includes("/") ? p.terminal.split("/")[0] : null) === (s.machine ?? null);
  return panes().find((p) => tabs.has(p.tab) && p.cwd && here(p))?.cwd || s.folder;
}

// A space's checkout: "main" (a repo's own), "linked" (a worktree), or null.
async function checkout(folder, on) {
  const top = await exec("git", ["rev-parse", "--show-toplevel"], { cwd: folder, on });
  const common = await exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd: folder, on });
  if (top.code !== 0 || common.code !== 0) return null;
  return common.stdout.trim() === `${top.stdout.trim()}/.git` ? "main" : "linked";
}


function items(p, git) {
  p = p ?? {};
  const tg = p.target ?? {};
  switch (p.tab) {
    case "pane": {
      // A kept sub-agent can go back under its parent, still running.
      const all = terminals();
      const term = all.find((t) => t.address === tg.terminal);
      const parent = term?.parent && all.find((t) => t.address === term.parent);
      // Once they go to the program, Shift+right-click still opens this menu.
      const toProgram = term?.labels?.["apollo.right-click"] === "program";
      // A terminal shown outside a tab (a layout terminal block, a window) has
      // no pane to split, zoom or close: its pane is the block's id.
      const inTab = panes().find((pane) => pane.pane === tg.pane);
      return [
        ...(inTab
          ? [
              ...(inTab.agent_terminal ? [["Rename agent", "agent.rename", { terminal: inTab.agent_terminal }]] : []),
              ["Rename", "pane.rename", { pane: tg.pane }],
              ["Split right", "pane.split", { direction: "right", pane: tg.pane }],
              ["Split down", "pane.split", { direction: "down", pane: tg.pane }],
              ["Zoom", "pane.zoom", { pane: tg.pane }],
              ["Move pane…", "menu", { tab: "move", target: { pane: tg.pane } }],
            ]
          : []),
        ...(term
          ? [
              toProgram
                ? ["Use Apollo right-click menu", "terminal.right_click", { terminal: term.address, to: "menu" }]
                : ["Send right-clicks to pane", "terminal.right_click", { terminal: term.address, to: "program" }],
            ]
          : []),
        ...(parent ? [[`Send back to ${parent.names.short}`, "terminal.park", { terminal: term.address }]] : []),
        ...(inTab ? [["Close pane", "pane.close", { pane: tg.pane }]] : []),
      ];
    }
    case "move": {
      const { pane } = tg, of = panes().find((p) => p.pane === pane), alone = panes().filter((p) => p.tab === of?.tab).length < 2;
      if (!of) return [];
      // One that runs on another machine than its tab goes back to that, also when nothing else is in the tab.
      const on = of.terminal?.includes("/") ? of.terminal.split("/")[0] : null, away = Boolean(of.terminal) && on !== (spaces().find((s) => s.tabs.some((c) => c.id === of.tab))?.machine ?? null);
      return [
        ...(alone ? [] : ["Left", "Right", "Up", "Down"].map((side) => [side, "pane.move", { to: side.toLowerCase(), pane }])),
        ...(alone && !away ? [] : [["To a new tab", "pane.move", { to: "tab", pane }]]),
        ["To another tab…", "pane.move", { pane }],
      ];
    }
    case "tab":
      return [
        ["Rename", "tab.rename", { id: tg.id }],
        ["New tab", "tab.new", { space: tg.space }],
        ...(spaces().some((s) => s.tabs.some((c) => c.id !== tg.id)) ? [["Move tab into…", "tab.merge", { id: tg.id }]] : []),
        ["Close", "tab.close", { id: tg.id }],
        ...(agents().some((a) => a.tab === tg.id) ? [["Close, keep agents", "tab.close", { id: tg.id, keep_agents: true }]] : []),
      ];
    case "space":
      return [
        ["Rename", "space.rename", { id: tg.id }],
        ...(git ? [["New worktree", "worktree", { space: tg.id, action: "new" }], ["Open worktree", "worktree", { space: tg.id, action: "open" }]] : []),
        ...(git === "linked" ? [["Remove worktree", "worktree", { space: tg.id, action: "remove" }]] : []),
        ["Close", "space.close", { id: tg.id }],
      ];
    case "agent": {
      const agent = agents().find((a) => a.address === tg.terminal);
      if (!agent) return [];
      if (!agent.pane) return items({ tab: "helper", target: tg }, git);
      const { address: terminal, pane } = agent;
      const live = terminals(), parent = live.find((t) => t.address === live.find((t) => t.address === terminal)?.parent);
      const alone = agents().filter((a) => a.tab === agent.tab).length < 2;
      // What takes the name off that its card shows.
      const named = agent.agent_name ? ["agent.rename", { terminal, name: "" }] : agent.pane_name ? ["pane.rename", { pane, name: "" }]
        : alone && spaces().some((s) => s.tabs.some((c) => c.id === agent.tab && c.named && !c.automatic)) ? ["tab.rename", { id: agent.tab, name: "" }] : null;
      return [
        ["Rename agent", "agent.rename", { terminal }],
        ...(named ? [["Use its own title", ...named]] : []),
        [agent.pinned ? "Unpin" : "Pin to the top", "terminal.pin", { terminal, pinned: !agent.pinned }],
        ...(agent.status === "working" ? [["Interrupt", "agent.interrupt", { terminal }]] : []),
        ["Split right", "pane.split", { direction: "right", pane }],
        ["Split down", "pane.split", { direction: "down", pane }],
        parent ? [`Send back to ${parent.names.short}`, "terminal.park", { terminal }] : ["Keep in the background", "agent.background", { terminal }],
        ["Close", "pane.close", { pane }],
      ];
    }
    case "helper": {
      // One with a pane of its own is an agent like the others.
      const { terminal } = tg, agent = agents().find((a) => a.address === terminal);
      if (agent?.pane) return items({ tab: "agent", target: tg }, git);
      return [
        ["Peek", "terminal.peek", { terminal }],
        ...(agent ? [["Rename agent", "agent.rename", { terminal }]] : []),
        ...(agent?.agent_name ? [["Use its own title", "agent.rename", { terminal, name: "" }]] : []),
        ["Keep as a tab", "terminal.keep", { terminal }],
        ["Interrupt", "agent.interrupt", { terminal }],
        ["End", "terminal.kill", { terminal }],
      ];
    }
    case "machine": {
      const machine = tg.machine ?? null, m = machines().find((k) => k.name === machine);
      const member = m?.off && machineRecords()?.find((k) => k.name === machine)?.network; // Its name comes from the network.
      // What a space on several machines has here.
      const parts = spaces().filter((s) => s.group && (s.machine ?? null) === machine && spaces().some((o) => o.group === s.group && o.id !== s.id))
        .flatMap((s) => [[`Close what runs of ${s.name} here`, "space.close", { id: s.id }], [`Take it out of ${s.name}`, "space.leave", { id: s.id }]]);
      if (!machine) return [["New space", "space.new", { machine: "" }], ["Add a machine", "machine.add", {}], ...parts];
      return [
        ...(m?.connected ? [["New space there", "space.new", { machine }]] : [["Connect", "machine.connect", { machine }]]),
        ...(member ? [] : [["Rename", "machine.rename", { machine }]]),
        ...(m && !m.off ? [["Update apollo-core", "machine.update", { machine }]] : []),
        ...(m?.off ? [] : [["Disconnect", "machine.disconnect", { machine }]]),
        ["Remove", "machine.remove", { machine }],
        ...parts,
      ];
    }
    default:
      return [
        ["New space", "space.new", {}],
        ["Keybinds", "app.help", {}],
        ["Theme: apollo", "app.theme", { name: "apollo" }],
        ["Theme: graphite", "app.theme", { name: "graphite" }],
        ["Theme: ink", "app.theme", { name: "ink" }],
        ["Theme: moss", "app.theme", { name: "moss" }],
        ["Theme: atom one dark", "app.theme", { name: "atom-one-dark" }],
      ];
  }
}

function menuIcon(command, args) {
  const own = { "terminal.pin": args?.pinned === false ? "pin-off" : "pin", "agent.interrupt": "square", "agent.background": "minus", "terminal.keep": "plus", "terminal.kill": "x", "terminal.peek": "search",
    "space.leave": "minus", "machine.add": "plus", "machine.connect": "server", "machine.update": "archive", "machine.disconnect": "minus", "machine.remove": "x" }[command];
  const name = own ? own : command === "menu" || command === "pane.move" || command === "tab.merge" ? (["up", "down"].includes(args?.to) ? "panel-bottom" : "panel-right") : command.endsWith(".close") ? "x" : command.endsWith(".rename") ? "square-pen" : command.endsWith(".new") ? "plus" : command === "worktree" ? "git-branch" : command === "app.help" ? "terminal" : command === "app.theme" ? "settings" : command === "pane.split" ? (args?.direction === "down" ? "panel-bottom" : "panel-right") : command === "pane.zoom" ? "square" : "terminal";
  return `mods/workspace-chrome/${name}.svg`;
}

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

// The key bound to a command, for the hint on the right.
function shortcut(name, args) {
  // The key of a rename asks for a name; this one takes it away.
  if (args?.name === "") return "";
  if (args?.keep_agents) return ""; // The key of tab.close ends them.
  // `pane.split:right` binds pane.split with { direction: "right" }.
  const value = args && Object.values(args)[0];
  return formatShortcut(directKey(name, `${name}:${value}`), window()?.platform === "macos");
}

// What an entry runs, and with what.
const keyOf = ([, command, args]) => JSON.stringify([command, args]);

export default class Menu extends View {
  init(_props, cx) {
    this.at = 0;
    this.sub = null; // The entries of one that opens more, in the same place.
    this.git = null;
    this.handle = cx.focus_handle();
    this.handle.focus();
    const p = props();
    const space = p?.tab === "space" && spaces().find((s) => s.id === p.target?.id);
    const folder = space && place(space);
    if (folder)
      cx.spawn(async (cx) => {
        this.git = await checkout(folder, space.machine).catch(() => null);
        cx.notify();
      });
  }

  // The list can change while it is open: the chosen entry stays chosen, and `at` is only the row it is
  // in now. False once it is gone: then nothing is chosen, until the person moves.
  follow(list) {
    if (this.on && this.on.at === this.at) {
      const i = list.findIndex(it => keyOf(it) === this.on.key);
      this.at = this.on.at = i < 0 ? Math.max(0, Math.min(this.at, list.length - 1)) : i;
      return i >= 0;
    }
    this.at = Math.max(0, Math.min(this.at, list.length - 1));
    this.on = list[this.at] && { at: this.at, key: keyOf(list[this.at]) };
    return Boolean(this.on);
  }

  choose(key, cx) {
    const it = items(this.sub ?? props(), this.git).find(it => keyOf(it) === key);
    if (!it) return;
    if (it[1] === "menu") { this.sub = it[2]; this.at = 0; this.on = null; cx.notify(); return; }
    closeOverlay(props()?.overlay);
    if (it[1] === "worktree") openOverlay({ mod: "worktree", kind: "dialog", ...(it[2].action === "open" ? { width: 560, height: 480 } : { width: 440, height: 260 }), props: it[2] });
    else run(it[1], it[2]);
  }

  render(cx) {
    const t = theme();
    const list = items(this.sub ?? props(), this.git), chosen = this.follow(list);
    const move = by => { this.at = (this.at + by + list.length) % list.length; this.on = null; };
    return v_flex()
      .id("menu")
      .track_focus(this.handle)
      .w_full()
      .min_h(0)
      .p(5)
      .bg(t.popover)
      .text_size("normal")
      .on_key_down((e, cx) => {
        if (e.key === "down") move(1);
        else if (e.key === "up") move(-1);
        else if (e.key === "enter") this.choose(this.on?.key, cx);
        else if (e.key === "escape") closeOverlay(props().overlay);
        else return;
        cx.notify();
      })
      .children(
        list.map((it, i) =>
          v_flex()
            .when(i > 0 && (it[1].endsWith(".close") && !it[2]?.keep_agents || ["machine.remove", "terminal.kill"].includes(it[1]) || it[1] === "app.help" || (it[1] === "app.theme" && list[i - 1][1] !== "app.theme")), el => el.child(div().mx(7).my(4).h(1).bg(t.border)))
            .child(h_flex()
            .id(`mi-${keyOf(it)}`)
            .h(31)
            .px(8)
            .gap(9)
            .rounded(7)
            .items_center()
            .justify_between()
            .text_color(t.foreground)
            .when(chosen && i === this.at, (el) => el.bg(t.selected))
            .hover((s) => s.bg(t.hover))
            .on_click((_e, cx) => this.choose(keyOf(it), cx))
            .child(svg(menuIcon(it[1], it[2])).size(14).flex_none().text_color(t.muted))
            .child(div().flex_1().child(it[0]))
            .child(div().text_size("small").text_color(t.dim).child(shortcut(it[1], it[2])))),
        ),
      );
  }
}
