// The frame's command palette: everything you can do, by name, with its key.
// Places (spaces, tabs) stay in the picker. Fuzzy: your letters in
// order, word starts and runs rank higher. Empty: recent first, then every
// group. Choices are entries of their own ("Layout: Zen"); commands that need
// a name ask for it. Mods add entries of their own with `palette` in their
// mod.json. Enter runs, ↑/↓ move, Esc closes.
// The app's own mod: rewritten from the binary on every start.

import { View, div, svg } from "gpui-kit";
import { v_flex, h_flex, InputState, Input } from "gpui-base";
import { exists, readdir, readFile } from "fs/promises";
import { agents, appHome, commands, focused, knownAgents, machineLabel, machineRecords, machines, panes, spaces, terminals, layout, layoutOptions, layouts, keys, run, theme, themes, settings, props, closeOverlay, openOverlay, shared, window as win } from "apollo";

// The list keeps one height while you move, and shows as many rows and group titles as fit.
// With the search line it fits the popup (at most 85% of the window) down to ~550 px windows at zoom 1.3.
const LIST_H = 312;
const GAP = 12;
// The heights of rows, group titles and the search line, and the width of the keys. They grow with
// the text. Keys are words outside a Mac ("Ctrl ⇧ Page Down").
function sizes(mac) {
  const { ui_text_normal: normal = 1, ui_text_small: small = 1 } = settings();
  const px = (at1) => Math.round(at1 * Math.max(1, normal, normal * small));
  return { row: px(24), head: px(22), search: px(30), keys: px(mac ? 80 : 112) };
}
const GROUPS = ["Recent", "Tab", "Pane", "Space", "Agent", "Machine", "Layout", "Terminal", "Window", "Mod", "App"];

// The palette's names for commands: [command, args, group, title, keywords].
const NAMED = [
  ["tab.new", {}, "Tab", "New tab", "tab agent new task"],
  ["mod.open", { name: "picker" }, "Tab", "Go to space or tab…", "switch jump find"],
  ["tab.rename", {}, "Tab", "Rename tab", "tab"],
  ["tab.close", {}, "Tab", "Close tab", "tab kill"],
  ["tab.next", {}, "Tab", "Next tab", "tab"],
  ["tab.prev", {}, "Tab", "Previous tab", "tab"],
  ["tab.merge", {}, "Tab", "Move tab into…", "merge join another split panes"],
  ["tab.settle", {}, "Tab", "Put tab away", "settle hide later"],
  ["pane.split", { direction: "right" }, "Pane", "Split right", "vertical"],
  ["pane.split", { direction: "down" }, "Pane", "Split down", "horizontal"],
  ["pane.close", {}, "Pane", "Close pane", "kill"],
  ["pane.zoom", {}, "Pane", "Zoom pane", "maximize fullscreen"],
  ...["left", "right", "up", "down"].map((d) => ["pane.go", { direction: d }, "Pane", `Focus pane ${d}`, "move go"]),
  ["pane.next", {}, "Pane", "Next pane", "focus cycle"],
  ["pane.prev", {}, "Pane", "Previous pane", "focus cycle"],
  ["pane.last", {}, "Pane", "Go back to the last pane", "focus before return toggle"],
  ...["left", "right", "up", "down"].map((d) => ["pane.move", { to: d }, "Pane", `Move pane ${d}`, "arrange split beside above below"]),
  ...["left", "right", "up", "down"].map((d) => ["pane.swap", { direction: d }, "Pane", `Swap pane with the one ${{ left: "on the left", right: "on the right", up: "above", down: "below" }[d]}`, "trade exchange"]),
  ...["left", "right", "up", "down"].map((d) => ["pane.resize", { direction: d }, "Pane", `Move pane border ${d}`, "resize size bigger smaller wider"]),
  ["pane.move", {}, "Pane", "Move pane to…", "another tab space send"],
  ["pane.move", { to: "tab" }, "Pane", "Move pane to a new tab", "break out"],
  ["pane.move", { to: "space" }, "Pane", "Move pane to a new space", "workspace break out"],
  ["pane.rename", {}, "Pane", "Rename pane", "name title"],
  ["space.new", {}, "Space", "New space", "workspace"],
  ["space.rename", {}, "Space", "Rename space", "workspace"],
  ["space.close", {}, "Space", "Close space", "workspace kill"],
  ["space.next", {}, "Space", "Next space", "workspace"],
  ["space.prev", {}, "Space", "Previous space", "workspace"],
  ["layout.switch", {}, "Layout", "Next layout", "look switch"],
  ["layout.reset", {}, "Layout", "Reset layout", "new version default restore apollo's"],
  ["layout.clone", {}, "Layout", "Duplicate layout", "clone copy customize"],
  ["mod.clone", {}, "Layout", "Duplicate mod", "clone copy customize"],
  ["terminal.open", {}, "Terminal", "New terminal", "shell"],
  ["terminal.copy", {}, "Terminal", "Copy", "clipboard"],
  ["terminal.paste", {}, "Terminal", "Paste", "clipboard"],
  ["terminal.paste_image", {}, "Terminal", "Paste image", "clipboard picture"],
  ["terminal.search", {}, "Terminal", "Find in terminal…", "search"],
  ["terminal.select_all", {}, "Terminal", "Select all", "selection"],
  ["terminal.clear_selection", {}, "Terminal", "Clear selection", "deselect nothing"],
  ["terminal.clear", {}, "Terminal", "Empty terminal", "clear screen history scrollback reset"],
  ["terminal.history", {}, "Terminal", "Open history in editor", "scrollback log output vim code"],
  ["agent.rename", {}, "Agent", "Rename agent", "name title"],
  ["agent.interrupt", {}, "Agent", "Interrupt agent", "stop cancel"],
  ["agent.next", {}, "Agent", "Next agent", ""],
  ["agent.prev", {}, "Agent", "Previous agent", ""],
  ["agent.alert", {}, "Agent", "Go to the newest alert", "notification needs you finished waiting"],
  ["machine.add", {}, "Machine", "Add a machine", "remote ssh server connect devbox"],
  ["window.minimize", {}, "Window", "Minimize window", ""],
  ["window.maximize", {}, "Window", "Maximize window", "restore"],
  ["window.close", {}, "Window", "Close window", "quit"],
  ["app.settings", {}, "App", "Settings", "preferences options config look font theme sound"],
  ["app.help", {}, "App", "Keys", "keybindings shortcuts help"],
  ["app.welcome", {}, "App", "Welcome", "intro start onboarding"],
  ["app.whats_new", {}, "App", "What's new", "release changes news update"],
  ["app.reset", {}, "App", "Reset to the default screen", "escape hatch broken restore"],
  ["app.zoom_in", {}, "App", "Zoom in", "bigger font size"],
  ["app.zoom_out", {}, "App", "Zoom out", "smaller font size"],
  ["app.zoom_reset", {}, "App", "Reset zoom", "font size"],
  ["app.check_updates", {}, "App", "Check for updates", "new version release"],
  ["app.update", {}, "App", "Open the download page", "update new version release"],
  ["app.update_core", {}, "App", "Update apollo-core", "new version release"],
  ["app.test_notification", {}, "App", "Send a test notification", "alert message permission"],
  ["app.hide", {}, "App", "Hide Apollo", ""],
  ["app.hide_others", {}, "App", "Hide other apps", ""],
  ["app.show_all", {}, "App", "Show all apps", "unhide"],
  ["app.restart", {}, "App", "Restart Apollo", "relaunch"],
  ["app.quit", {}, "App", "Quit Apollo", "exit"],
];
// The pages of Settings; those of machines are with the machines.
const PAGES = [["look", "look"], ["keyboard", "Option key"], ["agents", "agents"], ["alerts", "alerts"], ["updates", "updates"]];

// Every action a person can do is in this list: scripts/actions.test.ts compares it with the commands,
// the menus and the keys. These get their entries further down, when there is something they can act on.
const BY_STATE = new Set([
  "tab.move", "tab.unsettle", "space.move", "space.color", "space.join", "space.leave", "agent.focus", "agent.background", "agent.sort", "sidebar.group", "terminal.pin", "terminal.right_click",
  "terminal.peek", "terminal.keep", "terminal.kill", "terminal.park", "terminal.start_again", "worktree.new", "worktree.open", "worktree.remove", "layout.toggle", "layout.show", "layout.hide", "layout.resize", "layout.select",
  "machine.connect", "machine.disconnect", "machine.rename", "machine.update", "machine.remove", "app.theme",
]);
// These are left out, and why.
const LEFT_OUT = {
  "pane.drag": "what a tab bar says while a pane is dragged",
  "tab.drag": "what a tab bar says while the pointer has a tab",
  "space.select": "Go to space or tab… lists them by name",
  "tab.select": "Go to space or tab… lists them by name",
  "pane.focus": "Focus pane left, Next pane and the like go to one",
  "agent.select": "Go to agent lists them by name",
  "terminal.scroll": "scrolling",
  "terminal.select": "selecting by cells, for mods",
  "terminal.adjust_selection": "moving in a selection",
  "terminal.send_key": "typing",
  "terminal.show": "for mods: a person peeks at a helper",
  "pane.info": "an answer, for scripts",
  "worktree.list": "an answer, for scripts",
  "hooks.list": "an answer, for scripts",
  "hooks.runs": "an answer, for scripts",
  "shell.run": "takes a line; those that your keys run are in the list",
  "layout.set": "takes a whole layout, for mods",
  "overlay.close": "Esc closes what is open, and this list is open",
  "app.palette": "this list",
  "app.download_update": "the same as app.update",
  "app.notify": "takes a text, for scripts",
};

function titleOf(name) {
  const [noun, verb] = name.split(".");
  return { group: noun.charAt(0).toUpperCase() + noun.slice(1), title: `${verb.replace(/_/g, " ")} ${noun}`.replace(/^./, (c) => c.toUpperCase()) };
}

const isObject = (v) => v !== null && typeof v === "object" && !Array.isArray(v);

// The `palette` list of each mods/<name>/mod.json; unreadable ones are skipped.
async function modPalettes(root) {
  const dir = `${root}/mods`;
  const found = [];
  let names;
  try {
    names = new Set((await readdir(dir)).filter((n) => !n.startsWith(".")).sort());
  } catch {
    return found;
  }
  for (const mod of names) {
    try {
      const list = JSON.parse(await readFile(`${dir}/${mod}/mod.json`, "utf8")).palette;
      if (!Array.isArray(list)) continue;
      for (const p of list) {
        if (!isObject(p)) continue;
        if (p.command === "mod.open") {
          const name = p.args?.name;
          try {
            if (!names.has(name) || !await exists(`${dir}/${name}/main.js`)) continue;
          } catch {
            continue;
          }
        }
        found.push({ ...p, mod });
      }
    } catch {}
  }
  return found;
}

const TARGET_ARGS = new Set(["id", "pane", "space", "terminal", "target"]);

// Check the manifest shape here; the command still checks its arguments and live targets.
function modEntry(p, known) {
  if (typeof p.title !== "string" || !p.title.trim() || typeof p.command !== "string") return null;
  const args = p.args ?? {};
  if (!isObject(args)) return null;
  const c = known.get(p.command);
  if (c) {
    const names = c.args.map((a) => a.name);
    for (const [k, v] of Object.entries(args)) {
      if (!names.includes(k) || (TARGET_ARGS.has(k) && v != null && typeof v !== "string")) return null;
    }
    for (const { name, required } of c.args) {
      if (!required || (name === "name" && p.command.endsWith(".rename") && args.name == null)) continue;
      if (args[name] == null || (typeof args[name] === "string" && !args[name].trim())) return null;
    }
  } else {
    const at = p.command.indexOf(".");
    if (at < 1 || p.command.slice(0, at) !== p.mod || !p.command.slice(at + 1).trim() || Object.keys(args).length) return null;
  }
  const group = typeof p.group === "string" ? p.group.trim() : "";
  return {
    name: p.command, args, group: group && group !== "Recent" ? group : "Mod",
    title: p.title, words: `${typeof p.words === "string" ? p.words : ""} ${p.mod}`,
    modArgs: c?.args,
  };
}

function entryId(name, args) {
  return `${name}:${JSON.stringify(args, (_k, value) =>
    isObject(value) ? Object.fromEntries(Object.keys(value).sort().map((k) => [k, value[k]])) : value)}`;
}

// Every entry for the state we're in now.
function projectEntries(projects) {
  const known = new Map(commands().map((c) => [c.name, c]));
  return projects.flatMap(({ id, name, palette, open }) => {
    const entries = Array.isArray(palette) ? palette.filter(isObject).map(p => ({ ...p, mod: id })) : [];
    const opens = p => (p.command === "mod.open" && p.args?.name === id) || p.args?.mod === id;
    if (!entries.some(p => opens(p) && modEntry(p, known))) {
      entries.push({ title: `${open ? "Close" : "Open"} ${name}`, group: "Project", command: "mod.open", args: { name: id }, mod: id });
    }
    return entries;
  });
}

// The terminal in front: over the tab, or in a pane or a block, also in the place of its own.
function inFront() {
  const here = focused(), child = here?.pane && agents().find((a) => a.focused && !a.pane);
  return child?.address ?? here?.shown ?? here?.terminal ?? null;
}
// Without a terminal these are about the one in front.
const OF_FRONT = new Set(["agent.rename", "agent.interrupt", "terminal.clear", "terminal.history"]);

const COLORS = ["cyan", "yellow", "blue", "magenta", "green", "red"];

// What the right-click menus do, for what is shown now and for each machine: the keyboard is enough.
// `open` opens a dialog instead of running a command. `terminal`: the one that was in front.
function hereEntries(terminal) {
  const list = [];
  const add = (group, title, name, args, words = "", open, child = false) => list.push({ name, args, group, title, words, open, child });
  // The parts of this layout that can be hidden, and the pages beside the terminals.
  const walk = (node, up = []) => [{ node, up }, ...(node?.children ?? []).flatMap((c) => walk(c, [...up, node]))];
  for (const { node, up } of walk(layout())) {
    const stack = up.at(-1), page = node?.content?.mod;
    if (node?.id === "sidebar") {
      add("Window", node.hidden ? "Show sidebar" : "Hide sidebar", "layout.toggle", { id: "sidebar" }, "toggle");
      const { size, fold, min = 120, max = 480 } = node, px = size?.px, folded = px <= fold, resize = (title, px, words) => add("Window", title, "layout.resize", { id: "sidebar", px }, words);
      if (!node.hidden && px) {
        if (folded) resize("Unfold sidebar", [JSON.stringify(["sidebar.width", shared("layout")]), "sidebar.width"].map((key) => shared(key)).find((width) => width >= min) ?? 268, "wide open");
        else if (fold && layoutOptions().sidebar_button !== "hide") resize("Fold sidebar", fold, "narrow icons rail");
        if (!folded && px < max) resize("Make sidebar wider", Math.min(max, px + 40), "resize size");
        if (!folded && px > min) resize("Make sidebar narrower", Math.max(min, px - 40), "resize size");
      }
    }
    if (!stack?.id || stack.type !== "stack" || !["files", "changes"].includes(page)) continue;
    const beside = stack.children.find((c) => c.content?.tab), holder = up.at(-2);
    const on = stack.active === node.id && !holder?.hidden, name = page === "files" ? "files" : "Git changes";
    const steps = !on ? [["layout.select", { stack: stack.id, child: node.id }], ...(holder?.hidden ? [["layout.show", { id: holder.id }]] : []), [`${page}.open`, {}]]
      : beside ? [["layout.select", { stack: stack.id, child: beside.id }]] : [["layout.hide", { id: holder?.id }]];
    list.push({ name: `page.${page}`, args: {}, group: "Window", title: `${on ? "Hide" : "Show"} ${name}`, words: `open close ${page === "files" ? "folder tree explorer panel" : "diff review commit panel"}`, steps });
    if (on && page === "files") add("Window", "Go to files", "files.open", {}, "focus folder tree panel");
    if (on && page === "changes") for (const [title, command] of [["Find in Git changes…", "find"], ["Next changed file", "next"], ["Previous changed file", "previous"],
      ["Git changes: actions for this line…", "menu"], ["Git changes: wrap lines on or off", "wrap"], ["Git changes: side by side on or off", "split"]]) add("Window", title, `changes.${command}`, {}, "diff review search comment ask open copy undo viewed");
  }
  const all = spaces(), space = all.find((s) => s.active);
  if (space) {
    // It stands where its first part does. That one moves among those of its machine, past the next one that a person sees.
    const first = (s) => all.find((part) => (part.group ?? part.id) === (s.group ?? s.id)), seen = all.filter((s) => first(s) === s), moved = first(space);
    for (const [side, step] of [["up", -1], ["down", 1]]) {
      const next = seen[seen.indexOf(moved) + step];
      if (next && (next.machine ?? null) === (moved.machine ?? null)) add("Space", `Move space ${side}`, "space.move", { id: moved.id, index: next.index }, "order");
    }
    if (space.named) add("Space", "Use folder name for space", "space.rename", { id: space.id, name: "" }, "automatic");
    for (const color of COLORS) add("Space", `Space color: ${color}`, "space.color", { id: space.id, color });
    for (const action of ["new", "open", "remove"]) add("Space", `${action[0].toUpperCase()}${action.slice(1)} worktree…`, `worktree.${action}`, { space: space.id }, "git branch checkout",
      { mod: "worktree", kind: "dialog", ...(action === "open" ? { width: 560, height: 480 } : { width: 440, height: 260 }), props: { space: space.id, action } });
  }
  const tabs = space?.tabs ?? [], tab = tabs.find((c) => c.active);
  if (tab && tabs.filter((c) => !c.settled).length > 1) for (const [side, by] of [["left", -1], ["right", 1]]) add("Tab", `Move tab ${side}`, "tab.move", { id: tab.id, by }, "order");
  for (const c of tabs) if (c.settled) add("Tab", `Bring back tab: ${c.title}`, "tab.unsettle", { id: c.id }, "settled away");
  const live = terminals(), own = live.find((k) => k.address === terminal);
  const everyone = agents(), agent = everyone.find((a) => a.address === terminal);
  // Two of one name: their addresses tell them apart, as ending the wrong one can't be undone.
  const apart = (list, name) => (one) => list.some((other) => other !== one && name(other) === name(one)) ? `${name(one)} (${one.address})` : name(one);
  if (agent) {
    add("Agent", agent.pinned ? "Unpin agent" : "Pin agent to the top", "terminal.pin", { terminal, pinned: !agent.pinned });
    // What takes the name off that its card shows.
    if (agent.agent_name) add("Agent", "Use the agent's own title", "agent.rename", { terminal, name: "" }, "automatic name");
    else if (agent.pane_name) add("Agent", "Use the agent's own title", "pane.rename", { pane: agent.pane, name: "" }, "automatic name");
  }
  if (tab?.named) add("Tab", "Take the tab's name away", "tab.rename", { id: tab.id, name: "" }, "automatic own title number");
  const title = apart(everyone, (a) => a.names.agent);
  for (const a of everyone) if (a !== agent) add("Agent", `Go to agent: ${title(a)}`, "agent.focus", { terminal: a.address }, `switch ${a.space_name ?? ""} ${a.program?.name ?? ""} ${a.status ?? ""}`);
  const parent = own?.parent && live.find((k) => k.address === own.parent);
  if (parent && panes().some((p) => p.terminal === terminal)) add("Agent", `Send back to ${parent.names.short}`, "terminal.park", { terminal }, "sub-agent helper parent");
  else if (agent?.pane) add("Agent", "Keep agent in the background", "agent.background", { terminal }, "detach hide run on without a tab");
  if (tab && everyone.some((a) => a.tab === tab.id)) add("Tab", "Close tab, keep agents", "tab.close", { id: tab.id, keep_agents: true }, "background detach run on");
  const shown = new Set(panes().map((p) => p.terminal));
  // Those in the background that no agent there started.
  const loose = new Set(everyone.filter((a) => a.background && !a.starter).map((a) => a.address));
  const helpers = live.filter(k => (k.parent || loose.has(k.address)) && k.state === "live" && !shown.has(k.address));
  const named = apart(helpers, (k) => k.names.short);
  for (const k of helpers) {
    const name = named(k);
    if (loose.has(k.address)) {
      const of = { terminal: k.address };
      add("Agent", `Peek at agent in the background: ${name}`, "terminal.peek", of, "show go");
      add("Agent", `Rename agent in the background: ${name}`, "agent.rename", of, "name title");
      if (k.agent_name) add("Agent", `Use own title for agent in the background: ${name}`, "agent.rename", { terminal: k.address, name: "" }, "automatic name");
      add("Agent", `Bring agent back from the background: ${name}`, "terminal.keep", of, "keep as a tab reattach");
      add("Agent", `Interrupt agent in the background: ${name}`, "agent.interrupt", of, "stop");
      add("Agent", `End agent in the background: ${name}`, "terminal.kill", of, "stop kill close");
      continue;
    }
    // An agent has the sign its card has; what else an agent started has none.
    const child = everyone.some((a) => a.address === k.address && a.starter), of = { terminal: k.address };
    add("Agent", `Peek at helper: ${name}`, "terminal.peek", of, "sub-agent", undefined, child);
    if (everyone.some((a) => a.address === k.address)) add("Agent", `Rename helper: ${name}`, "agent.rename", of, "sub-agent name title", undefined, child);
    if (k.agent_name) add("Agent", `Use own title for helper: ${name}`, "agent.rename", { terminal: k.address, name: "" }, "sub-agent automatic name", undefined, child);
    add("Agent", `Keep helper as a tab: ${name}`, "terminal.keep", of, "sub-agent", undefined, child);
    add("Agent", `Interrupt helper: ${name}`, "agent.interrupt", of, "sub-agent stop", undefined, child);
    add("Agent", `End helper: ${name}`, "terminal.kill", of, "sub-agent kill close", undefined, child);
  }
  add("Window", `Group by ${shared("sidebar.group") === "space" ? "machine" : "space"}`, "sidebar.group", {}, "sidebar machines spaces view switch");
  const grouped = shared("agents.sort") === "grouped";
  add("Agent", grouped ? "Sort agents by priority" : "Group agents by space", "agent.sort", { by: grouped ? "priority" : "space" }, "order list");
  if (own?.waiting) add("Terminal", "Start in another folder…", "terminal.start_again", { terminal }, "again missing gone conversation");
  if (own) {
    const program = own.labels?.["apollo.right-click"] === "program";
    add("Pane", program ? "Use Apollo right-click menu" : "Send right-clicks to pane", "terminal.right_click", { terminal, to: program ? "menu" : "program" }, "mouse");
  }
  // A space on several machines has a part on each, with the same mark.
  const key = (s) => s.group ?? s.id, parts = space ? spaces().filter((s) => key(s) === key(space)) : [], taken = new Set(parts.map((s) => s.machine ?? null));
  const network = (name) => machineRecords()?.find((m) => m.name === name)?.network, closed = (name) => Boolean(name) && (network(name) || machines().some((m) => m.name === name && !m.connected));
  if (space && ![...taken].some(closed) && spaces().some((s) => key(s) !== key(space) && !spaces().some((o) => key(o) === key(s) && (taken.has(o.machine ?? null) || closed(o.machine))))) add("Space", "Join space with…", "space.join", {}, "workspace machines together one");
  if (space && !network(space.machine)) for (const { name, connected } of machines()) {
    if ((name ?? null) === (space.machine ?? null) || !connected || network(name)) continue;
    add("Tab", `New tab on ${name ? machineLabel(name) : "this computer"}`, "tab.new", { machine: name ?? "" }, "space part start there");
  }
  if (parts.length > 1) for (const part of parts) {
    const where = part.machine ? machineLabel(part.machine) : "this computer";
    add("Space", `Take ${where} out of ${space.name}`, "space.leave", { id: part.id }, "workspace leave split apart");
    add("Space", `Close what runs of ${space.name} on ${where}`, "space.close", { id: part.id }, "workspace end part");
  }
  if (space?.machine) add("Space", "New space on this computer", "space.new", { machine: "" }, "workspace local");
  for (const { name: machine, connected, off } of machines()) {
    if (!machine) continue;
    const label = machineLabel(machine), words = `remote ssh server ${machine}`;
    if (connected) add("Machine", `New space on ${label}`, "space.new", { machine }, words);
    else add("Machine", `Connect ${label}`, "machine.connect", { machine }, words);
    if (!off) add("Machine", `Disconnect ${label}`, "machine.disconnect", { machine }, words);
    // A member of the network has the name it has there.
    if (!off || !machineRecords()?.find((m) => m.name === machine)?.network) add("Machine", `Rename ${label}`, "machine.rename", { machine }, `${words} name`);
    if (!off) add("Machine", `Update apollo-core on ${label}`, "machine.update", { machine }, words);
    add("Machine", `Remove ${label}`, "machine.remove", { machine }, `${words} forget delete`);
  }
  return list;
}

// The lines of the person's own keys (`shell.run`), by the name they gave or by what they run.
function ownLines(command) {
  if (!command) return [];
  return keys().flatMap(({ action }) => {
    let args;
    if (action.startsWith("shell.run:")) args = { line: action.slice(10) };
    else if (action.startsWith("{")) {
      try {
        const own = JSON.parse(action);
        if (own.command === "shell.run") args = own.args;
      } catch {}
    }
    if (typeof args?.line !== "string" || !args.line.trim()) return [];
    const title = typeof args.name === "string" && args.name.trim() ? args.name : `Run ${args.line}`;
    return [{ name: "shell.run", args, group: "Terminal", title, words: `${args.line} my own command key shell`, modArgs: command.args, id: entryId("shell.run", args) }];
  });
}

// `start`: the agents this space's machine can start.
function entries(mods = [], start = [], front = inFront()) {
  const known = new Map(commands().map((c) => [c.name, c]));
  const mac = win()?.platform === "macos";
  const list = NAMED.filter(([n]) => known.has(n))
    // Closing the window of a Mac app hides it, and only a Mac hides apps.
    .filter(([n]) => mac ? n !== "window.close" : !/^app\.(hide|show)/.test(n))
    .map(([name, args, group, title, words]) => ({ name, args, group, title, words }));
  for (const l of layouts()) {
    const t = { main: "Apollo", terminals: "Terminals" }[l] ?? l.charAt(0).toUpperCase() + l.slice(1);
    list.push({ name: "layout.switch", args: { name: l }, group: "Layout", title: `Layout: ${t}`, words: `look ${l}` });
  }
  // `app.theme` sets the half of its theme's lightness, so only the themes
  // that can show now are offered: dark ones in a dark window, light ones in a
  // light one.
  const dark = Boolean(settings().dark);
  for (const { name, light } of themes()) {
    if (Boolean(light) === dark) continue;
    list.push({ name: "app.theme", args: { name }, group: "App", title: `Theme: ${name.replace(/-/g, " ")}`, words: "colors look" });
  }
  for (const [section, about] of PAGES) if (mac || section !== "keyboard") list.push({ name: "app.settings", args: { section }, group: "App", title: `Settings: ${about}`, words: "preferences options" });
  const space = spaces().find((s) => s.active)?.id;
  for (const a of start) list.push({ name: "tab.new", args: { space, argv: a.run }, group: "Agent", title: `Start ${a.name}`, words: `new agent tab ${a.key}` });
  list.push({ name: "app.settings", args: { section: "machines" }, group: "Machine", title: "Manage machines", words: "settings remote ssh" }, ...hereEntries(front));
  // Anything new in the app shows up too, until it gets a better name here.
  const named = new Set(NAMED.map(([n]) => n));
  for (const c of known.values()) {
    if (named.has(c.name) || BY_STATE.has(c.name) || c.name in LEFT_OUT || c.args.some((a) => a.required && a.name !== "name")) continue;
    list.push({ name: c.name, args: {}, ...titleOf(c.name), words: c.about });
  }
  const all = list.map((e) => ({ ...e, id: `${e.name}:${JSON.stringify(e.args)}` }));
  for (const e of ownLines(known.get("shell.run"))) if (!all.some((o) => o.id === e.id)) all.push(e);
  if (!mods.length) return all;
  const have = new Set(all.map((e) => entryId(e.name, e.args)));
  for (const p of mods) {
    const e = modEntry(p, known);
    const id = e && entryId(e.name, e.args);
    if (!e || have.has(id)) continue;
    have.add(id);
    all.push({ ...e, id });
  }
  return all;
}

// The key whose action runs the same command and arguments, best one that needs no other before it.
// This is the one place that shows a key like "ctrl-b x": what is on screen all the time shows short ones.
function keyOf(e, bound) {
  const [first, ...other] = Object.keys(e.args);
  const value = e.args[first];
  let want = first === undefined ? e.name : null;
  if (typeof value === "string" || typeof value === "number") {
    const numericIndex = e.modArgs?.some((a) => a.name === "index") && /^\+?\d+$/.test(String(value));
    const shorthand = numericIndex
      ? first === "index" && Number.isSafeInteger(value) && value >= 0
      : first === e.modArgs?.[0]?.name && typeof value === "string";
    if (!e.modArgs || (!other.length && shorthand)) want = `${e.name}:${value}`;
  }
  const found = bound.filter(({ section, action }) => {
    if (section !== "global" && !(section === "terminal" && e.name.startsWith("terminal."))) return false;
    if (action === want) return true;
    if (!e.modArgs || !action.startsWith("{")) return false;
    try {
      const { command, args = {} } = JSON.parse(action);
      return command === e.name && entryId(command, args) === e.id;
    } catch { return false; }
  }).map((b) => b.keys);
  return found.find((keys) => !/\s/.test(keys.trim())) ?? found[0] ?? null;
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

// Fuzzy score of `q` in `text`, with the matched positions; null: no match.
function fuzzy(q, text) {
  const t = text.toLowerCase();
  let score = 0;
  let at = 0;
  let run = 0;
  const hits = [];
  for (const ch of q) {
    const i = t.indexOf(ch, at);
    if (i < 0) return null;
    const start = i === 0 || /[\s:.\-_/]/.test(t[i - 1]);
    run = i === at && hits.length ? run + 1 : 0;
    score += 1 + (start ? 6 : 0) + run * 3 - Math.min(i - at, 6) * 0.3;
    hits.push(i);
    at = i + 1;
  }
  return { score: score - text.length * 0.02, hits };
}

// What an entry runs. One that opens or hides a page does it in steps.
const choiceOf = (e) => e.steps ? `${e.id} ${JSON.stringify(e.steps)}` : e.id;

export default class Palette extends View {
  init(_props, cx) {
    // It takes the keyboard, and what is in front can end while it is open.
    this.front = inFront();
    this.query = "";
    this.input = InputState.new({ placeholder: "Type a command…" });
    this.input.on("change", (_e, cx) => { this.query = this.input.value(); this.at = 0; this.on = null; this.untouched = false; cx.notify(); });
    this.input.on("submit", () => {
      const rows = this.rows();
      if (this.follow(rows)) this.go(rows[this.at].e);
    });
    this.input.focus();
    cx.timer.after(600, () => this.input.focus());
    this.at = 0;
    // How far the list is scrolled, px.
    this.scroll = 0;
    this.recent = JSON.parse(localStorage.getItem("recent") ?? "[]");
    this.handle = cx.focus_handle();
    this.mods = projectEntries(props().projects ?? []);
    // As the + menu starts them, from the list it keeps.
    const machine = spaces().find((s) => s.active)?.machine ?? null;
    const startable = (list) => { const hidden = settings().hidden_agents ?? []; this.start = (list ?? []).filter((a) => a.installed && !hidden.includes(a.key)); };
    // Until the person types or moves it is on the first row, also when what it still has to read puts
    // another one there. A choice that is made stays, and so does one that is gone.
    this.untouched = true;
    const read = (cx) => { if (this.untouched && this.follow(this.rows())) this.on = null; cx.notify(); };
    startable(shared("new-menu.agents")?.[machine ?? ""]);
    cx.spawn(async (cx) => {
      try { startable(await knownAgents({ on: machine })); read(cx); } catch {}
    });
    cx.spawn(async (cx) => {
      const mods = await modPalettes(appHome());
      if (!mods.length) return;
      this.mods.push(...mods);
      read(cx);
    });
  }

  close() {
    closeOverlay(props().overlay);
  }

  // The list can change while it is open: the chosen entry stays chosen, and `at` is only the row it is
  // in now. False once it is gone: then nothing is chosen, until the person moves.
  follow(list) {
    if (this.on && this.on.at === this.at) {
      const i = list.findIndex(it => choiceOf(it.e) === this.on.key);
      this.at = this.on.at = i < 0 ? Math.max(0, Math.min(this.at, list.length - 1)) : i;
      return i >= 0;
    }
    this.at = Math.max(0, Math.min(this.at, list.length - 1));
    this.on = list[this.at] && { at: this.at, key: choiceOf(list[this.at].e) };
    return Boolean(this.on);
  }

  choose(key) {
    const row = this.rows().find((r) => choiceOf(r.e) === key);
    if (row) this.go(row.e);
  }

  go(e) {
    this.recent = [e.id, ...this.recent.filter((r) => r !== e.id)].slice(0, 20);
    localStorage.setItem("recent", JSON.stringify(this.recent));
    this.close();
    if (e.open) openOverlay(e.open);
    else if (e.steps) for (const [name, args] of e.steps) run(name, args);
    else if (e.name === "mod.clone" && !e.args.name) {
      openOverlay({ mod: "prompt", kind: "dialog", width: 380, props: {
        title: "Duplicate mod", hint: "Mod to copy; creates <name>-copy",
        command: { name: "mod.clone", args: {} },
      } });
    } else {
      const args = OF_FRONT.has(e.name) && !e.args.terminal && this.front ? { ...e.args, terminal: this.front } : e.args;
      run(e.name, e.name === "layout.clone" && !e.args.name ? { name: shared("layout") ?? "main" } : args);
    }
  }

  // The rows to show: grouped when empty, ranked while typing.
  rows() {
    const all = entries(this.mods, this.start, this.front);
    const q = this.query.trim().toLowerCase().replace(/\s+/g, "");
    if (!q) {
      const recent = this.recent.map((id) => all.find((e) => e.id === id)).filter(Boolean).slice(0, 5);
      const rest = GROUPS.slice(1).flatMap((g) => all.filter((e) => e.group === g && !recent.includes(e)));
      const others = all.filter((e) => !GROUPS.includes(e.group) && !recent.includes(e));
      return [...recent.map((e) => ({ e, head: "Recent" })), ...[...rest, ...others].map((e) => ({ e, head: e.group }))];
    }
    const rank = (e) => this.recent.indexOf(e.id);
    return all
      .map((e) => {
        const title = fuzzy(q, e.title);
        const more = fuzzy(q, `${e.group} ${e.title} ${e.name} ${e.words}`);
        const best = title ?? (more && { score: more.score - 4, hits: [] });
        return best && { e, score: best.score, hits: best.hits };
      })
      .filter(Boolean)
      .sort((a, b) => b.score - a.score || (rank(a.e) < 0 ? 99 : rank(a.e)) - (rank(b.e) < 0 ? 99 : rank(b.e)));
  }

  title(t, text, hits, on) {
    if (!hits?.length) return div().truncate().text_color(on ? t.foreground : t.muted).child(text);
    const parts = [];
    let cur = "";
    let lit = false;
    [...text].forEach((ch, i) => {
      const h = hits.includes(i);
      if (h !== lit && cur) {
        parts.push([cur, lit]);
        cur = "";
      }
      lit = h;
      cur += ch;
    });
    if (cur) parts.push([cur, lit]);
    return h_flex().children(parts.map(([s, h]) => div().text_color(h ? t.accent : on ? t.foreground : t.muted).when(h, (d) => d.font_semibold()).child(s.replace(/ /g, "\u00a0"))));
  }

  render() {
    const t = theme();
    const rows = this.rows();
    const bound = keys();
    const chosen = this.follow(rows);
    // One continuous strip: each row (and the group title before it) at a
    // fixed y. Scrolling moves the strip in pixels, only as far as it takes to
    // keep the selected row (and its group's title, if it opens one) in view.
    const mac = win()?.platform === "macos";
    const { row: ROW_H, head: HEAD_H, search, keys: KEYS_W } = sizes(mac);
    const tops = [];
    let y = 0;
    rows.forEach((r, i) => {
      const head = !this.query && (i === 0 || r.head !== rows[i - 1].head);
      tops.push({ head, title: y, row: y + (head ? HEAD_H : 0) });
      y += (head ? HEAD_H : 0) + ROW_H;
    });
    const total = y;
    const fixed = total > LIST_H;
    this.maxScroll = Math.max(0, total - LIST_H);
    const sel = chosen && tops[this.at];
    if (sel) {
      const from = sel.head ? sel.title : sel.row;
      if (from < this.scroll) this.scroll = from;
      if (sel.row + ROW_H > this.scroll + LIST_H) this.scroll = sel.row + ROW_H - LIST_H;
    }
    this.scroll = Math.max(0, Math.min(this.scroll, this.maxScroll));
    // In a scrolling list each item is placed at its edges from the model
    // above, not stacked: GPUI rounds every height to whole pixels, and a
    // stack of rounded heights drifts away from the model (19 px at zoom 1.3
    // by row 40, cutting the selection off). Edges from the model can't add up.
    const place = (el, start, end) =>
      fixed
        ? el.absolute().left(0).right(0).top(start - this.scroll).bottom(LIST_H - (end - this.scroll))
        : el.flex_none().h(end - start);
    const visible = (start, end) => !fixed || (end > this.scroll && start < this.scroll + LIST_H);
    const list = [];
    rows.forEach((r, i) => {
      const { head, title, row } = tops[i];
      if (head && visible(title, row)) list.push(place(h_flex(), title, row).pl(KEYS_W + GAP).items_center().text_size("small").font_semibold().text_color(t.dim).child(r.head));
      if (!visible(row, row + ROW_H)) return;
      const on = chosen && i === this.at;
      const k = keyOf(r.e, bound);
      list.push(
        place(h_flex(), row, row + ROW_H)
          .id(`pl-${choiceOf(r.e)}`)
          .pr(8)
          .gap(GAP)
          .items_center()
          .rounded(5)
          .cursor_pointer()
          .text_size("normal")
          .when(on, (el) => el.bg(t.selected))
          .hover((s) => s.bg(t.hover))
          .on_click(() => this.choose(choiceOf(r.e)))
          // Its place stays empty without a key, so all names start at the same x. A helper has its sign there.
          .child(h_flex().w(KEYS_W).flex_none().justify_end().text_size("small").text_color(t.accent)
            .when(Boolean(k), (el) => el.child(div().truncate().child(formatShortcut(k, mac))))
            .when(!k && Boolean(r.e.child), (el) => el.child(svg("mods/workspace-chrome/corner-down-right.svg").size(12).text_color(t.dim))))
          .child(div().flex_1().min_w(0).overflow_hidden().child(this.title(t, r.e.title, r.hits, on)))
          .when(Boolean(this.query), (el) => el.child(div().flex_none().text_size("small").text_color(t.dim).child(r.e.group))),
      );
    });
    return v_flex()
      .id("palette")
      .track_focus(this.handle)
      .w_full()
      .min_h(0)
      .p(6)
      .gap(4)
      .bg(t.popover)
      .on_key_down((e, cx) => {
        const k = e.key;
        if (k === "escape") return this.close();
        // Stops at the ends: wrapping jumps out of sight.
        if (k === "down") this.at = Math.min(this.at + 1, rows.length - 1);
        else if (k === "up") this.at = Math.max(this.at - 1, 0);
        else if (k === "pagedown") this.at = Math.min(this.at + Math.floor(LIST_H / ROW_H), rows.length - 1);
        else if (k === "pageup") this.at = Math.max(this.at - Math.floor(LIST_H / ROW_H), 0);
        else return;
        this.on = null;
        this.untouched = false;
        cx.stop_propagation();
        cx.notify();
      })
      .child(
        // A solid block above the keys, joined to the field: the eye finds where to type.
        h_flex()
          .h(search)
          .flex_none()
          .pr(8)
          .gap(GAP)
          .items_center()
          .rounded(6)
          .bg(t.canvas)
          .child(h_flex().w(KEYS_W).h_full().flex_none().items_center().justify_center().rounded_l(6).bg(t.accent)
            .child(svg(mac ? "frame/palette/command.svg" : "mods/workspace-chrome/search.svg").size(16).text_color(t.accent_foreground)))
          .child(Input.new(this.input).flex_1().h_full().text_size("normal").text_color(t.foreground))
          .child(div().text_size("small").text_color(t.dim).child("Esc")),
      )
      .child(
        rows.length
          ? div()
              .id("palette-rows")
              .relative()
              .when(fixed, (el) => el.h(LIST_H).overflow_hidden())
              .on_scroll_wheel((e, cx) => {
                // The event bridge converts both wheel and touchpad deltas to pixels.
                this.scroll = Math.max(0, Math.min(this.scroll - e.delta.y, this.maxScroll));
                this.untouched = false;
                // The selection stays on screen, so the next frame doesn't scroll back to it.
                // A row that opens a group is shown with its title, so the title counts.
                while (this.at < rows.length - 1 && (tops[this.at].head ? tops[this.at].title : tops[this.at].row) < this.scroll) this.at++;
                while (this.at > 0 && tops[this.at].row + ROW_H > this.scroll + LIST_H) this.at--;
                cx.notify();
              })
              .children(fixed ? list : [v_flex().children(list)])
          : div().px(16).py(14).text_size("normal").text_color(t.dim).child(`Nothing matches "${this.query}". Places are in the picker.`),
      );
  }
}
