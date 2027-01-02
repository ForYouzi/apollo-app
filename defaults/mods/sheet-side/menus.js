import { div, svg } from "gpui-kit";
import { h_flex, v_flex, ScrollHandle } from "gpui-base";
import { closeOverlay, directKey, exec, machineLabel, machineRecords, machines, openOverlay, panes, props, run, shared, spaces, window } from "apollo";
import { coreMachines, DEFAULT_COLOR, PALETTE, markFill, place } from "./spaces.js";

export function formatShortcut(keys, mac) {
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

export function icon(name, size) {
  return svg(`mods/workspace-chrome/${name}.svg`).size(size).flex_none();
}

const herdEnabled = () => Boolean(shared("herd.enabled"));

export class SidebarMenu {
  constructor(options, cx) {
    this.options = options;
    this.at = 0;
    this.colors = false;
    this.focus = cx.focus_handle();
    this.focus.focus();
    if (options.menu === "group") return;
    if (options.menu !== "space") {
      this.scroll = ScrollHandle.new();
      cx.spawn(async cx => {
        await coreMachines().then(list => { this.coreMachines = list; }).catch(() => null);
        cx.notify();
      });
      return;
    }
    const space = spaces().find(s => s.id === options.space);
    const cwd = space && place(space, panes());
    if (!cwd) return;
    cx.spawn(async cx => {
      try {
        const on = space.machine;
        const [top, common] = await Promise.all([
          exec("git", ["rev-parse", "--path-format=absolute", "--show-toplevel"], { cwd, on }),
          exec("git", ["rev-parse", "--path-format=absolute", "--git-common-dir"], { cwd, on }),
        ]);
        if (top.code === 0 && common.code === 0) {
          this.git = common.stdout.replace(/\n$/, "") === `${top.stdout.replace(/\n$/, "")}/.git` ? "main" : "linked";
          cx.notify();
        }
      } catch {}
    });
  }

  machines() {
    const close = () => closeOverlay(props().overlay);
    const active = spaces().find(s => s.active)?.machine ?? null;
    const next = machinesFromSpaces();
    const names = new Set([...machines(), ...(this.coreMachines ?? [])].map(m => m.name).filter(Boolean));
    for (const remote of [...names].sort()) {
      if (!next.has(remote)) next.set(remote, null);
    }
    return [
      ...[...next].map(([name, space]) => ({
        label: name ? machineLabel(name) : "This computer", icon: name ? "server" : "monitor", checked: name === active,
        action: () => {
          close();
          if (machines().some(m => m.name === name && m.off)) run("machine.connect", { machine: name });
          else if (space) run("space.select", { id: space.id });
          else run("space.new", { machine: name ?? "" });
        },
      })),
      ...(herdEnabled() ? [
        { label: "Add a machine…", icon: "plus", separated: true, action: () => {
          close();
          openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { tab: "herd" } });
        } },
        { label: "Your herd settings", icon: "settings", action: () => { close(); run("app.settings", { section: "machines" }); } },
      ] : [
        { label: "Add a machine", icon: "plus", separated: true, action: () => { close(); run("machine.add"); } },
        { label: "Manage machines", icon: "settings", action: () => { close(); run("app.settings", { section: "machines" }); } },
      ]),
    ];
  }

  // How the sidebar is grouped, and the order of the agents in it.
  groupItems() {
    const space = shared("sidebar.group") === "space", tabs = shared("agents.sort") === "grouped";
    const item = (label, icon, checked, name, by, more) => ({ label, icon, checked, ...more, action: () => { closeOverlay(props().overlay); run(name, { by }); } });
    const hint = formatShortcut(directKey("sidebar.group"), window()?.platform === "macos");
    return [
      item("Machine", "server", !space, "sidebar.group", "machine", { caption: "Group by", ...(space && { hint }) }),
      item("Space", "layers", space, "sidebar.group", "space", !space && { hint }),
      item("Priority", "clock", !tabs, "agent.sort", "priority", { caption: "Order of the agents" }),
      item(space ? "Order of the tabs" : "Grouped by space", "layers", tabs, "agent.sort", "space"),
    ];
  }

  spaceItems() {
    const { space: id } = this.options;
    const all = spaces(), space = all.find(s => s.id === id), key = s => s.group ?? s.id;
    // It stands where its first part does. That one moves among those of its machine, past the next one that a person sees.
    // In a list without boxes (`apart`) each part stands for itself.
    const first = s => this.options.apart ? s : all.find(part => key(part) === key(s)), seen = all.filter(s => first(s) === s), moved = space && first(space);
    const [up, down] = [-1, 1].map(step => moved && seen[seen.indexOf(moved) + step]).map(s => s && (s.machine ?? null) === (moved.machine ?? null) ? s : null);
    const act = (label, icon, name, args) => ({ label, icon, action: () => {
      closeOverlay(props().overlay);
      run(name, args);
    } });
    const command = (label, icon, name) => ({ label, icon, hint: formatShortcut(directKey(name, `${name}:${id}`), window()?.platform === "macos"), action: () => {
      closeOverlay(props().overlay);
      run(name, { id });
    } });
    const worktree = (label, action) => ({ label, icon: "git-branch", action: () => {
      closeOverlay(props().overlay);
      openOverlay({ mod: "worktree", kind: "dialog",
        ...(action === "open" ? { width: 560, height: 480 } : { width: 440, height: 260 }),
        props: { space: id, action } });
    } });
    // One on several machines: by space the menu is about all of it, by machine about what runs there.
    const parts = all.filter(s => space && key(s) === key(space)), whole = parts.length > 1 && shared("sidebar.group") === "space";
    const where = m => m ? machineLabel(m) : "this computer", taken = new Set(parts.map(s => s.machine ?? null));
    const closed = m => Boolean(m) && Boolean(machineRecords()?.find(k => k.name === m)?.network || machines().some(k => k.name === m && !k.connected));
    const joins = space && ![...taken].some(closed) && all.some(s => key(s) !== key(space) && !all.some(other => key(other) === key(s) && (taken.has(other.machine ?? null) || closed(other.machine))));
    return [
      command("Rename", "square-pen", "space.rename"),
      ...(space?.named ? [act("Use folder name", "folder", "space.rename", { id, name: "" })] : []),
      act("New tab", "plus", "tab.new", { space: id }),
      ...(up ? [act("Move up", "chevron-up", "space.move", { id: moved.id, index: up.index })] : []),
      ...(down ? [act("Move down", "chevron-down", "space.move", { id: moved.id, index: down.index })] : []),
      ...(this.git ? [worktree("New worktree", "new"), worktree("Open worktree", "open")] : []),
      ...(this.git === "linked" ? [worktree("Remove worktree", "remove")] : []),
      { label: "Color", icon: "circle-check", action: () => { this.colors = !this.colors; this.colorAt = -1; } },
      ...(joins ? [act("Join with…", "layers", "space.join", { id })] : []),
      ...(parts.length < 2 ? [] : whole ? parts.map(s => act(`Take ${where(s.machine)} out`, "minus", "space.leave", { id: s.id })) : [act(`Take it out of ${space.name}`, "minus", "space.leave", { id })]),
      ...(parts.length < 2 ? [{ ...command("Close", "x", "space.close"), separated: true }]
        : [{ ...(whole ? act("Close space", "x", "space.close", { id, all: true }) : act(`Close what runs on ${where(space.machine)}`, "x", "space.close", { id })), separated: true }]),
    ];
  }

  // The list can change while it is open: the chosen entry stays chosen, and `at` is only the row it is
  // in now. False once it is gone: then nothing is chosen, until the person moves.
  follow(list) {
    if (this.on && this.on.at === this.at) {
      const i = list.findIndex(it => it.label === this.on.key);
      this.at = this.on.at = i < 0 ? Math.max(0, Math.min(this.at, list.length - 1)) : i;
      return i >= 0;
    }
    this.at = Math.max(0, Math.min(this.at, list.length - 1));
    this.on = list[this.at] && { at: this.at, key: list[this.at].label };
    return Boolean(this.on);
  }

  chooseColor(token) {
    const id = this.options.space;
    if (spaces().some(s => s.id === id)) run("space.color", { id, color: token });
    closeOverlay(props().overlay);
  }

  render(t) {
    const menu = this.options.menu === "space" ? this.spaceItems() : this.options.menu === "group" ? this.groupItems() : this.machines();
    const chosen = this.follow(menu);
    const selected = shared("space.colors")?.[this.options.space] ?? DEFAULT_COLOR;
    return v_flex().id("sheet-side-menu").track_focus(this.focus).w_full().min_h(0).p(5).bg(t.popover).text_size("normal")
      .when(Boolean(this.scroll) && menu.length > 9, el => el.h(300).overflow_y_scrollbar().mode("hover").track_scroll(this.scroll))
      .on_key_down((e, cx) => {
        if (e.key === "escape") {
          if (this.colors) { this.colors = false; this.colorAt = -1; }
          else closeOverlay(props().overlay);
        } else if (e.key === "up" || e.key === "down") {
          this.colorAt = -1;
          this.at = (this.at + (e.key === "down" ? 1 : menu.length - 1)) % menu.length;
          this.on = null;
          this.scroll?.scroll_to_item(this.at);
        } else if (this.colors && (e.key === "left" || e.key === "right")) {
          const count = PALETTE.length;
          this.colorAt = this.colorAt < 0 ? (e.key === "right" ? 0 : count - 1)
            : (this.colorAt + (e.key === "right" ? 1 : count - 1)) % count;
        } else if (e.key === "enter") {
          if (this.colors && this.colorAt >= 0) this.chooseColor(PALETTE[this.colorAt][0]);
          else if (chosen) menu[this.at].action();
        } else return;
        cx.stop_propagation();
        cx.notify();
      })
      .children(menu.flatMap((item, i) => {
        const color = item.label === "Color";
        const row = h_flex().id(`menu-item-${item.label}`).h(31).px(8).gap(9).rounded(7).items_center().flex_none()
          .text_color(t.foreground).when(chosen && i === this.at, el => el.bg(t.selected)).hover(s => s.bg(t.hover)).cursor_pointer()
          .on_click((_e, cx) => {
            this.at = i;
            item.action();
            cx.notify();
          })
          .child(icon(item.icon, 14).text_color(t.muted))
          .child(div().flex_1().truncate().child(item.label))
          .when(Boolean(item.hint), el => el.child(div().flex_none().text_size("small").text_color(t.dim).child(item.hint)))
          .when(item.checked, el => el.child(icon("check", 14)))
          .when(color, el => el.child(icon(`chevron-${this.colors ? "down" : "right"}`, 11).text_color(t.dim)));
        if (item.caption) return [v_flex().flex_none().when(i > 0, el => el.child(div().mx(7).my(4).h(1).bg(t.border)))
          .child(div().px(8).pt(3).pb(4).text_size("small").text_color(t.dim).child(item.caption)).child(row)];
        if (item.separated) return [v_flex().flex_none().child(div().mx(7).my(4).h(1).bg(t.border)).child(row)];
        if (!color || !this.colors) return [row];
        return [row, h_flex().h(33).px(6).gap(3).items_center().children(PALETTE.map(([token, name], j) =>
          h_flex().id(`swatch-${token}`).size(28).items_center().justify_center().rounded(5)
            .tooltip(name).cursor_pointer().hover(s => s.bg(t.hover))
            .when(j === this.colorAt, el => el.bg(t.selected))
            .on_click(() => this.chooseColor(token))
            .child(h_flex().size(16).items_center().justify_center().rounded(4).bg(markFill(t, token))
              .when(token === selected, el => el.child(icon("check", 11).text_color(t.chrome))))))];
      }));
  }
}

function machinesFromSpaces() {
  const result = new Map([[null, null]]);
  for (const space of spaces()) {
    const name = space.machine ?? null;
    if (!result.get(name) || space.active) result.set(name, space);
  }
  return result;
}
