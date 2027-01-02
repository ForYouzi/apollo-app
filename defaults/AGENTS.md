# Apollo

<!-- Written by Apollo on every start. Edits here are overwritten. -->

If `AGENTS.local.md` is in this folder, read it too: the person's own notes
on their setup (what they changed and how they like it). Apollo never writes
or replaces it; put lasting notes about this machine's setup there.

This folder is **Apollo's whole interface, as files**. Apollo
is a desktop app for terminals and coding agents, and it redraws itself from
these files while it runs: change a layout, a key or a panel here and the
window follows within a second. Shipped layouts and mods are Apollo's:
change settings for look, or clone before editing structure/code (see Layouts).
When someone asks for something ("a sidebar
of my PRs", "give ctrl+1 back to the shell", "make it warmer", "move the
agents list to the right"), you do it by editing these files or writing a
mod. Nothing in the default interface is special: the spaces sidebar, the
agents list, the tab bar, menus, dialogs and notifications are built
from the same parts you have.

## Two programs

- **`apollo-app`**, the window: spaces, tabs, layouts, panels.
- **apollo-core (`apc`)**, which runs every terminal and agent. They keep
  running when the window closes or updates. You can use `apc` yourself:
  start a terminal, read its screen, send it text, wait for an agent
  (`apc --help`). Apollo is one client of it.

`apollo-app` controls this app; `apc` controls apollo-core.

## What you can and can't do

You can: rearrange and restyle the whole window (layouts), rebind any key,
write panels (mods) that list, filter and act on spaces, tabs, agents
and terminals, open dialogs, popups and floating blocks, show a live
terminal inside a block, run any app command, run programs (`exec`) and
fetch URLs, keep state per mod or shared between mods, animate natively.

You can't: use HTML, CSS, a web view, Node APIs or `setTimeout`; draw
outside your block except through overlays; change how a terminal itself
draws text; read or change other mods' code at run time.

## What mods are written in

Mods use **gpui-kit** (its gpui-shell): JavaScript that describes **GPUI**
elements, a native GPU UI (`div()`, flex, children,
`.on_click`). There's no DOM: the script describes, Rust draws. Background:
https://gpui-kit.com. Apollo carries its own copy with additions
(`frames`, `loop`), so **the type files here are the truth**:
`gpui-kit.d.ts` for elements and `apollo.d.ts` for the app's data and
commands. They're rewritten on every start to match this version.

## Changing things safely

- Edits apply at once. If a file is invalid, the app keeps the last good
  version and writes why to `<name>.error` (`layout.error`, `keys.error`,
  `settings.error`, `programs.error`). Check after every edit.
- `app.log` says when the app or a mod failed, in the app's own words (`log` in `settings.json`,
  below). What exactly a script said is in `apollo-app check`.
- `apollo-app check-settings` reads `settings.json`, `keys.json`, `programs.json`, `themes/` and
  `layouts/` without a window, says what does not count, also a setting the app doesn't
  have, and exits 1 when something is wrong. It changes nothing.
- `apollo-app check <mod folder>` loads a mod once and checks its initial
  description and eager native elements, including virtual lists and motion.
  It does not lay out the mod or run deferred rows, nested renders, or later
  async states. Never call a mod done without a passing check; also try it
  in the app.
- **Escape hatch:** `ctrl-alt-shift-escape` always works: it sets the shown
  layout and `keys.json` aside (`*.reset-<time>`) and goes back to the
  default `main` layout. Nothing can rebind it.

## Seeing the window

`apollo-app shot [file.png]` saves the current window frame as a PNG
and prints its absolute path (default: `apollo-shot.png` in your current
folder). Use it when debugging mod UIs: inspect spacing, colors, terminal
images, overlays, popups and floats. It captures the app, not the desktop,
at the window’s physical pixel size, even when covered or minimized. No
screen-recording permission is needed. Apollo must be running; before its
first frame or during GPU recovery it reports an error instead of a PNG.
`APOLLO_APP_HOME` selects which running window to ask, as with `status`.

## The files

| File | What it decides | Applied |
|---|---|---|
| `layouts/<name>.json` | the window and its whole look: blocks, theme, fonts, backgrounds, pane frames; one file per layout (`main`, `terminals`, any you add) | live |
| `keys.json` | what every key does | live |
| `settings.json` | the person: zoom, sounds, fonts, layout options, worktree directory | live |
| `mods/<name>/` | panels: small JavaScript programs | live (hot reload) |
| `AGENTS.local.md` | the person's notes on their setup, for agents | never written by Apollo |
| `programs.json` | how programs show (name, icon, tile), on top of the built-in table | live |
| `icons/` | the shipped program icons | written by Apollo (put your own elsewhere) |
| `frame/` | the app's own screens (welcome, ...) | rewritten by Apollo on every start: don't edit, it won't stick |
| `machines-seen.json` | what each other machine showed last, so that one that is away is still there after a start | written by Apollo |
| `view.json` | this screen's selected space/tab/pane, zoom, settled tabs, recent spaces and seen attention | written by Apollo |
| `app.log`, `app.log.1` | what the app did and what failed, 1 MB each | written by Apollo |
| `shared.json`, `data/`, `seen.json`, `installed.json`, `github-mods.json`, `window.json`, `windows.json` | mod state, bookkeeping, where the window was (size, maximized), mods' windows (spots, kept ones) | written by Apollo |

Shared state is saved atomically in the background, with the latest change winning.
If `shared.json` is invalid, Apollo logs an error and keeps it as
`shared.json.corrupt-<time>` before starting empty.
`apollo-app check` uses empty shared state in memory and leaves this file untouched.

## The model: spaces, tabs, terminals

Every layout shows the same world; a layout may show less, never a
different one. Each machine keeps its spaces, tabs and splits in its core's
`apollo.layout` document. Connected screens and Apollo TUI share that layout and
live terminals, not their focus, zoom or attention: close one, open the other,
and everything is there. Use commands to change structure and never write that
document yourself; there is no `spaces.json`. The last change wins; structural
commands fail while that machine's layout is unavailable. An id is `w1` for a space,
`w1:t2` for a tab and `w1:p3` for a pane, and none is used twice.
Mod pane props are stored as given, never machine-qualified. Space order is local
machine first, then the machines as `apc machine ls` has them; `space.move` stays inside its machine's block
and takes the `index` of the space whose place it gets, as `spaces()` has it.
In the expanded Spaces sidebar, drag a space to reorder it within its machine;
the highlighted line shows where it will land.

- **A space can be on several machines.** Each machine has a part of it, which is a space in that machine's own layout,
  and a common mark (`spaces()[i].group`) says that they are one: one name, one color, one entry in the lists and one tab
  bar, with the tabs of this computer first and then those of the other machines in the order above. `spaces()` has each part.
  `tab.select {index}`, `tab.next`, `space.select {index}` and `space.next` count over all parts. Programs stay where they run.
  `space.join {id?, with}` makes two one, `tab.new {machine}` starts on a machine and makes the part that is missing, and
  `space.leave {id?}` takes a part out. Never join by a name or a repository: only when a person asks. One space has one part on
  a machine, and devices of an Apollo Network keep their spaces apart. A tab bar of your own shows
  `spaces().filter((s) => s.group && s.group === space.group)`, or only `space` without a `group`.
- **A tab can show programs of several machines.** `panes()` has each where it is seen: its `tab` is in the space of one
  machine, and its `terminal` (`box/t7`) says where the program runs; while `terminal.show` has another one in its place, `shown`
  is that one. So never take the machine of a space for that of a pane. A split
  beside one starts on that one's machine. Closing it ends the program there; while its machine is away only the pane
  goes, and the program runs on. A space with nothing of its own to see is not in `spaces()` meanwhile.
- A **space**, or a part of one, is a place to work, on one machine: this one, or another
  from `apc machine ls` (`spaces()[i].machine`). Apollo leaves out machines
  added with `--hidden` (an agent's short-lived sandbox): no spaces, not in
  `machines()`, and mods listing machines skip `temporary`.
  A space nobody named is called after where its first terminal is now
  (its repo, else its folder, `~` at home) and follows it; once named
  (`space.rename`), the name stays; renaming to "" goes back.
  `spaces()[i].named` says which. Where a space is now is its terminals'
  live folders (`panes()[i].cwd`), not the folder it was made in: new
  tabs start where its focused pane is, and the default mods take a
  space's repo from its first terminal.
  If starting in an inherited folder fails, new spaces, tabs and splits retry in
  that machine's home. Explicit invalid folders still fail.
- A **tab** is a piece of work in a space: its terminals and how they're
  split right and down. One nobody named is called by its place (1, 2,
  ...); `tab.rename` names it ("fix login"). A space
  has one or more; closing the last one closes the space (it stays in
  `recent`).
  A name the app gave after the program (`terminal.open`, `terminal.keep`) has `automatic: true`; what a
  person called the tab stays, also the program's own name. The + menu opens agents in unnamed tabs. The tab bar follows the
  agent and shows the shell again after exit. Double-click a tab to set its name.
- A tab can be **settled** (`tab.settle`): put away on this screen, still running;
  `settled` on each tab. The shipped layouts don't use it (they list every
  tab); a mod that does can hide or fold settled tabs. Showing one, or an
  agent in it needing the user, brings it back.
- A **pane** is a terminal on screen, or a **mod** beside them (a markdown
  viewer, a board, a git panel): `pane.split {direction, mod, props}`. A
  mod pane splits, zooms, closes and gets a header like any pane, keeps
  the keyboard when clicked, and is saved with its tab; its `props` tell
  it what to show (a file, a folder). Closing a terminal pane ends its
  terminal, and a program exiting closes its pane, even if Apollo was closed.
  Terminal panes are kept by their machine's core (`keep: true`). A lost
  terminal (core crash, reboot, logout) returns in its last folder with the
  same address. Programs that provide resume instructions (OSC 7577) start
  again there; other panes get a fresh shell. Splits and mod panes stay.
  Agents that Apollo knows come back in the same conversation, on this computer, on other
  machines and in WSL: Claude Code, Codex, Pi, Cursor, Devin, Antigravity, oh-my-pi, Mastra Code,
  OpenCode, Copilot, Kimi, Droid, Grok, Hermes, Kilo Code, Qoder, Qwen Code and Letta. The agent's
  **hook** tells core which conversation is open (`apollo-app integration install <agent>`, see
  Commands). Claude Code on this computer comes back without one too, while the window is open;
  Copilot and Pi also report to core by themselves. An agent keeps the options it was started with,
  never gets more rights, and its first message isn't sent again. The pane gets a shell instead when
  an option isn't known (all of Claude Code and Codex are; of the others only those that pick a
  conversation), with a value with line breaks, a very long command (8 KB or 64 arguments), or a
  relative `CLAUDE_CONFIG_DIR` or `CODEX_HOME` (on Windows, any). A conversation open in two
  terminals comes back in the newest; the other gets a shell. Nothing comes back while core runs as
  administrator on Windows. `"restore_agents": false` in settings.json turns this off for every
  agent, and takes back what core was told. One that Apollo TUI started follows the setting of
  Apollo TUI. A popup of Apollo TUI (a label that starts with `tui.`)
  and what it started are left alone.
  An exited or killed terminal is closed, not restarted.
  When the folder of an agent that would come back is gone, its pane waits with its
  conversation, and a notification says so once. Core starts it when the folder is back;
  `terminal.start_again {terminal?, folder?}` starts it in another folder now. Its record in
  `terminals()` has `waiting: true` and `missing_folder` meanwhile.
  Focus, zoom, recent spaces, settled tabs and seen attention stay on this screen.
- Every terminal is a core terminal. Apollo labels the ones in a pane with
  `apollo.pane=<id>`; never set that yourself. **A terminal you start with
  `apollo.space` and `apollo.tab` gets a pane there**:
  `apc run --keep --label apollo.space=<id> --label apollo.tab=<id> -- claude`.
  Both labels go once it has its pane.
  Labels use ids local to that machine; remote ids shown by the app have a
  `<machine>/` prefix (strip it when writing labels on that machine). Adoption
  also enables core keep; `terminal.park` removes the pane and disables keep.
  `terminal.keep` also lets a helper outlive the agent that started it, and
  `terminal.park` ties it to that agent again, unless it was started to outlive it.
  When a core change is needed, `terminal.keep` / `terminal.park` acknowledge
  with `pending: true`: the pane comes or goes at once, and core hears of the rest
  when that is written; failures show a toast. A helper of an agent on another machine gets its pane a moment later, so
  that answer has no `pane`.
  Normal quit waits for pending terminal changes and layout writes; remote waits are bounded.
  A name that is no id becomes a new space or tab, with an automatic name; the next
  terminal that asks for the same name joins it.
  Terminals without the labels (another app's) stay out of Apollo's
  screens, on this computer and on other machines, but for agents: see "in the background" below.
- **Agents** are terminals whose program reports a status (OSC 7501):
  `working`, `blocked`, `idle`, or `done` = finished while the user wasn't
  looking (it becomes `idle` once they look). A space's and a tab's
  status is the most urgent of its agents: blocked > done > working > idle.
- **Sub-agents** are terminals an agent started with `apc run`: the core
  records the starter as `parent` (see `terminals()`). Parent addresses use
  the app's machine names, or a bare ID for this computer, when they can be
  mapped; otherwise they stay as the core reported them. They have no pane. `agents()`
  lists those that are agents right after the one that started them, with `pane` "", `starter`
  (its address) and `depth` (how many agents are above it). The sidebar shows each as a card set in
  below its starter, two steps at most, with a small ↳ before its icon. They move together: in both
  orders, pinned with their starter, in the box of its machine, and one that needs the person lifts
  them all. One with a pane has `starter` null and stands for itself. A server or a test an agent started is no agent:
  it is only in `terminals()`. `agent.focus` or `terminal.peek` opens one in a card over the tab, with
  the keyboard in its program, Esc too. The ✕ in its bar, the key of `tab.close` and a click beside
  the card close it. Closing a peek leaves the terminal running, and `terminal.keep` gives one a pane:
  a tab in the space of the nearest ancestor with a pane on the terminal's machine, else in the
  shown space or the first one there. One that an agent on another machine started goes to that one's space: into the part
  on its own machine, or into a new one. When such a starter is gone for good and nothing ends the helper any more, it stays in
  that space with `starter_closed: true` and `starter` null, until a person keeps it as a tab or ends it. The peek's Keep button is hidden if that machine has no space, but not for an agent in the background.
  One that is blocked rings once, as an agent in a pane does; that it is done is news only for its starter.
  A person who closes an agent, or its pane or tab, is asked first (unless `confirmed`) while agents that end with it are
  working or blocked. A script is never asked.
- An agent **in the background** runs without a pane, and no agent started it: its tab was closed with
  `tab.close {keep_agents: true}`, `agent.background` or Apollo TUI took its pane away, or a script
  started it. `agents()` lists those at its end with `background: true`, `pane` "", the space they came
  from (`space` "" when that is gone) and the `pane_name` and `tab_name` they had; those they started come
  after them, with `background: true`, `starter` and `depth`. The sidebar shows them as the group **Background**. They are
  `done` and ring like one in a pane. They are in the shared layout, so they stay after a restart of
  the window or the core. `agent.focus` opens one over the tab, `terminal.keep` brings it back into its
  space, `terminal.kill` ends it. `apollo-app ls` has them in `background`.
- Ctrl-click (Cmd-click on macOS) a live terminal address in terminal text to
  peek at it. Bare addresses refer to the machine of the terminal showing them;
  use `machine/address` for another machine. Names and non-live addresses aren't links.
  A URL opens; a file path that exists (absolute, `~/`, relative or a bare name
  in the terminal's folder, `path:12:3`) shows the file in its folder. A live
  address wins over a file of the same name. A URL a program broke across rows
  links whole once its `(…)` or `[…]` closes on a later row.
- **Agent navigation order** belongs to the mods. A mod displaying agents calls
  `setAgentOrder(list.map(a => a.address))` on render so `agent.next`,
  `agent.prev` and `agent.select {index}` (1 = first) use that order. Apollo
  keeps the last published order until the next call or app restart,
  skips agents that are gone, and appends unlisted agents in model order.

## Layouts: `layouts/<name>.json`

Each file is one whole window. `layout.switch` (`ctrl-shift-l`, `cmd-shift-l` on macOS) cycles
through them, `layout.switch {name}` picks one; `shared("layout")` is the
shown one's name. The default is `main` ("Apollo"). Its active tab joins
the terminal surface, with Files beside the panes when open.
`sheet-side` is one list from top to bottom: a box per machine, this computer's first, with its
spaces and below them its agents, those that other agents started too (`sidebar-machines` in the stack `sidebar-body`).
A layout of your own can have the two lists apart instead: blocks with `"part": "spaces"` and
`"part": "agents"`, as in `sidebar-lists`, without the stack around them. While a machine is away
(`connected` false in `machines()`) its box is dimmed, agents there say what they were doing
(`Was working`) and for how long it has been away, and a note over its terminals says so. One the
person disconnected keeps its box, with a Connect button. Right-clicking a space, an agent or a
machine opens its menu; the command palette has the same actions for what is shown and for every machine. `sheet-pane` puts the machine and the space before a remote
pane's name.
`sheet-tabs` shows tabs, opens the new-tab menu and remembers the Files panel
per space. The tab in front has a line under it in the theme's `accent`; a spinner marks a tab where an agent
works, a dot one that needs the person or is done. `#2` after a name is the number for
`tab.select:2`. For a key that goes to the space's last tab, bind `sheet-tabs.last`. On Windows a
shield marks this computer's tabs while the core runs as administrator. The welcome sets which of Files and Changes have a button in
shared `"workspace.panels"`. The Changes page (`changes` mod) takes the terminals' place: it is
beside the tab block in the stack `center`, and its button, Esc and any command of a person that
goes to a pane show the terminals again. Changes and Files are about the current agent's repository: the one
of the pane with the focus, by the folder its program is in now (`panes()` has it as `cwd`; that of `terminals()` is where it began).
The page stays with it while it is open. It shows in one scroll:
uncommitted work, what is new since comments were given or files ticked, or the whole branch. The
person can comment on lines and give the comments to an agent whose folder is in that repository, in any
of its worktrees, on the same machine: they arrive as one paste in its input ("Please address these review
comments on the changes in this repository:", then `file:line`, the quoted line and the comment), and the person
presses Enter. For an agent in another folder the text says "in the worktree <folder> (branch <branch>)" instead:
the files are in that folder, not in yours. Changes and Files have a row to choose the worktree when the
repository has more than one. By themselves they show the folder in front, or the only other worktree with work
when that is a clean main checkout: an agent may work in a worktree with `cd` in its commands and is still seen. It can also undo a change, open a file in an editor, and commit only ticked files.
`changes.next`, `changes.previous`, `changes.find`, `changes.menu` (what a right-click offers, for the row the keys are on), `changes.wrap` and `changes.split` work while it is open. `files.open` gives
the Files panel the keyboard (arrow keys, Enter, Esc) once it shows; the command palette has Show files and Show Git changes. In your own layout, put
`{ "mod": "changes", "props": { "wide": true } }` in a stack beside the tab block for a page, or in a
panel without it. `tab.new {mod: "changes", props: {root, on, wide: true}}` opens one repository in a
tab. Comments and viewed marks are kept per machine and repository in `shared()`.
`sheet-pane` draws pane headers with `names.short` of what the pane shows. A double-click renames the agent, or the pane when no agent runs there. There is no
status row; the agent count sits in the Agents heading (with how many need
you when agents are grouped by space), and pane headers
show their folder's git branch.

Under Settings > Look, Pane gaps sets the space between split panes
(off, 2, 4, 8 or 12), and Sidebar button chooses whether the button folds
the sidebar or hides it. Folded, it is a strip of icons: each space's letter, each agent's
icon, and a dot for one that works, is done or needs you. At any other width it shows
everything. Space marks shows each space's
color as a bar on its card, alone or with a colored square holding its first letter or
leading emoji; folded always shows the square. These choices are saved under
`settings.json`'s `layouts.main` as `pane_gaps`, `sidebar_button` and
`space_marks`. The sidebar remembers its size, and machine
groups remember their folds. Agent groups fold for the current session.

Apollo also ships `terminals` ("Terminals", with tabs in the title bar and
a space picker).
Add a layout by writing a new file. The Files panel supports Windows folder paths with spaces,
parentheses and apostrophes, and preserves Unicode file and folder names
(including Chinese). Directory links expand as folders; their contents load
only when expanded. For either panel, put `bare` in the layout block's
`content.props`. For example,
`"content": { "mod": "files", "props": { "bare": true } }` drops the
panel's border, rounded corners and background so the layout's surface
shows through. It uses a 32 pt header without a line beneath it.

Personal layouts can also use the shipped `spaces`, `agents`, `tabs`,
`pane`, `workspace-chrome`, and `workspace-status` mods.

**Apollo's own layouts and mods are read-only.** They are replaced whole
on every start. Use settings.json for look (fonts, sizes, theme, colors,
sounds), where the layout leaves them unset. Apollo (main) has no look of
its own, so your settings decide it; Terminals brings its own
look. The theme picker overrides any layout. To change a shipped layout's
look beyond that, or its structure/code, clone it and edit the clone:

```sh
apollo-app do layout.clone '{"name":"main","as":"my-layout"}'
apollo-app do mod.clone '{"name":"files","as":"my-files"}'
```

`layout.clone` (Duplicate layout in the palette) copies the layout, its
clicks and its saved options, then switches to the clone. Without `as`,
Apollo picks the next free name starting at `<name>-copy`. An explicit name
must be free of both an existing layout and saved choices. If Apollo
finds saved choices but cannot copy them, the duplicate starts at defaults
and Apollo shows a notice. Automatic rescue copies also carry saved options.
A cloned layout records `cloned_from: {name, version}` and keeps its mod
references. Clones are yours and never updated.

`mod.clone` (Duplicate mod in the palette) defaults to `<name>-copy` and
refuses an existing destination. It rewrites its own `mods/<name>/` asset
paths and self-opening overlay names to the new name. Point your layout's
`content.mod` to the clone to change its code.

If you edit a shipped file anyway, the next start moves it to
`<name>-edited` (a mod folder or layout JSON; a number is added if taken),
copies its layout clicks, restores Apollo's version and shows a toast.
No-longer-shipped things go if
untouched, otherwise they stay.

Clicks (sizes, shown/hidden, stack child, floating spots, theme picks,
background, text size, pane header height and border/focus look) live
in `layouts/.state/` and survive restarts. Don't edit those files.
A deliberate layout-file edit beats a click on that field.
`layout.reset {name}` resets a shipped layout and its clicks, keeping its
previous file aside as `<name>.json.old-<time>`.

A layout is a tree of nodes. Four types:

- `block`: shows content. `"content"` is `{ "mod": "<folder>", "props": {...} }`,
  `{ "terminal": "t7" }`, `{ "tab": "active" }` (the shown tab's
  terminals as it arranges them), or `{ "agent": "focused" }`. An agent block
  shows one terminal at full size. It shows the agent chosen by `agent.focus`,
  `agent.select`, `agent.next` or `agent.prev`. Otherwise it shows the focused
  pane's agent or the first agent in navigation order.
- `row` / `column`: children side by side / stacked.
- `stack`: shows one child (`"active": "<child id>"`), with an optional
  `"header"` (a mod that draws tabs, or `"tabs"` for a plain built-in strip).
  With the tab block as one child, the others are pages in the terminals' place:
  when a person goes to a tab, space, pane or agent, or makes one, the tab block
  shows again, and close keys close the page, not the terminal behind it. A
  script's commands leave the page open.

Properties any node can have:
- `id` (unique; commands use it), `size`: `{ "px": 240 }` or `{ "weight": 2 }`
  (shares of what fixed siblings leave), `min` / `max` (px), `hidden`. `fold` (px, below `min`): a
  second, narrower size that only `layout.resize` gives; dragging can't reach it, and dragging
  from it goes to `min` or wider.
- Paint: `background` (a color; `{ "gradient": ["#2a6cbd", "#0b2a57"], "angle": 165 }`;
  or `{ "image": "backgrounds/sky.jpg", "fit": "cover" | "contain" }`, a path in
  the home folder), `border` (`{ "width": 1, "color": "border" }`), `radius`,
  `shadow` (`"sm" | "md" | "lg"`), `focus` (`{ "border": {...} }` when the
  focused pane is inside).
- Rows, columns and stacks can use `"corners": { "radii": [11, 11, 11, 11], "outside": "chrome" }`.
  Give top-left, top-right, bottom-right and bottom-left radii in px, capped at
  13 before zoom and half the shorter side after zoom. Supply the opaque color
  of the desk behind the corners. Program backgrounds and the unfocused veil
  follow the cut, as do square pane frames along a shared container edge.
  Keep mod backgrounds square where they reach these corners so the curve
  cuts them once. Corners stay off if the cut would touch an inset outline,
  overlap a rounded pane frame, or overlap a descendant with its own radius,
  visible border, visible focus border or shadow. The tab block's pane style
  counts even with no tab or when there is no frame. Any translucent line in
  that style needs an opaque solid frame background. Corners are ignored in
  overlays, under a rounded ancestor, or inside another declaration in effect.
  They are also ignored with blur or a translucent window background, an
  unknown or translucent outside color, or the declaring container's own
  radius, visible border, visible focus border or shadow. Zero radii,
  zero-width lines and fully transparent lines do not count as looks.
  A focus border still counts if its width differs from the resting border.
  Only `sm`, `md` and `lg` count as shadows.
  Pane-drop previews stay square. The curve can trim the scrollbar at the end
  of its track. Hit testing stays rectangular, so leave controls inset.
- `padding`: space inside the node's edge, px: `16` or `[vertical, horizontal]`.
- row/column: `gap` (px between children), `divider` (`{ "width": 1, "color": "border" }`),
  `resizable` (default true: drag the boundary). This applies to that row/column only.
  On a resizable boundary, the divider's optional `hover` color shows while the pointer
  is over it and `active` while dragging (default: `hover`), e.g.
  `{ "width": 1, "color": "#00000000", "hover": "accent" }` shows a line only then.
- `movable` (default true): panes can be dragged by their header or the app's top-center grip within their tab and to other tabs.
  Unlike `resizable`, it inherits: the nearest explicit ancestor wins, through the
  tab tree and then the layout's tab block and its ancestors. Root `"movable": false`
  opts the layout out. Composition terminal blocks aren't tab panes and never drag.
  Center drop swaps panes; an edge drop places beside it, and the outermost 24 px of the tab
  beside all others. Escape or dropping outside another pane cancels. Zoomed tabs and one-pane
  tabs don't drag. The grip appears on top-edge hover, regardless of the header's position or
  presence. A header on top drags once the pointer leaves its row, unless the mod stops the mouse
  down; header mods don't need drag handlers. `panes()` exposes `movable`.
  A tab bar's tab is dragged over the panes with `tab.drag`. Its middle counts as the right side, and so does that of a pane from another tab.
  A bar takes part in the drag of a pane, too: while one of `panes()` has `dragged`, it says with `pane.drag {over, leave?}` when the
  pointer comes to a tab (its id) or to the free part beside the tabs (`"new"`), and when it leaves that, and marks it. The app does the rest.
  A tab that shows only for a drag gets no keys: any key ends the drag, as Esc does, and goes nowhere.
- `floating`: blocks over this node (below).
- `window_drag: true`: dragging the node moves the window, a double-click
  maximizes it. A mod's own control inside opts out by stopping the press:
  `.on_mouse_down("left", (_e, cx) => cx.stop_propagation())`.
- Root only: `"titlebar": "none"` hides the system title bar so the layout
  draws its own (a bar mod in a `window_drag` block). macOS keeps its window
  buttons over the layout at `"traffic_lights": [x, y]` (px at zoom 1; at another zoom they stay in
  line with their row); leave them room. Where the system draws no buttons (`window().buttons`, Linux and
  Windows), the bar draws them with `window.minimize`, `window.maximize`, `window.close`.
  Windows' shipped tab bar and system strip use vector window icons, with a
  restore icon when maximized, rather than font glyphs.
- Root only: `"window_blur": true` blurs what's behind the window where the
  system can (macOS, Windows, some Wayland compositors). Colors with alpha
  then show the desktop through frosted glass: make `background` and
  `canvas` transparent and give the sidebar a translucent `chrome`
  (`"#0b102466"`). Nodes with solid colors stay solid. On Windows without a
  GPU the window stays opaque instead: the app draws the cheaper way meant
  for a CPU there (~30 fps, simple shadows, grayscale text; `GPUI_SOFTWARE_RENDER=force|off`
  in the app's environment overrides `auto`).
- Root only: `"title"` is the name Settings shows for this layout (else its file name).
- Root only: `"preview": "layouts/<name>.svg"` (or png): the picture the
  settings screen shows for this layout. Draw one when you make a layout;
  without it the person sees a plain frame. New layouts and `themes/*.json`
  show up in settings by themselves.
- Root only: `"terminal_menu": "my-menu"` chooses the mod for terminal
  right-clicks (including Shift+right-click). Omit it for the shipped `menu`;
  an unknown mod is one `info` line in `app.log` and falls back to `menu`. Clone a shipped
  layout before changing this field. Other menus are unchanged.
- Root only: `"link_handlers": ["my-browser", "my-viewer"]` chooses which mods
  handle Ctrl-clicks (Cmd-clicks on macOS) in terminals, in order. Holding the
  key over a link underlines it and shows its address or path (cut after 600 characters). In a terminal
  on another machine, a path is looked up there, shows as `devbox:/home/me/proj`, and
  opens as a new tab in its folder there unless a handler takes it. Clone a
  shipped layout before adding link handlers.
- Root only: `"toast": "my-toast"` chooses the mod that shows notifications
  in In-app mode, including Apollo's own alerts and every `notify()` call.
  An unknown mod is one `info` line in `app.log` and falls back to the shipped `toast`.
  The mod gets `props()` with `{title, body, level, icon, action, timeout, overlay}`
  (`timeout` is optional).
- Colors are theme names (`border`, `accent`, `surface`, ...) or `#rrggbb[aa]`.

A personal terminal menu replaces the whole menu; it doesn't merge items.
Create `mods/my-menu/main.js` and `mod.json` (e.g.
`{"place":"none","overlay":{"width":280,"height":100}}`), then set the layout root's
`"terminal_menu": "my-menu"`. It opens as a pointer popup, default 220×260 px;
its `mod.json` overlay width/height override those defaults. It gets
`props()` = `{tab: "pane", target: {pane, terminal}, overlay}`. Always use
`target.terminal` or `target.pane` in actions, not the focused terminal:
right-clicking a different terminal must act on the one clicked. A terminal
shown outside a tab (a layout terminal block, a window) has no pane:
`target.pane` is its block's id, not in `panes()`, so leave out pane items
there, as the shipped menu does. For example:

```js
import { View, div } from "gpui-kit";
import { props, run, closeOverlay } from "apollo";
export default class MyMenu extends View {
  render() {
    return div().id("split-target").child("Split this pane").on_click(() => {
      const {target, overlay} = props();
      closeOverlay(overlay);
      run("pane.split", {pane: target.pane, direction: "right"});
    });
  }
}
```

### Layout options

Add an `options` object at the root of the layout. While the layout is active,
its options appear in file order in the layout's card at the top of Settings > Look.

```json
{
  "options": {
    "compact": { "kind": "switch", "label": "Compact labels", "default": false },
    "detail": {
      "kind": "choice",
      "label": "Details",
      "description": "How much detail the panel shows.",
      "default": "short",
      "choices": [
        { "value": "short", "label": "Short" },
        { "value": "full", "label": "Full" }
      ]
    }
  }
}
```

Keys match `^[a-z_][a-z0-9_]*$`. The key `__proto__` is reserved. Labels
must be nonempty. Switch defaults are booleans. Choices need
two to six distinct, nonempty string values, each with a label, and a
default matching one value. Each option can have a description.
A malformed declaration of a supported kind is a layout error. Unknown
fields are ignored. An unknown kind is skipped and reported in
`layout.error` while the rest of the layout loads.

Mods can read `layoutOptions()` in `render` to get the active layout’s
values. For example, `layoutOptions().compact === true` checks the switch
above. Mods that read the values re-render when they change and keep their
instance state. Only supported declared keys are returned. `layout().options`
keeps the declarations in file order. A layout with no options
returns an empty object.

An option can apply `set` to existing nodes by id. A switch uses `"on"`
and may also give `"off"` an entry. A choice uses its declared values.
Values with no entry use the layout and its saved clicks.

```json
"set": {
  "4": {
    "main": { "content": { "pane": { "gap": 4 } } },
    "meter": { "hidden": true }
  }
}
```

A patch can change visibility, size and limits, gap, padding, divider,
background, border, focus, shadow, radius, corners, and font and terminal
metrics. A tab block can set look fields of its existing `content.pane`,
including `corners`, and look fields of its existing pane header. Each
field replaces its old value. Use `null` to clear an optional field. The
layout reader rejects unknown or ambiguous node ids,
undeclared values, invalid field values, theme changes, and changes to
structure or block content.

The selected value takes effect at once. Its fields win over saved clicks
while it is selected. Show, hide, toggle, and resize commands reject
changes to fields currently set by an option. Affected dividers cannot
be dragged.
Choose a value that leaves a field alone to use the saved click again.
If several selected options set the same field, the last one in file order
wins. Changing options writes their values to settings.json. The layout file
and click state stay separate. `layout()` shows the layout as written
with your clicks. Options that change the layout are not applied in it.
Pass that tree to `layout.set` to edit it as usual. On a personal layout,
`layout.set` writes saved clicks into the file, so a saved Show can make
a missing mod required. Read `layoutOptions()` for the selected choices.

Settings shows which positions need a missing mod. Unavailable positions
cannot be selected. The app uses an available default or another available
position. An optional block can stay hidden until its mod is installed,
even if a Show click was saved. Commands to show, hide or toggle a block
whose mod is missing report the missing mod. The saved click and option
preference return when the mod returns. `layoutOptions()` still reports
the preference.

### The look: on the layout

A layout's own look wins; settings.json fills what it leaves unset.
The theme picker overrides both. These go
on the root; on any other node they do nothing:

```json
{ "id": "root", "type": "row", "theme": "graphite", "colors": { "accent": "#a7b4c6" },
  "font": "Geist Mono", "font_size": 15, "ui_font": "Geist",
  "terminal_padding": [10, 6], "terminal_opacity": 1, ... }
```

- `theme`: `apollo`, `graphite`, `ink`, `moss` (dark), `paper` (light), or the name
  of a file in `themes/`; or one for each appearance:
  `"theme": { "light": "paper", "dark": "graphite" }` follows the system's
  light or dark mode (or the person's `appearance`). `app.theme {name}`
  sets the half of the name's lightness. A layout without a theme shows
  settings.json's theme, else apollo or paper. `colors` overrides any theme color by name (see
  `theme()` below), for terminals and panels alike: overrides apply in
  both appearances, so name theme colors (`chrome`, `canvas`) rather than
  writing hex when a layout should work light and dark.
- `themes/<name>.json`: `{ "background", "foreground", "selection",
  "cursor"?, "ansi": [16 colors], "colors"?: {...} }`, all `#rrggbb`; panel
  colors are derived from these, `colors` overrides them. Apollo ships
  `apollo` and `atom-one-dark`. It writes them when they are missing and keeps
  the ones you edited.
- `terminal_line_height`: row height multiplier (default 1, clamped to 0.8..2).
  Text stays centred; joining characters, cursors and images follow the rows.
- `terminal_cell_width`: column width multiplier (default 1, clamped to 0.8..2),
  like Ghostty's `adjust-cell-width` as a percentage (`-5%` is 0.95). Glyphs
  are placed in their cells as Ghostty places them.
- `ui_text_normal`, `ui_text_small` and `ui_text_big` (default 1, each clamped
  to 0.7..1.5): how big the panels' text is. Normal is
  names, buttons and what people type, as a share of the designed 13 px. Small
  (labels, hints and status) and big (titles) are shares of normal, so they follow it.
  Terminals, diffs and the file viewer keep the terminal's font and size. In a mod
  write `text_size("small")`, `text_size("normal")` or `text_size("big")` instead of
  a number, and `line_height(1.4)` (a share) instead of pixels, so text follows these.
- `terminal_padding`: space around the terminal grid, in pixels at zoom 1.
  In tab panes with a square frame, full-screen programs on the alternate
  screen fill the padding with the terminal's default background unless one
  single color covers at least 80% of the visible cells. That color stays
  while it covers at least 70% of the visible cells or 80% of the perimeter.
  A different color reaches the padding when it forms a full-width top or
  bottom bar or a full-height sidebar. A short colored accent can interrupt
  that band. Tabs and pills that occupy only part of an edge stay in the grid.
  A terminal also displayed in an agent block keeps its existing padding colors.
- `terminal_scroll_speed`: wheel and trackpad multiplier (default 1, clamped
  to 0.1..5), including mouse reports to programs. Small moves accumulate.
- `font` / `font_size`: the terminals', the Files preview's and the Changes
  diff's (px at zoom 1); `ui_font`: the mods' (their text sizes are their own,
  in px, and follow zoom). Optional: without them a layout uses settings.json's,
  else Apollo's (JetBrains Mono 14, Geist).
  Apollo (main) leaves these unset; Terminals sets text size 15.
  JetBrains Mono, Geist Mono and Geist ship with Apollo; any installed font
  works (a terminal font the machine lacks falls back to JetBrains Mono).
  A layout brings its own fonts: `.ttf`/`.otf` files in a mod's `fonts/`
  folder (or the home's `fonts/`) load at start and on the next look change,
  so a layout and its mod folder travel together.
- `font_weight` (100..900): the terminals' text weight. Default 500
  (Medium); 400 is Regular, 300 Light, using the family's nearest face.
- `font_weight_bold` (100..900): bold terminal weight (default 700), using the nearest face.
- `pane_scrollbars` in settings.json (default `true`): show terminal scrollback
  with a slim thumb and track. Drag the thumb or click the track to jump there.
  With little or no terminal padding, the hit lane overlays the last 8px;
  terminal columns do not change. Hidden in alternate-screen programs.
- `terminal_opacity` (0..1): below 1, the background behind a terminal
  (a pane frame's, the layout's gradient) shows through its text.
- Switching layouts switches the look. The theme menu changes the shown
  layout's root `theme`.

### Pane frames

The tab block says how each pane of the shown tab is wrapped:

```json
{ "tab": "active",
  "pane": { "gap": 6, "radius": 6, "background": "surface",
            "border": { "width": 1, "color": "border" }, "focus": { "width": 1, "color": "accent" },
            "header": { "content": { "mod": "pane" }, "height": 30, "position": "top", "reveal": "always" },
            "lone": false } }
```

- The look applies to every pane; `focus` replaces the border while the
  pane has the keyboard; `gap` is the space between panes.
- For rounded panes with a gap, give the tab block a solid `"background": "chrome"`
  and its pane style `"gap": 6, "corners": { "radii": [11, 11, 11, 11], "outside": "chrome" }`.
  Use the actual tab block background for `outside`, since that is what shows
  in the gap and behind the cut. The four radii and their limits are the same
  as for containers. The border, focus line, terminal padding, opted-in
  header and veil follow the curve when drawn. With `lone: false`, the only
  pane still rounds its content so splitting, zooming or switching tabs
  keeps the same shape. Its frame, header and program-background padding
  keep their usual rules. An empty tab has no pane to round.
  Keep header and pane mod backgrounds square where they reach the curve.
  The cut can trim the end of the scrollbar. Hit testing stays rectangular.
  Pane-drop previews stay square and grips can draw across the curve in
  narrow panes.
  Pane corners are ignored if the tab block's background isn't a matching
  opaque solid color, a node in the tab tree can change the backdrop or has
  its own corners, radius, visible border, focus border or shadow, or the
  pane frame has `radius` or a shadow. A translucent border or focus line
  needs an opaque solid frame background. Blur,
  a translucent window background and a rounded ancestor also disable the cut.
  A container cover in effect takes precedence throughout its subtree,
  including if an overlapping outline prevents the container's cut at paint time.
- `veil`: 0 to 1 (`"veil": 0.4`). Panes other than the tab's selected one
  fade by that much: the terminal's background colour (the theme's
  `background`, ignoring its alpha) is drawn over them at that opacity, so
  their text fades and the look follows the theme. With `terminal_opacity`
  below 1 it also covers what shows through the terminal. A dialog or input
  taking the keyboard doesn't veil the selected pane, and a zoomed tab isn't
  veiled. Clicks go through it. The header isn't under it: a header mod reads
  the strength from `panes()` (`veil`, 0 when its pane isn't faded) and fades
  what it likes. The shipped layouts use 0.3 and no `focus` line: the pane
  that isn't faded is the active one. Their headers fade too, but never
  "Needs you" or that a machine is away.
- `header`: a mod drawn on each pane, one copy per pane, with
  `props().pane` and `props().terminal`. It reads its live facts from
  `panes()` (title, folder, branch, agent status, focused, zoomed, veil, scroll)
  and its buttons run pane commands with that pane (`pane.split`, `pane.zoom`,
  `pane.close`). `scroll` is `{ total, offset, len, from_bottom }` for a
  terminal pane's history viewport (`from_bottom` is 0 at the end; `scroll`
  is null on the alternate screen). Reads get current numbers. Mods refresh
  only on transitions between the end, history, and the alternate screen;
  scrolling and output within one of those states do not refresh them just
  because the numbers changed. Set `"program_background": true` on a header to
  paint the program's resolved solid background under the mod on the
  alternate screen. This works on square tab panes and panes using
  `pane.corners` with a square underlying frame. The mod can choose contrasting text with
  `panes().find(p => p.pane === props().pane)?.program_background`, a live
  `#rrggbb` color including the pane's veil. It is null when the header did
  not opt in or the pane uses its usual fill. The header uses a program-set
  default color only when default-background cells are the color that covers
  the screen under the `terminal_padding` rule and the terminal is opaque.
  On a mixed screen where no color wins, `program_background` is null.
  Keep an opted-in header mod's content inside its header row.
  The mod's own background still draws over the app's fill. `position`: `top` or
  `bottom`; `reveal: "hover"` shows it only while the pointer is on the pane,
  drawn over the terminal so the terminal never resizes. The shipped `pane`
  mod keeps its divider on the terminal-facing edge and reads the frame
  position from `layout()`.
- `lone: true` frames a tab's only pane too (default: only when split).
  Set `"focus_lone": false` in the pane frame to keep the regular border
  when the tab has one pane or a pane is zoomed. The header and the rest
  of the frame still show. By default the focus line shows whenever a
  framed pane has the keyboard.
- Each layout has its own, so one can stay bare while another makes
  every pane a card.

### Floating blocks

```json
"floating": [ { "id": "board", "content": { "mod": "board" }, "edge": "left", "align": "center", "peek": 52 } ]
```

A floating block sits over its node, `edge` (`top`, `right`, `bottom`,
`left`) and `align` along it (`start`, `center`, `end`), 12 px in. It sizes
to its content (render nothing to hide it). Drag it anywhere except on
selectable text and inputs. Let those handle their own drags by letting
mouse-down propagate. On release the block springs to the nearest edge
and third, and Apollo saves the new spot. Clicks and hovers on it never reach what's underneath.

`peek` (side edges only) makes it a drawer: only that many px next to the
edge show until it's hovered, then the rest slides out; it slides back a
moment after the pointer leaves. The mod draws one full layout and never
changes it on hover (that's what keeps it smooth): put what should peek
(status, icons) on the edge side of each row.

Apollo draws the frame around a floating mod (theme background, border,
rounded corners, shadow; accent border while dragged), like a dialog's,
with 5 px above and below. The mod draws only its content, no panel: on a
side, rows can run edge to edge. It reads `placement()`:
`{ edge, align, vertical, hovered, dragging }`. Lay out vertically when
`vertical` (left/right edges), horizontally otherwise; on the right edge,
mirror rows so their edge side is on the right.

A small layout using the retained sidebar and tab mods:

```json
{ "id": "root", "type": "row", "divider": { "width": 1, "color": "border" },
  "children": [
    { "id": "sidebar", "type": "column", "size": { "px": 240 }, "min": 40, "max": 480,
      "divider": { "width": 1, "color": "border" },
      "children": [
        { "id": "spaces", "type": "block", "content": { "mod": "spaces" } },
        { "id": "agents", "type": "block", "content": { "mod": "agents" } } ] },
    { "id": "work", "type": "column",
      "children": [
        { "id": "tabs", "type": "block", "size": { "px": 30 }, "content": { "mod": "tabs" } },
        { "id": "main", "type": "block", "content": { "tab": "active",
          "pane": { "gap": 6, "radius": 6, "border": { "width": 1, "color": "border" },
                    "focus": { "width": 1, "color": "accent" } } } } ] } ] }
```

Sidebar on the right: swap the two children of `root`. No sidebar: set
`"hidden": true` on `sidebar` (the user can toggle it: `ctrl-shift-b`, `cmd-b` on macOS).
Narrower than 160px, `spaces` and `agents` draw a compact rail of icons; folding them resizes
`sidebar` to 44 (76 on macOS, room for the traffic lights). `sheet-side` draws icons only when
`sidebar` is 56 or less, the width its button folds it to; wider, however narrow, it shows
everything: each space and each agent as a two-line card, the space's with its folder and Git
branch (narrower than 200, the branch is only in the tooltip). Its boxes are the machines, or with `sidebar.group`
`"space"` the spaces, each with a part for every machine it is on. By space an agent on another machine has a chip with
that machine's name; by machine one whose space stands on another machine has a chip with the name of the space. Its `min` is 120 and its `fold` 56, so only the button folds it, and dragging the folded one wider opens it. Where
spaces and agents are lists of their own, the spaces list sets its share of the height: as tall as its spaces, so that neither list
scrolls where both fit. Where they don't, it has at most half or four spaces, and at least one. Leave out `"resizable": false` on `sidebar-lists` to drag that line yourself instead. On macOS,
the tabs also leave room for the window buttons when the sidebar is narrower.

### Layouts and mods other people made

Asked to add one from a folder, such as one on GitHub (a layout is
`layouts/<name>.json` and the `mods/<name>/` it needs; a mod is only
`mods/<name>/`, maybe with a `keys.json` of the keys it expects):

1. Read every file before writing anything. Before adding,
   tell the person if a mod reaches the network, runs programs (`exec`,
   `apc`) or reads files outside its own folder.
2. Copy the layout file to `layouts/` and each mod folder to `mods/`.
   Never overwrite: if a name is taken (yours
   or Apollo's), rename the new one: its file or folder, the `mod` names in
   the layout, and the mod's own `mods/<name>/` paths.
3. Fit it to this setup only where its assumptions don't hold (a missing
   program, a name clash) or the person asks.
4. A mod's `keys.json`: merge it into the person's. Add its sections and
   keys, and ask before replacing a key they already use.
5. `apollo-app check` each mod; for a layout, then `layout.switch {name}`.
   The person's own layout stays as it was; `ctrl-shift-l` switches back,
   and deleting the files removes it.

A mod that is on GitHub by itself has a command:

```sh
apollo-app mod install owner/repo            # its default branch; owner/repo@v1.2 for a tag, branch or commit
apollo-app mod install owner/repo/mods/clock # one of several
apollo-app mod update                        # all of them, or: update clock
apollo-app mod list
apollo-app mod remove clock
```

- It shows the commit, the files and what the code names (programs, network, files), and asks.
  Without a terminal it only shows that and ends with 2: tell the person what it says, and add
  `--yes` when they agree. Still read the code first: the list is no proof.
- The mod is a folder with a `main.js` (or `link.js`): the repository itself, its only `mods/<name>/`, or the
  folder you name. It goes to `mods/<name>/`, named after its folder or the repository.
- It runs `apollo-app check` once before the mod counts, with no programs, network or writes. Nothing else of it runs.
- `update` shows what changed since the commit you have. A tag or commit you named stays the one you named:
  `install` it again with another one to move.
- A mod with any change of the person's is never updated or removed. A `jsconfig.json` of their own stays
  when the mod is updated, and it keeps the mod from being removed. Links, files over 4 MB, a mod
  over 16 MB and hidden files don't come along: hidden ones are left out, the others stop the install.
- `github-mods.json` says what came from where. Don't edit it.

## Keys: `keys.json`

On upgrade, an untouched keys file from an earlier release gets the current
shortcuts. Any edit, even whitespace, keeps the entire file as yours; new default
shortcuts must then be added by hand.

```json
{
  "global":   { "ctrl-shift-t": "tab.new", "ctrl-shift-o": "pane.split:right", "alt-1": "space.select:1" },
  "terminal": { "ctrl-shift-c": "terminal.copy", "ctrl-left": "send:\u001bb", "ctrl-1": "terminal" },
  "layout:terminals": { "ctrl-shift-pagedown": "space.next", "ctrl-shift-pageup": "space.prev" },
  "mod:editor": { "ctrl-s": "editor.save" }
}
```

- Sections: `global`, `layout:<name>` (while `layouts/<name>.json` shows),
  `terminal` (a terminal has focus), `mod:<name>`. The more specific section
  wins: `layout:terminals` over `global`, `terminal` over both.
  Keys bound to `terminal.copy` and `terminal.paste` in `terminal` also copy
  and paste in text fields and copy selected mod text unless a `global`,
  `layout:` or `mod:` binding uses the same key.
- An action is a command (`name`, or `name:value`: the value fills the
  command's first argument), `send:<text>` (types into the terminal),
  `<mod>.<command>` (delivered to that mod's `nextCommand()`), or `terminal`
  (the program gets the key).
- Named, typed command arguments use an object instead of a string:
  `"ctrl-shift-r": {"command": "layout.resize", "args": {"id": "sidebar", "px": 240}}`.
  `command` names an app command; `args` is an object (optional, defaults to `{}`).
  It can pass several arguments, numbers, booleans, arrays or nested objects.
  String actions keep their literal first-argument shorthand, including numeric
  indexes. `agent.select:2` selects the second agent in navigation order.
  `space.new:{work}` names a space `{work}`, and `space.new:{}` names it `{}`.
  Invalid binding objects or rejected arguments show an error toast when pressed;
  the key does not go to the terminal program.
- The person's own command on a key is `shell.run`: `"cmd-g": "shell.run:lazygit"` opens it over the
  tab, and `{"command": "shell.run", "args": {"line": "git push", "name": "Push", "place": "background"}}`
  runs it unseen. The palette and the Keybinds dialog list it by `name`, else by its line. Bind these
  instead of writing a mod that only starts a program.
- Plain ctrl+letters go to the program unless bound. Programs rely on
  ctrl+c, ctrl+d, ctrl+l, ctrl+r, ctrl+w, ctrl+a, ctrl+e, ctrl+u, ctrl+k,
  ctrl+z and ctrl+[ (Escape); ctrl+alt is AltGr on Windows; option+digits
  and letters type characters on many Mac keyboards (`[`, `@`). Don't pick
  these on your own. If the person asks for one, bind it and tell them what
  it takes from typing.
- Windows AltGr and dead-key compositions type text in terminals. macOS
  dead keys compose accents through native text input; Option keeps its
  keyboard-layout characters rather than acting as Alt.
- On macOS, shifted punctuation shortcuts accept both spellings from the
  current layout: `cmd-shift-]` and `cmd-}` match the same US-layout keypress.
- Keys can follow each other: `"ctrl-b x"` is ctrl+b, then x. Such a key is shown only beside its action in the
  command palette and in the list of keys. Menus, buttons and hints show a key only when one press is enough, and none
  when there is no such key. In a mod, `directKey("pane.close")` gives the key to show; `keys()` has them all.
- The macOS menu bar runs the same commands and shows the key that keys.json
  binds to each (string actions only). Rebinding updates the menus live.
- On macOS, Cmd-K empties the focused terminal (`terminal.clear`), Cmd-; goes back to the pane before
  (`pane.last`) and Cmd-Shift-A to the newest alert (`agent.alert`). Linux and Windows have no default for them.
- Terminal keys honor the program's negotiated Kitty mode, including on Windows.
- Windows terminal Escape stays separate from the following key.
- Renaming: `f2` names the focused pane (`pane.rename`), `alt-f2` the tab
  (`tab.rename`), `shift-f2` the space (`space.rename`). A pane's right-click
  menu has Rename too, and double-clicking a tab renames it. Where the desktop
  takes Alt+F2 (GNOME's run dialog), use the palette's Rename tab or rebind it.
- Search: `ctrl-shift-f` (Cmd-F on macOS) opens a find bar inside the focused terminal;
  Enter/Shift-Enter moves through matches and Escape closes it while the find field
  has focus. Clicking the terminal puts typing, including Escape, back in the program;
  the bar and its matches stay.
  Each terminal keeps its own query, and reopening selects it so typing replaces it. Search covers the screen and scrollback without replacing text selection.

## Commands

The one way to change anything; keys, mods (`run(name, args)`, or `await ask(name, args)` for what it answers), menus and
you use the same list. `apollo-app commands` prints every one with its arguments
(which are required) and what it does. Unknown argument names are errors and list
valid names; they never fall back to the current target. For example, closing a
space uses `apollo-app do space.close --id <id> --confirmed true`, not `--space`.
Target IDs (`id`, `pane`, `space`, `terminal`) must be strings. Other non-null
types are rejected before a current-target default applies; null means omitted.
The main ones:

- Spaces: `space.new {name?, folder?, tab?, argv?, task?, machine?, focus?, env?}`
  (machine: another machine from `apc machine ls`; omitted: the focused space's
  machine for keys and clicks, this computer for scripts; `""`: this computer.
  The space lives there, its tabs and splits stay there, and `spaces()` gives
  each space's `machine`, null here. Without folder, its terminals start in
  the focused terminal's folder when that terminal is on the same machine,
  else in that machine's home),
  `space.close {id?, all?, confirmed?, named?, plan?}` (of a space on several machines only the part with this `id`, or with
  `all: true` every part that can be reached; what runs on a machine that is away runs on, also later. It ends what
  belongs to the space, also where that is seen in another tab. What another space has and is only shown in it goes
  back to its own tab. `named`: an array of the terminals that may end, for all commands that close. With any other
  one there nothing ends. `plan` comes from the question to a person and stands for all that it showed: when anything of it
  changed by the yes, or until it is written, it asks again. A script gets an error then. It hears the answer when the close is written, with
  `ended_elsewhere`, `ends_later` and `runs_on` when there is something that it could not see),
  `space.rename {id?, name}` ("": its automatic name again; all parts get it, one that is away when it is back),
  `space.join {id?, with}` (the answer has `not_joined` when a part on another machine did not come along, with why), `space.leave {id?}`,
  `space.color {id?, color}` (cyan, yellow, blue, magenta, green, red or `#rrggbb`),
  `space.move {id, index}`, `space.select {index | id}`, `space.next`, `space.prev`.
  With no `argv`, the target core chooses that machine's default shell (PowerShell 7 when available on Windows).
- Git worktrees, each with a space of its own: `worktree.list {space?, folder?, machine?}`,
  `worktree.new {branch?, from?, path?, name?, space?, folder?, machine?, tab?, argv?, task?, focus?}`,
  `worktree.open {branch | path, space?, folder?, machine?, focus?}` and
  `worktree.remove {space | path | branch, folder?, machine?, confirmed?, force?, check?, named?, plan?}`.
  The repository is the one a space (default: the shown one) or a folder is in; `apollo-app do` in a
  shell takes the folder it runs in. A space on another machine has its worktrees there: pass its
  `space`, or `machine` and `folder`.
  `worktree.new` checks out a branch that exists; a new one starts at `from` (a branch, tag or commit;
  default: the commit that is checked out). Without `branch` a script gets a suggested name, such as
  `worktree/calm-river-3f2a`. `path` is a folder of its own, else `worktrees.directory` says where.
  It answers like `space.new`, with `path` and `branch`:
  `apollo-app do worktree.new --from main --argv '["claude"]' --task "Fix the login" --focus false`.
  `worktree.list` answers `repo` (null outside git), `main`, `folder`, `linked`, `directory` and `worktrees`: each with
  `path`, `branch`, `main`, `committed`, `locked` and the `space` that shows it.
  `worktree.remove` closes the worktree's space too. The branch stays; files that git ignores go. It
  refuses and says why when the worktree is locked, when a space would close without
  `confirmed: true`, and when work would be lost without `force: true`: uncommitted changes, commits
  on no branch, a submodule's unpushed commits (`loses` in the answer names them; `check: true`
  only looks, and `closes` in its answer says what ends and what runs on). Read what would be lost before you pass `force`. With both `space` and `folder`, only
  that space may close: when another one is in the worktree now, nothing is removed. For keys,
  `worktree.new`, `worktree.open` and `worktree.remove` open their dialogs.
- Other machines: `machine.add {target?}`, `machine.connect {machine?}`, `machine.disconnect {machine?}`,
  `machine.rename {machine?, name}`, `machine.update {machine?}` (copies this computer's
  apollo-core there), `machine.remove {machine?, confirmed?}`. `machine` defaults to the shown
  space's, else to the only one there is. Scripts get the result or the error, and no dialog:
  `machine.add` from a script only adds a machine that needs no sign-in and no install.
  A disconnected machine stays in `apc machine ls` with the state `disconnected`: apollo-core does not
  dial it, also after a restart, until `machine.connect`. It is in `machines()` with `off: true`, and its
  terminals keep running there. `machineRecords()` has what `apc machine ls --json`
  says of each, live; while one is updated that has `updating` and `percent`.
  Names have up to 32 letters, digits, spaces, - _ or . and may have upper case ("Dev Box"): that is what Apollo shows and
  `machineLabel(name)` gives. Commands, addresses and `--on` take the name apollo-core has,
  in small letters with - for a space (`dev-box`).
- Tabs: `tab.new {name?, space?, machine?, folder?, argv?, task?, focus?, env?}` (argv: an
  agent to run, task: its first message). Agents run in your interactive
  shell (including fish), which stays open after the agent exits. A terminal
  that exits with a nonzero code within two seconds of launch shows an error
  toast with its exit code and last output lines. Or `tab.new {name?, space?, mod,
  props?, focus?}` for a tab whose only pane is a mod (a file, a board; split a shell
  in beside it like any tab), `tab.close {id?, confirmed?, named?, plan?, keep_agents?}` (ends what is seen in it, also of other machines; closing the last tab
  closes its space and asks first unless confirmed; `keep_agents: true`: its agents run on in the
  background, and only the rest ends, so it asks only when there is some. While something in it is only just starting that is refused),
  `tab.rename {id?, name}` ("": called after its first agent again), `tab.move {id?, index | by}` (by: places left (-) or right (+), skipping settled tabs as `tab.next` does, wrapping),
  `tab.merge {id?, to, place?, focus?}` (the whole tab goes into another one, with its splits, and its programs run on.
  `to` is the id of a pane, to go beside that one, or of a tab, beside all of it; `place` is `"right"` (default),
  `"left"`, `"up"` or `"down"`. Its name goes, but a tab with one pane gives that pane the name. In another
  space its panes get new ids, and a space closes with its last tab. The answer is `{space, tab, pane}`, and without `to` a person is asked.
  The way back is `pane.move {to: "tab"}`, once for each pane), `pane.drag {over, leave?}` (for a tab bar, while a pane is dragged), `tab.drag {id, to?}` (for a tab bar, on mouse down:
  let go over a pane, the tab goes there. With `to`, when the pointer rests on that other tab: it comes to the front if `id` is still dragged),
  `tab.select {index | id}`, `tab.next`, `tab.prev`,
  `tab.settle {id?}`, `tab.unsettle {id?}` (index, next and prev
  skip settled tabs).
- New spaces and tabs are shown at once, unless the person moved to another
  space, tab, or pane while the launch started (use the returned ids rather than
  assuming focus). `focus: false` on `space.new` or
  `tab.new` keeps the shown space and the target space's selected tab (with no
  space shown, the new space is shown), for work the person looks at later;
  such tabs go last in their space, in the order made. On `pane.split` and `terminal.open` it leaves the
  keyboard where the person types. `focus` is a boolean.
- `env` on `space.new`, `tab.new`, `pane.split` and `terminal.open` gives the program variables:
  `{"PORT": "3000"}`. The values are texts. The core keeps them for when it starts the program again.
- Panes: `pane.split {direction: "right" | "down", pane?, argv? | mod?, props?, ratio?, focus?, env?}` (a new
  terminal, or a mod pane; `ratio` is the part that the split pane keeps, between 0 and 1: 0.7 gives the
  new one 30%), `pane.close {pane?, confirmed?, named?, plan?}`,
  `pane.move {pane?, to, place?, focus?}` (the pane goes elsewhere and its program runs on. `to` is `"tab"`, a new
  tab in its space; `"space"`, a new space; the id of a space, a new tab there; the id of a tab, beside its focused
  pane; or the id of a pane, beside that one, `place` `"right"` (default), `"left"`, `"up"` or `"down"`. Into a tab of another machine the program doesn't
  move: it runs on where it is, and is only seen there. `"tab"` gives it back a tab of its own on its machine.
  `"left"`, `"right"`, `"up"` or `"down"` is one step in its tab: past the pane on that side, into the row or
  column there, or out of its own; several steps reach every arrangement, and at the edge, in a zoomed tab or
  for a hidden pane nothing happens. In another space the pane gets a new id: take it from the answer, `{space, tab, pane}`. Without `to` a person is asked),
  `pane.next`, `pane.prev` (in turn, in the shown tab), `pane.last` (the pane focused before, also in another
  tab or space),
  `pane.zoom {pane?}`, `pane.focus {pane | terminal}` (both: a sub-agent `terminal.show` put there stays), `pane.go {direction}`,
  `pane.swap {pane?, direction | target}`, `pane.rename {pane?, name}` ("": unnamed
  again; `panes()[i].name` and `agents()[i].pane_name`, kept with its tab, so every
  window shows it; it stands for the title an agent sets, and the agent's own name comes before it), `pane.resize {direction, pane?, px? | share?}` (moves
  the nearest border along that axis by px, default 40, as a drag would; a keyboard
  resize mode is a mod that runs it on h/j/k/l; `share`, 0 to 1, instead gives the pane that much of
  the nearest split on that axis, also in a tab in the back, and answers `{share}`: what it has then),
  `pane.info {pane?}` (for scripts: `x`, `y`, `width`, `height` in the px of `pane.resize` within
  `tab_width` and `tab_height`, `columns`, `rows`, `share: {width, height}` of the splits around it, and
  the pane `left`, `right`, `up` and `down` of it, null at the edge. As split, also while one is zoomed).
  `pane.zoom` also makes the pane its tab's focused one (the tab isn't
  selected); on the zoomed pane it unzooms and focus stays. A tab with one
  pane doesn't zoom, and a zoom ends when its tab is back to one pane.
  `pane.go` prefers the most recently focused pane along the nearest edge in that
  direction; unvisited panes fall back to overlap, then top/left layout order.
  `pane.go` also reaches visible mods whose `mod.json` says `"focusable": true`, and
  starts from that mod while it holds the keyboard.
  The shipped keys with Shift and Alt move a pane by steps (`pane.move:left`); in a keys.json of before they
  swap it. `pane.swap {direction}` uses geometry only. Focus history lasts until the window closes.
  `pane.swap {target}` trades the places of `pane` (default: the focused one) and
  `target`, another pane of the same tab; give `direction` or `target`, not both.
  A swap moves panes, not focus: the focused pane stays focused in its new place.
  `pane.focus {terminal}` prefers the first visible layout terminal block showing that
  address, then its model pane. Clicking a terminal block focuses it too.
  While a layout terminal block is focused, implicit split/close/zoom/go/swap and
  `terminal.show` fail, as do `terminal.open`/`terminal.keep` with place right/down.
  They never act on the terminal's source pane. An explicit `pane` still targets that
  model pane; composition edits belong to the mod (edit its layout instead).
  Closing panes, tabs or spaces ends the terminals in them. Core ends dependent
  children and keeps children started with `--outlive-parent` running.
- Terminals: `terminal.open {argv?, folder?, place?, name?, ratio?, focus?, env?}` (`folder` sets the
  starting directory for tabs and right/down splits, with or without `argv`),
  `shell.run {line, place?, folder?, name?, width?, height?}` (a shell line of the person's own, in
  their shell with its aliases, on the shown space's machine, in the focused pane's folder, else the
  space's: `place` `"popup"` (default: over the tab, one at a time; its Keep button makes it a tab,
  closing it ends the program; `width`, `height` up to 1 are shares of the window, more are px),
  `"tab"`, `"right"`, `"down"` (these close when the line ends), or `"background"` (no terminal; only a
  failure shows, as one toast with the code and last lines; an hour at most, and it ends with the
  window, with all it started). `APOLLO_ACTIVE_WORKSPACE_ID`, `_TAB_ID`, `_PANE_ID`, `_TERMINAL_ID` and
  `_PANE_CWD` tell the line what was in front, with the ids that machine has),
  `terminal.kill {terminal, confirmed?, named?, plan?}` (ends the sub-agent tree, stopping at children with a
  pane or `apollo.space` label; core still applies parent-lifetime rules),
  `terminal.keep {terminal, place?}` (one in the background goes back to the space it came from), `terminal.park {terminal}`
  (a terminal of Apollo TUI, which has a `tui.` label or was started by one that has,
  can be shown in a pane; the app never pins or ends it, and labels it only with a name for its agent),
  `terminal.peek {terminal}` (peek over the tab, with keep-as-tab and close),
  `terminal.show {terminal?, pane?}`, `terminal.search` (screen and scrollback;
  find bar state stays with that terminal), `terminal.clear {terminal?}` (empties the screen and the history in the
  core, so in every window; the line being typed stays; a program that draws its own screen is left alone, and
  the answer is `{"cleared": false}`), `terminal.history {terminal?}` (all it has printed, in an editor on the
  terminal's own machine: `$VISUAL`, else `$EDITOR`, else the first of VS Code, Cursor, Zed, Sublime Text, Xcode, Neovim,
  Vim and Helix that is there, on another machine only those that run in a terminal. Those open in a new tab, and the
  file is removed when they close. The newest 8 MB; another machine needs `sh` for it), `terminal.select_all {terminal?}` (selects the whole
  screen and scrollback for copying; only the alternate screen in vim and similar apps;
  Cmd+A on macOS, no default on Linux/Windows), `terminal.copy`, `terminal.paste` (copied
  files, such as Finder's or a clipboard manager's image, as if dropped; an image
  alone as `terminal.paste_image` pastes it), `terminal.paste_image` (Ctrl+V: an
  image, into a terminal on another machine: copied there, its path pasted; on
  Windows, clipboard text is pasted; otherwise Ctrl+V goes to the program, which
  reads the clipboard itself). TIFF and BMP clipboard
  images are converted to PNG before sending,
  `terminal.send_key {keys, terminal?}` (one key in keys.json syntax, defaulting to
  the focused terminal; requires an attached view and uses the terminal's current
  keyboard mode and typing connection; while apollo-core restarts it is kept as typing is),
  `terminal.start_again {terminal?, folder?}` (a terminal that waits for its folder starts
  in this one, with its conversation; a person without `folder` is asked for it),
  `terminal.right_click {to: "program" | "menu", terminal?}` (where right-clicks go
  when the program takes the mouse; kept as its label `apollo.right-click=program`;
  Shift+right-click is always Apollo's menu),
  `terminal.scroll {lines | pages | to: "top" | "bottom", terminal?}` (moves Apollo's view of the
  history, not the program: negative lines or pages go up, toward history; pages may be
  fractional, one page is the terminal's rows; on the alternate screen, such as vim or less,
  there is no history, so nothing moves),
  `terminal.select {terminal?, at?: {row, col} | "cursor", to?: {row, col}, mode?: "cell" | "word" | "line"}`
  replaces the selection, starting at the program's cursor by default.
  With `to`, the view follows the exact moving end. Line mode with `to` covers whole screen
  rows, including blank and soft-wrapped rows. Without `to`, word and line still act like
  double and triple click.
  `terminal.adjust_selection {terminal?, direction}` (left, right, up, down, page_up, page_down,
  home, end, line_start, line_end; moves the selection's end and follows it in the view;
  fails with no selection), `terminal.clear_selection {terminal?}`.
  These default to the focused terminal, like scroll, and add no default keys or copy mode.
  `terminal.copy` copies the focused terminal's selection. `terminals()` and `focused()` expose
  `selection: {start: {row, col}, end: {row, col}} | null` when the selection changes.
  Start at the cursor with `terminal.select`; use `selection.end` as a copy-mode cursor.
  Cells are zero-based; rows count from the oldest retained history through the active screen,
  so output doesn't move an existing position unless history is pruned or reflowed.
  Selection endpoints are inclusive: start is the anchor, end is the moving end, even when reversed.
  Selection is null when absent or when no terminal view is attached.
  `agent.rename {terminal?, name, kind?}` names an agent, sub-agents too ("": its own title again).
  A name is one line of at most 1024 bytes, no pane id such as `w1:p2` and no address such as `t7`. It means one agent on its
  machine: a name another one has fails with `Agent name already in use`. When two get the same name
  anyway, the older terminal keeps it and the next one gets `name 2`. apollo-core keeps the names in
  the document `apollo.names`, so they are there after a restart, in every window and in Apollo TUI.
  A name belongs to that kind of agent: with none running in the terminal, or another kind, it isn't
  shown and others can take it, and it is back when its agent runs there again. It answers once
  core has saved it. With `kind`, it fails when another kind runs there now, or the name left there is another kind's. Read what someone gave as `agent_name`
  on `agents()`, `panes()`, `terminals()` and a space's tabs. It never changes a pane's or tab's
  name, nor the address or `apc run --name` agents talk to it by.
  Every command with `terminal` takes the name of an agent too: `terminal.peek {terminal: "Fix login"}`.
  **What to call things:** show `names` of `agents()`, `panes()` and `terminals()`, `title` of a tab and `name` of a
  space. apollo-core works them out, so Apollo, Apollo TUI, `apc ls` and messages between agents say the same.
  `names.agent` is the whole name: the one someone gave (to the agent, else its pane, else its tab when it is alone
  there) or the one of `apc run --name`, alone; else the space and the title of its session (`Shop · Fix the login`),
  and before it has one its folder and its pane's number (`Shop · api #2`). `names.short` is without the space, for
  where that is on the screen already. A tab is called after its first agent (without one, after its first terminal), and an unnamed space after the
  checkout of its first terminal. Don't make names from `title`, `name` or `program` yourself.
  What looks like an address (`t7`, `box/t7`) is only ever one. `box/Fix login` is only the one on `box`. A name without a machine that
  agents on two machines have fails, and the error lists their addresses.
  `agent.interrupt {terminal?}` presses its stop key. Both default to the agent that is shown.
  `agent.sort {by: "space" | "priority"}` orders the agent lists.
  `sidebar.group {by?: "space" | "machine"}` changes what the sidebar's boxes are (without `by`: the other one; the
  key is `ctrl-shift-g`, `cmd-shift-g` on macOS). Only the sidebar changes. Mods read it as `shared("sidebar.group")`.
  `terminal.pin {terminal, pinned}` (pins an agent to the top of the agent lists;
  kept on the terminal as `apollo.pinned`, so every Apollo client shows it, and
  gone when the terminal ends; read it as `agents()` `pinned`; the lists show a sub-agent
  without a pane with its starter, pinned or not). Copy, paste, paste-image and implicit
  right-click targeting follow keyboard focus, including peek and floating terminals;
  with no terminal holding keyboard focus, they use the focused pane or block.
  Dragging a text selection past the terminal's top or bottom scrolls while held;
  releasing stops it. Programs that track the mouse still get their mouse events
  (hold Shift to select text instead). A drag stays with the terminal where it
  started, including its release outside the pane; other panes don't receive it.
  Shift+click with a selection moves its end to the clicked cell, keeping its start.
  Terminals display Kitty graphics, including Unicode placeholder images used by
  programs such as yazi; partial images and scrolling follow the placeholder cells.
  A core started inside tmux or screen has `TMUX`, `TMUX_PANE` or `STY`, and with those
  programs such as Claude Code hide their images. Terminals the app opens start without them.
- Commands on events (`apollo-plugin.toml`): `hooks.list` answers every one, of mods and of plugins, with `runs` false when
  another client's newer copy runs instead. `hooks.runs {id?, limit?}` answers what they did in this session: `state`
  (running, done, failed, lost, refused, too_long), `exit_code`, `stdout` and `stderr`.
- Agents: `agent.next`, `agent.prev`, `agent.select {index}`, `agent.focus {terminal}`, `agent.alert` (the agent
  that alerted last and still waits). They go to
  sub-agents and agents in the background too: one without a pane opens over the tab.
  `agent.background {terminal?}` takes an agent's pane away (default: the one shown), and it runs on in the background. `pane.close` and `tab.close` without a target
  close only that view, and so does the person going to a tab, a space or a pane; the sub-agent runs on.
  For a second after that view went because its terminal ended, they do nothing, so that the agent behind it stays.
- Layout: `layout.switch {name?}`, `layout.toggle {id}`, `layout.show {id}`, `layout.hide {id}`,
  `layout.resize {id, px | weight}`, `layout.select {stack, child}`, `layout.set {layout}`
  (personal tree edits; on shipped layouts only click/look fields change),
  `layout.reset {name?}` (reset a shipped layout and its clicks),
  `layout.clone {name, as?}` (duplicate, then switch; default `<name>-copy`).
- `app.notify {title, body?, level?}` shows a message, in Apollo or through the system as Settings > Alerts says:
  `apollo-app do app.notify --title "Build done" --level success`. level: `info` (default), `success`, `warning`, `error`.
- App: `mod.clone {name, as?}` (duplicate; default `<name>-copy`), `mod.open {name}` (again: closes it), `overlay.close {id?}`, `app.help` (again: closes it), `app.palette` (again: closes it), `app.settings {section?}` (open or raise the movable Settings window and optionally select a section)
  (sections: `look`, `machines`, `agents`, `alerts`, `updates`, and `keyboard` on macOS; Machines lists, updates, renames and removes ssh machines; settings edit the same files you do).
  `app.test_notification` sends a test system notification.
  `app.check_updates` checks for newer Apollo and apollo-core releases on demand,
  even with automatic checks off. Only a successful check reports Up to date;
  a failed check clears the checked time and can be retried.
  `app.download_update` and `app.update` only open Apollo's GitHub Releases page.
  Neither command downloads, installs or restarts the app.
  `app.update_core` (a newer apollo-core of this generation, terminals kept;
  never one a package manager owns; the notice that another machine's is too old runs `machine.update` there when clicked), `app.welcome`, `app.whats_new`, `app.reset`,
  `app.theme {name}`, `app.zoom_in`, `app.zoom_out`, `app.zoom_reset`,
  `app.restart` (save layout documents and relaunch Apollo; terminals keep running).
  Add a machine lists SSH hosts by default. With `APOLLO_HERD=1`, Machines
  is called Your herd and Add a machine opens there. Sign in to start a herd (when
  `cloud_url` is set in apollo-core's config), paste an invite (`apollo-invite/1:…`) to join one, or create a one-time QR and join command for another
  device. Closing an open invite cancels its code. The Over SSH tab lists all
  named ssh-config hosts in a scrollable list. Add sets the machine up in the dialog:
  if apollo-core is missing or too old there, the person is asked before it is put in their home
  folder there; a password, key passphrase, code or new host's fingerprint is asked for when SSH
  wants it. An answer goes only to ssh, never on a command line. A question Apollo doesn't know
  opens the terminal it is in. An install goes on when the dialog closes, and the machine shows in
  the sidebar when it is done. On Windows (without WSL) apollo-core can't ask, so the dialog says
  what to do instead.
  If a Linux server reports that programs stop at logout, its
  added card warns that agents stop when you disconnect and offers the administrator's
  `sudo loginctl enable-linger -- <user>` command with Copy. A warning mark in
  Settings > Machines and the sidebar opens that card; it clears automatically
  after the administrator enables lingering.
  A machine that needs a login shows Sign in in Settings > Machines, its sidebar group,
  the welcome screen and the failed New space toast; it opens the same dialog
  (`openOverlay({ mod: "machine-add", kind: "dialog", width: 620, modal: true, props: { login: name } })`).
  A machine is called after its host. Rename in Settings > Machines opens the same dialog with
  `props: { rename: name, target }`; the name is typed and shown as above. Its spaces stay where they are, and addresses start with the new name (`devbox/t7`). If a remote machine was rebuilt
  or replaced and a different core answers there, its sidebar offers Connect:
  explicitly forget the old identity and pair again with the same name and target.
  Other unreachable machines don't offer this.
  Your herd keeps the section id "machines". It shows herd status,
  machines, and outbound-only members under Other devices. Those devices stay
  out of the sidebar and machine pickers. When an SSH entry shadows a herd
  member, Switch to herd removes only the SSH entry.
- Window: `window.minimize`, `window.maximize` (or back), `window.close`.
- macOS: `app.quit`, `app.hide`, `app.hide_others`, `app.show_all`.

When the user runs a command without a required name (a key, a click), Apollo
asks them. **You never get a dialog**: pass every required argument, or the
command says what's missing.

From a shell:

```sh
apollo-app do tab.new --name "fix login" --argv '["claude"]' --task "look at the login bug"
apollo-app do pane.split:right
apollo-app ls          # spaces, their tabs and terminals, with `names` and `agent_name` (sub-agents under their parent, in `started`)
apollo-app status      # what's on screen: layout, focus, overlays, zoom, errors from files and mods; `terminals`, each with `agent_name`
                       # --space <id or name>: only that one; --mine: the one your terminal is in; --table: to read
apollo-app commands    # every command and its arguments; --schema: JSON Schema of them and of every answer
```

`apollo-app integration install <agent>` installs the hook that brings an agent back in its
conversation; `uninstall <agent>` removes it, `status` says which are installed and current, and
`update` replaces the outdated ones. `--machine <name>` does it on another machine. The agents:
`pi`, `omp`, `claude`, `codex`, `copilot`, `devin`, `droid`, `kimi`, `opencode`, `kilo`, `hermes`,
`qodercli`, `qwen`, `cursor`, `mastracode`, `antigravity-cli`, `grok`, `letta`. It changes the settings
of the agent, so ask the person first. What else is in them stays as it is.

`apollo-app report` prints what a report about a bug needs: versions, the system, whether the
settings are all right, and counts. It has no names, paths or texts, and works without a window or a core.

`apollo-app completion zsh|bash|fish|powershell` prints a script that completes these with Tab, the
commands and their arguments too. The person loads it in the shell's own start file; `apollo-app completion` says how.

`apollo-app do` prints what the command made (`{ "space", "tab",
"terminal" }`, `{ "pane", "terminal" }`) or `{ "error": "..." }` and exits 1.

## The person: `settings.json`

What's about the user, never a look:

```json
{ "zoom": 1, "sounds": { "enabled": true } }
```

- `layouts` holds choices made in Settings > Look, under
  `layouts.<layout name>.<option key>`. A chosen value is saved even if it
  equals the declared default. Unknown keys and outdated values stay in
  the file. Missing or invalid choices use the layout’s declared defaults.
  Updating, resetting or re-syncing the layout keeps these settings.
- `zoom` scales the whole app: terminals, mods, the layout's px sizes
  (0.5 to 3; the zoom keys change it). Write sizes as designed at zoom 1.
- `sounds`: `{ "enabled": true, "done": "<file>", "blocked": "<file>" }`.
  When an agent needs the person, or finishes while they aren't looking at
  it, Apollo plays a sound and (unless they're looking) posts a notification
  that goes there when clicked. `done` / `blocked` replace the bundled MP3s
  (path absolute or relative to `~/.config/apollo-app`). Changes apply live,
  including the Play buttons in Settings > Alerts. `"off_for": ["codex"]` turns the
  sounds off for these kinds of agents, by their keys in `programs.json`; their
  notifications still show.
- `notifications`: `"in_app"` (default) shows app and agent notifications as
  toasts. `"system"` sends them to the OS. Change this live in Settings > Alerts.
  `"off"`, only in the file, shows none when an agent needs the person or finishes;
  the sounds still play, the agent lists still show it, and what the app and
  mods themselves have to say (an error, a saved file) still shows as a toast.
- `start_folder`: where a new space, tab or split starts when nobody named a folder,
  such as `"~/code"`, or `"~"` for the home. Without it, that is where the focused
  terminal is. On another machine `~` is the home there. If the folder isn't there,
  the terminal starts in the home. A `folder` in a command always wins.
- `history_mb`: how much history a terminal keeps, in whole MB from 0 to 1024, in
  apollo-core and in this window. It counts for terminals that start after the
  change. Without it, core keeps what its own `history_mb` says (5 MB) and the
  window up to 10,000 lines. Each terminal can take that much memory.
- `core`: the apollo-core binary to use, when it isn't where Apollo looks
  (PATH, the login shell's PATH, `~/.local/bin`, Homebrew, mise, Nix,
  cargo; on Windows `%LOCALAPPDATA%\Programs\apollo-core`). Read at start. Any other
  program called `apc` is skipped.
- `wsl`: Windows only. Choose the distro for **This computer** in Settings → Machines,
  then let the person choose Restart (`app.restart`) to apply it. The app and
  `appHome()` stay on Windows.
  Setup can install `apc` in the distro or continue without WSL. Apollo keeps the
  distro running after the window closes and releases it when you switch environments.
- `worktrees`: `{ "directory": "~/Developer/worktrees" }` sets where `worktree.new`
  and its dialog create checkouts: `<directory>/<repo>/<branch>` (branch
  slashes become dashes). Default: `~/.apollo/worktrees`. Use an absolute path or
  `~` / `~/...`; Windows paths work too. The setting lives in this app's
  settings.json; the path and `~` refer to the space's machine, including remote
  spaces. Read for each new one; existing checkouts are not moved, and
  Open / Remove worktree still use Git's checkout list. No mod clones needed.
  The app does not read Apollo TUI's config.toml; set its `[worktrees] directory`
  to the same place if both should create checkouts together.
- `terminal_line_height` (default 1, 0.8..2), `terminal_cell_width`
  (default 1, 0.8..2) and `terminal_scroll_speed` (default 1, 0.1..5):
  terminal row height, column width and wheel/trackpad speed, used where the
  layout leaves them unset.
- `font`, `font_size`, `font_weight`, `font_weight_bold`, `ui_font`: used where
  the layout doesn't set its own. Apollo (main) leaves these unset. Bigger panels: `zoom`.
- `ui_text_normal`, `ui_text_small`, `ui_text_big` (default 1): the size
  of the panels' labels, names and titles, used where the layout leaves them unset.
- `font_ligatures`: programming ligatures are off by default; set `true` to
  enable them in terminal fonts such as JetBrains Mono and Fira Code. The cursor
  and background changes (including selections) break ligatures so individual cells stay clear.
- `terminal_rtl` reorders right-to-left text in terminal panes. Off by default.
  Programs that already reorder RTL text, such as terminal Emacs, will show it
  reversed. RTL columns separated by spaces can swap, and some Arabic letters
  may stay disconnected.
- `theme`: a theme name or `{light, dark}`; used where the layout sets none.
  The theme picker overrides any layout and stays on that layout.
- `colors`: theme color overrides (`{"accent":"#ff8800"}`), with the same
  precedence as fonts.
- `appearance`: `"light"` or `"dark"` always; absent, the system's. A layout
  with a light and a dark theme shows the matching one.
- `log`: what `app.log` gets. `"error"`: something failed, and the person lost something or may
  have to act. `"info"` (default) adds rare events: the start and the end, apollo-core and
  machines that come and go, updates, a mod that fails. `"debug"` adds what helps to find a fault.
  It counts as soon as the file is saved. `APOLLO_APP_LOG=debug` sets it for one start.
  What fails again and again is one line until it works again. At no level does the log have
  what is typed or printed, prompts, arguments, the clipboard, contents of files, keys,
  or what a server, ssh, an agent or a mod says, such as the title of a session; only the names that people
  gave agents, panes and spaces, and those of machines and mods.
- `updates`: In release builds, `"auto"` (default) and `"notify"` both check
  hourly and only notify you. `"off"` checks only on Check now or
  `app.check_updates`. Download opens Apollo's GitHub Releases page;
  Apollo never downloads or installs itself. Update apollo-core separately
  in Settings → Updates; its updater keeps terminals running.
  A nonempty `APOLLO_APP_NO_UPDATE` value other than `0` or `false` overrides
  the setting and disables in-app checks and updates, including manual ones.
  On macOS, Finder and Dock launches don't inherit shell environment variables.
  Set `"updates": "off"` in `settings.json` to disable background checks there.
  Package-managed cores stay with their package manager; Settings shows available releases.
  A core update error can be dismissed with its × or `overlay.close {id:"core-update-error"}`
  until the error changes or the update recovers.
  Settings → Updates keeps app and core actions together;
  GitHub Releases, `app.whats_new` and the menu's What's New open the Releases page, which
  lists what each release changed. After an update a quiet Updated pill lasts for that launch;
  `update-notes.json` records the last version that ran. `updates().notes` is always empty
  and `presentUpdateNotes` does nothing: both stay for older mods.
  macOS releases are for Apple silicon; there is none for Intel Macs.
  Keep signed macOS bundles unchanged: don't edit their Info.plist or
  re-sign them. On launch, an installed macOS bundle creates or repairs its
  own `~/.local/bin/apollo-app` symlink, leaving personal files and other
  apps' links alone. Disk-image and translocated launches don't create it.
  Finder launches load the login shell's PATH, with the usual install
  folders as a fallback.
- `option_as_alt`: macOS only, `"auto"` (default), `"on"`, `"off"`, `"left"`, or `"right"`.
  Available in Settings → Keyboard.
  `"auto"` sends Option as Alt on US, US International, ABC and ABC-India;
  other layouts keep native Option text and dead keys. `"on"` enables terminal
  Alt shortcuts (including Option+E without composition); `"off"` keeps native
  Option input on every layout. `"left"` / `"right"` makes only that Option
  key act as Alt; the other types characters. Changes apply immediately, including layout
  switches. Linux and Windows are unchanged.
- `minimum_contrast`: terminal text contrast ratio, `1` (default) leaves
  program colors unchanged. `1.6` corrects only text that is
  hard to read; any number from `1` to `21` works. Text below that ratio is
  replaced with near-white or near-black, whichever contrasts more with its
  background; this is a threshold, not a guaranteed resulting ratio.
  Box/block, Powerline and sprite glyph colors are never adjusted.
  Changes apply immediately, including text already on screen.
- `clipboard_write`: `false` blocks terminal programs from writing the local
  clipboard (default `true`, including terminals without a pane and those of other machines).
  OSC 52 accepts base64 UTF-8 text up to 1 MiB: `c` writes the system clipboard,
  `p` writes Linux primary selection. `s` is ignored; cut buffers `0`–`7`
  are treated as the system clipboard.
  Clipboard reads (`?`) are never allowed.
- `restore_agents`: bring agents back in their conversations after a reboot or
  core crash (default `true`). It means all of them, but for those that Apollo TUI started.
- `hidden_agents`: agents the + menu leaves out, by key (`["codex", "gemini"]`; Settings →
  Agents). Anything else installed is listed, so a new agent shows by itself. Agents that are
  running, and other ways to start one, are unaffected.
- `copy_on_select`: copy a mouse selection to the clipboard on release (default
  `true`). Set `false` to leave the clipboard untouched while keeping the selection
  visible; `terminal.copy` (Cmd+C/Ctrl+Shift+C) still copies it. Where Linux
  supports PRIMARY, terminal selections set it independently of this setting
  and middle-click pastes it. On Wayland without PRIMARY support, middle-click
  pastes clipboard text. Middle-click pastes the clipboard on Windows and does
  nothing on macOS. Programs that capture the mouse still receive middle-clicks.
  Hold Shift while dragging in programs that capture the mouse.
- `pane_scrollbars`: `false` hides the scroll position thumb at a terminal
  pane's right edge (default `true`). It shows only when the pane has
  scrollback — never on the alternate screen (editors, pagers) — and
  drags to move through it.

## Programs: `programs.json`

Every pane, agent and terminal carries `program`: its name, icon and tile,
from one table, so every mod shows the same, and the app's own toasts
("Kiro finished") use the same names. An agent's own report wins;
else the program the terminal runs (an interpreter shows what it runs:
`node .../vite` is Vite, `npx vitest` is Vitest); shells are `shell`,
anything unlisted is `program` with a color of its own. The built-in table
has 131 programs (agents, editors, runtimes, tools, databases, infra);
`programs.json` here adds to it or changes entries field by field:

```json
{ "programs": {
    "lazygit": { "name": "Git", "tile": "#f05032" },
    "mytool": { "name": "My Tool", "icon": "my-icons/mytool.svg", "tint": true,
                "tile": "#334155", "color": "#ffffff", "match": ["mytool-dev"] } },
  "shells": ["xonsh"], "interpreters": ["pipx"] }
```

- `icon`: a path in the home folder. `tint: true` for a one-color glyph
  (drawn in `color` on a tile, or the text color), false for a picture.
- `match`: other process names (or agents' `app` names) for the entry.
- `install`: the vendor's command that installs it, `{ "unix": "…", "windows": "…" }` (PowerShell).
  Settings → Agents shows the one for this computer, and **Install** runs it in a new tab.
- `run`: how to start it (`["agent"]` for Cursor), for agents people start
  from a menu: `knownAgents()` lists the entries with one, and whether this
  machine (or another) has them installed. For example, override
  `"claude": { "run": ["my-claude"] }` or add
  `"claude-alt": { "name": "Claude (alt)", "icon": "icons/claude.svg", "run": ["my-claude-alt"], "match": ["my-claude-alt"] }`
  inside `programs`. While an entry with `run` is the program in front of a
  pane (by its own process name: the entry's key or `match` names), or an agent
  that Apollo knows (also started through `node`, `bun` or `python`), the agents list keeps it as `idle` until it
  reports a status: the core resets a status whenever the terminal's own shell
  is in front. Use programs or shell functions, not aliases (the launcher
  does not expand them). On macOS both checks and the menu launcher load login
  profiles. The launcher leaves an interactive login shell when the agent exits.
  Codex starts as `codex --no-daemon`: a shared Codex daemon would make later
  sessions use the first terminal's identity and stop with it.
  An explicit key still wins over another entry's `match`, so a personal
  `"python3": { "name": "…" }` keeps its name; only the generic `agent`
  fallback yields to a `match` (Cursor's process is `agent`).
  On remote Unix machines, both the installed-agent check and launcher load
  that user's login/interactive shell for sh, bash, zsh, dash, ksh and fish, so
  its PATH includes shell-configured tools. Other shells keep the sh launcher.
  Local Linux launches keep interactive non-login shells. Local and remote checks
  include functions in bash and zsh; fish checks find executables only. Installation
  checks are cached for up to a minute; changing the commands checks again.
  Invalid JSON is reported in `programs.error` (a valid file has no error).
- It follows what runs in the terminal now (lazygit, nvim), else what it
  started with.

## Mods: `mods/<name>/`

```
~/.config/apollo-app/mods/<name>/
  main.js       the mod's view, if it has one
  link.js       the terminal link handler, if it has one
  mod.json      where it first appears: { "place": "right" | "left" | "top" | "bottom" | "none", "size": 320 }
  *.js, *.svg   more modules ("./ui.js"), its own icons
  apollo-plugin.toml   commands that run when something happens, also with no window open
```

- `"focusable": true` in `mod.json` lets `pane.go` give a shown copy the keyboard.
  It gets `"focus"` from `nextCommand()`: focus your own handle then
  (`this.handle.focus()`) and handle keys with `on_key_down`. The copy gets `"focus"`
  again after a popup over it closes. Leave with `run("pane.go", {direction})`.
  Without this opt-in, navigation and clicks stay unchanged.

- A local Git project can share views in `.apollo/mods/<name>/main.js` in its
  main checkout. All its worktrees use that copy. Git submodules do not
  offer project mods. Apollo asks before copying
  them into app-home `mods/.projects/` and again when the files change.
  Edit the project source and leave the installed copies and
  `project-mods.json` to Apollo. No links, link handlers, layouts or settings.
  The focused terminal determines which project entries appear in the
  palette. Unless an entry opens the view, Apollo adds “Open <name>”.
  Floating views hide outside the project
  and return with their state. Saved tabs reopen like other mod tabs.
  Apollo drops notifications from project mods while you’re in another project.
  Project mods open as windows by default. The fallback entry becomes
  “Close <name>” while the window is open. Explicit popups and dialogs close on an outside click.
- `"palette"` in `mod.json` adds entries each time the command palette opens.
  For example, `"palette": [{ "title": "TUI sessions", "command": "mod.open", "args": { "name": "tui-sessions" }, "words": "agents" }]`.
  Use an app command with its required arguments in `args`, or this mod's own
  `<mod>.<command>` with no arguments. A mod command needs a shown copy listening
  with `nextCommand()`. Use `mod.open {name}` to open a mod as an overlay, or
  `tab.new {mod, props}` to open one with props (`panes()` gives a mod pane's
  `mod` and `props`, to find it again). `group` defaults to "Mod"
  ("Recent" is reserved). `words` is an optional string of search terms.
  Malformed entries and duplicate command and argument pairs are skipped.

- The first time Apollo sees a folder, it docks one copy per `mod.json` into
  the shown layout (`"none"`: only where a layout or another mod puts it).
  After that, the layouts decide. Saving any file reloads every copy in place
  (not files the app writes: `jsconfig.json`, `.d.ts`, hidden ones,
  `node_modules`). The old build's tasks and timers stop: a loop ends at its
  next `cx` use. A broken save keeps the old version running and shows in
  `apollo-app status`; its top-level code has already run, so keep side effects
  on `globalThis` out of the module's top level.
- A copy starts the first time it shows, then stays alive while its block is in
  the layout, shown or not (a hidden column, the other child of a stack, a pane
  in another tab or behind a zoom): switching back finds it as it was. Its
  timers keep running while hidden, so poll gently. Another layout starts its
  mods fresh (pane mods belong to their tab and stay); a block removed or given
  another mod or props starts over. `<mod>.<command>` reaches shown copies only.
- Images and SVGs are referenced from `~/.config/apollo-app`:
  `image("mods/<name>/logo.svg")` (full color), `svg("mods/<name>/icon.svg")`
  (tinted with the text color). Saving an asset under `mods/` updates every
  mod showing it, including images that were missing or invalid on first load.
- Read the default layout's `sheet-side`, `sheet-tabs` and `sheet-pane`
  as examples of sidebar, tab and pane header mods.
  The shipped `spaces`, `agents`, `tabs`, `pane`, `workspace-chrome`,
  and `workspace-status` are available for personal layouts. Other examples
  include `menu`, `prompt`, `confirm`, `help`, `toast`, Terminals'
  `picker`, `peek`, and `worktree` (git worktrees as spaces: the space menu's and the + menu's New worktree,
  Open worktree (the repo's checkouts, filtered; one already shown is gone
  to) and Remove worktree open it as a dialog with props `{space, folder?,
  action: "new" | "open" | "remove"}` (the repo: folder, else where the
  space's first terminal is), or with `{branch, tab?, argv?}` to make one at once with
  that first tab; checkouts go to
  `<worktrees.directory>/<repo>/<branch>` on the space's machine (default
  `~/.apollo/worktrees`; see settings.json above); it shows what the `worktree.*` commands do; the
  default sidebar nests worktree spaces under their repo's and shows each
  space's repo, branch, ahead/behind and uncommitted changes). Shipped mods
  are Apollo's; duplicate with `mod.clone` before editing.

Go to (`picker`) finds tabs by space, tab, program, pane, terminal and sub-agent names or titles. Words can match in any order.
Found by an agent the tab doesn't open on (another split, a sub-agent), it goes on to that one; a tab is listed again for each of them.
Agents of one name are listed with their address. Ctrl+D closes a tab from the tab's own row.

### Commands on events: `apollo-plugin.toml`

A mod's JavaScript runs only while the window is open. A command in `apollo-plugin.toml` also runs without one:

```toml
[[startup]]
command = ["./begin.sh"]

[[events]]
on = "pane.agent_status_changed"
platforms = ["macos", "linux"]
command = ["sh", "-c", "echo $APOLLO_PANE_ID >> $APOLLO_PLUGIN_STATE_DIR/log"]
```

- It is the format of plugins of Apollo TUI, and all of it is on the page
  [Hooks](https://github.com/apollo-dev-tools/apollo-core/wiki/Hooks): the events, the variables and when each runs. `startup` runs
  once when a session of the core begins, not with every window. A folder with nothing but this file is fine.
- A command starts in the folder of the mod, without a shell. `APOLLO_PLUGIN_EVENT_JSON` has the event, and
  `APOLLO_WORKSPACE_ID`, `APOLLO_TAB_ID` and `APOLLO_PANE_ID` say where. `APOLLO_PLUGIN_CONFIG_DIR` is
  `data/<name>`, as for the mod's own storage, and `APOLLO_PLUGIN_STATE_DIR` is `data/<name>/state`.
- They run on this computer, for what happens on its core. A script in the core's terminal `apollo-hooks` runs them; no
  window shows it. It goes when the last mod or plugin with such commands goes.
- Save the file and it counts. `apollo-app status` says what is wrong with it, `apollo-app do hooks.list` lists
  every command, and `apollo-app do hooks.runs` says what each did: how it ended and what it wrote.

### Terminal link handlers

In `mod.json`, declare what the mod can open:

```json
{"place":"none","link_handlers":[{"kind":"file","pattern":"(?i)\\.png$"}]}
```

Apollo offers the same URLs and paths it detects for native clicks, including
recognized paths that are missing or remote. Rules use Rust regex search.
File rules match decoded `file:` paths, and URL rules match the full URI.
Each mod gets the link kind from its first matching rule. Plain paths use the
native diagnostic suffix fallback.
The first time a mod has link rules on a personal layout, Apollo adds it to
that layout. Edit `link_handlers` to reorder or remove it.

Export `handleLink(click)` from `link.js` (it can be async). It receives
`{link, source}` and can import the usual functions from `"apollo"`. The source
names the clicked terminal and its machine, cwd, pane, tab and space.
`link.raw` keeps the original text or the OSC 8 destination. `link.path` is
null for remote, unresolved or non-UTF-8 paths. Plain paths can carry a
`:line` or `:line:column` suffix, exposed as optional 1-based `link.line` and
`link.column`. Line ranges (`:5-12`, `#L5-L12`, `#L5-12`) and anchors (`#L5`)
set `link.line` to the first line. A column needs a valid line. Apollo keeps a
verified literal filename intact and can report coordinates even when
`link.path` is null.
File URIs have no coordinates. Apollo can verify their local paths when the
host is empty or `localhost`. With WSL active, verified guest files give the
handler a Linux path, even if Windows opens the file. A link handler starts
without opening a view and shares `localStorage` with views of the same mod
with null props.
Return `"handled"` when done or `"pass"` to try the next matching mod.
If all pass, a local terminal uses the usual opener target. A matched file
from a remote terminal has no opener target. A handler has 30 seconds to
answer. A load or handler error stops the click, shows a toast and appears in
`apollo-app status`.

### Check before you finish

```sh
apollo-app check ~/.config/apollo-app/mods/<name>
```

Loads and renders the mod's view if it has one. It validates link rules and `apollo-plugin.toml`.
For mods with link rules and standalone link mods, it verifies that `link.js`
exports `handleLink` without running the module or its imports. It exits
nonzero with the exact error. Run it after every change.

`init()` runs for real during a check. Import `checking` from `"apollo"` and
use `if (checking()) return;` before starting helpers or writing files.
`checking()` is true throughout a check and false in a live window.
`exec`, `apc` and `writeTextFile` still run during checks and warn when called.

### A mod

```js
import { View, div } from "gpui-kit";
import { v_flex, h_flex } from "gpui-base";
import { exec, spaces, theme, run } from "apollo";

export default class Branches extends View {
  init(_props, cx) {
    this.branch = {};
    cx.timer.every(3000, (cx) => this.refresh(cx));
    this.refresh(cx);
  }

  refresh(cx) {
    cx.spawn(async (cx) => {
      for (const p of spaces()) {
        // on: a space on another machine runs git there.
        const r = await exec("git", ["branch", "--show-current"], { cwd: p.folder, on: p.machine });
        this.branch[p.id] = r.stdout.trim();
      }
      cx.notify();
    });
  }

  render(cx) {
    const t = theme();
    return v_flex().size_full().bg(t.surface).p(10).gap(4).text_size(13).children(
      spaces().map((p) =>
        h_flex().id(`b-${p.id}`).gap(8).hover((s) => s.bg(t.raised))
          .on_click(() => run("space.select", { id: p.id }))
          .child(div().text_color(p.active ? t.foreground : t.muted).child(p.name))
          .child(div().text_color(t.dim).child(this.branch[p.id] ?? ""))));
  }
}
```

Rules:
- `main.js` default-exports a class extending `View`. `init(props, cx)` runs
  once; `render(cx)` describes the UI and runs again after `cx.notify()` and
  whenever Apollo's live data changes (spaces, agents, terminals, focus,
  theme, shared state). Don't poll those.
- Module code runs once per source version and is shared by copies, even after all
  copies close. Keep instance state and host calls in constructor/init, not module
  scope. Each copy gets its own instance and tasks. Views with the same mod
  and props share live `localStorage` values.
- **Never keep a `cx` and use it later.** Every callback gets its own:
  `on_click((event, cx) => …)`, `cx.spawn(async (cx) => …)`,
  `cx.timer.every(ms, (cx) => …)`.
- No `setTimeout`/`setInterval` (use `cx.timer`), no top-level `await` (use
  `cx.spawn` in `init`). Anything slow goes through `exec` or `fetch`.
- Size: put `.id("root").on_size_change((size, cx) => { this.size = size; cx.notify(); })`
  on the root `div()`, `h_flex()` or `v_flex()`. It reports `{width, height}`
  in logical pixels after the first layout and whenever the size changes,
  even with the pointer elsewhere. It does not change `props()`.
- Cleanup: an optional `async close(cx)` on the exported `View` gets one final
  call when its pane, tab, layout-owned slot or overlay goes, and on app quit.
  It is not called for a hidden copy or an inactive tab. Start cleanup inside
  `close()`; don't await work started earlier. Await cleanup directly,
  for example `async close(cx) { await exec("apc", ["kill", this.browser]); }`.
  Closing stays responsive: cleanup has at most 250 ms (shared across copies
  on quit), then unfinished tasks are cancelled. On quit, use `exec(...)` and
  `run("terminal.kill", { terminal: address })`: those go out before the event
  loop stops; other commands may not run. An `exec` already started keeps
  running; don't start new long-lived work in `close`. This is best-effort,
  not a guarantee after a crash or forced termination.
- Use `theme()` colors so the mod follows the user's theme.
- **Animate natively, never with a timer.** Every redraw of a mod redraws
  the whole window, so `cx.timer.every(90, () => cx.notify())` for a
  spinner costs real battery. Use `.frames(["⠋", "⠙", …], 90)` (shows
  each string in turn as the element's text), `svg(arc).spin(900)` (turns
  an icon once every 900 ms: a ring spinner, e.g.
  `mods/workspace-chrome/spinner.svg`), or `.loop("opacity", { from:
  0.4, to: 1, period: 1200 })` (also width, height, left, top), and
  `.transition(...)` for changes. These animations run without your script
  and stop when hidden. An SVG spin or an opacity loop on a plain SVG can
  reuse the window's rendered scene. Other loops and active transitions can
  rebuild the native view every frame, so keep those animated views small.
  Timers are for data (a clock, a fetch), and only as often
  as what they show changes. Mod timers keep running while the window is
  hidden. To pause a stream or poll, check `window()?.visible` in the timer
  and stop when it turns false. Read it in `render` and restart when true.
  `window()` is null when there is no window (`apollo-app check`), so use `?.`.
  See `apollo.d.ts` for what each platform reports.

### UI

Chained builders with GPUI's snake_case names: `div()`, `h_flex()`,
`v_flex()`; `.size_full()`, `.flex_1()`, `.gap(n)`, `.p(n)`, `.px(n)`,
`.w(n)`, `.h(n)`, `.items_center()`, `.justify_between()`,
`.overflow_y_scrollbar()`; `.child("text")`, `.text_size(n)`, `.font_semibold()`,
`.truncate()`, `.text_color(c)`; `.bg(c)`, `.border(1)`, `.border_color(c)`,
`.rounded(n)`; `.id("unique")` then `.on_click(...)`, `.on_mouse_down("right", ...)`,
`.hover((s) => s.bg(c))`, `.on_scroll_wheel(...)`, `.on_pinch(...)`. Mouse buttons are `left`,
`right`, `middle`, `back` and `forward`; the last two are the mouse's side buttons. Keyboard: `this.h = cx.focus_handle()`
in init, `.track_focus(this.h).on_key_down((e, cx) => …)`, `this.h.focus()`.
`ScrollHandle` from `gpui-base` scrolls a plain `overflow_*_scroll()` or
`overflow_*_scrollbar()` area from code. Create `this.scroll = ScrollHandle.new()`
in `init`, attach `.track_scroll(this.scroll)`, then call
`this.scroll.scroll_to_item(index)` to reveal a zero-based direct child with
only the movement needed. Requests run once after layout; visible children stay put.
It also says where the area is, as does a virtual list's `VirtualListScrollHandle`:
`offset()` (`{x, y}`, counted up from 0 at the start), `content_size()` and
`viewport_size()` (`{width, height}`). They are in the px you write, whatever the
zoom, and are the last layout's: all zero before the first frame, kept while the
area is hidden, and a `scroll_to_*` request shows in them once it has run, not
right away. `content_size()` includes padding and is never smaller than the viewport.
The area is at the end when `offset().y + viewport_size().height >= content_size().height - 1`.
Event positions and `on_size_change` sizes are window px: divide them by
`settings().zoom` before mixing them with these.
`list` takes a `ListScrollHandle` from `gpui-base` instead: `ListScrollHandle.new({ item_height: 20 })`
in `init` (a usual row's height, so the scrollbar fits before every row was drawn), then
`top()` (`{index, offset}`), `scroll_to(index, offset)` and `scroll_to_item(index)`. Requests run
in the list's next frame, so ask for one with `cx.notify()`; they may name rows that frame adds.
`uniform_list` takes no handle.
Lazy lists: `list` and `uniform_list` come from `gpui-kit`, where `div` is;
`v_virtual_list` and `h_virtual_list` come from `gpui-base`. They need a
definite height from their container: a `flex_1()` chain with no explicit
`h(n)` anywhere lays out at zero and draws nothing. `track_scroll` works on a
plain scroll area, the virtual-list pair and `list`; `uniform_list` keeps
its own position, so pair a `Scrollbar` of the same id instead.
`.on_drop((event, cx) => …)` on a plain layout element receives external files as
`event.paths` (absolute paths).
`.id("file-row").drag_paths([absolutePath], { on: machine })` makes a plain layout
element a file/folder drag source for terminals. Omit `on` (or use null)
for local paths; remote paths retain their source machine. Ordinary clicks
still work; dropping outside a terminal cancels without pasting.
A terminal on the source machine receives quoted paths without Enter.
Local files dropped onto a remote terminal are copied there like an OS file
drop; local folders and remote paths dropped onto another machine are refused.
Paths containing control characters are rejected, including clipboard files.
`.on_hover((hovered, cx) => …)` reports pointer entry and exit on buttons
and other interactive controls too.
`.on_mouse_move` and `.on_mouse_up` fire only over the element. For a drag that
should keep following the pointer once it leaves (dragging a tab off the bar),
use `.on_window_mouse_move((e, cx) => …)` and `.on_window_mouse_up("left", (e, cx) => …)`
on a plain layout element. They observe moves and matching releases in the
window, including over terminals, without affecting normal event handling.
Positions are in window pixels, with `local_position` relative to the
element's box. Track a left drag while `pressed_button === "left"`. If it
ends outside the window without a release event, cancel on the next move
that reports no left button.
`.when(cond, (el) => …)`, `.children([...])`. Controls from `gpui-base`
(`Button`, `Checkbox`, `Switch`, `InputState` + `Input`) are unstyled: style
them. Text states (`InputState`, `TextareaState`, `EditorState`) take the
keyboard with `focus()` and give it back with `blur()`. Apollo then hands the
keyboard to the dialog or pane, and the field stays usable. `release()` frees
the state. A `TextareaState` starts a new line on Enter; `set_submit_on_enter(true)`
makes Enter only emit `submit`; Shift+Enter starts one, and its `submit` event has `shift: true`.
`SelectableText.new(id, text, runs, order)` from `gpui-base` is plain text that wraps, can be
selected and copied, and has colored parts: `runs` are `[start, end, { color, background, underline }]`
in UTF-16 offsets, in order and apart. It works in a lazy list's rows; pass the row's index as
`order`, so a selection over several rows is copied from top to bottom.
In an event handler, the global `window.selected_text()` gives the selected text (not the `window()` from `apollo`).
Text: `TextView.markdown(id, text)` renders Markdown.
`.raw_html(false)` shows embedded HTML tags and blocks as literal text.
Markdown autolinks stay clickable. With
`.selectable(true)`, `.on_selection_change((s, cx) => …)` gets a settled
selection or `null` when it clears. `s.text` matches what copying the selected
text in that view gives you. When `s.range` is present, use
`markdown.slice(s.range.start, s.range.end)` to get the original Markdown.
`.highlight_range(start, end, color)` paints behind the text rendered from any
Markdown source range, including offsets found with `markdown.indexOf(query)`.
When `s.position` is present, place a popup with
`openOverlay({ mod: "selection-actions", kind: "popup", at: s.position })`.
`EditorState.new({
language, value, readonly, font_family: settings().font_family, syntax: {
keyword: theme().ansi5, ... } })` + `Editor.new(state)` is a code view (readonly)
or editor with syntax highlighting, line numbers and folding. For Markdown
source, set `language: "markdown"` or `"md"`. The `syntax` keys are `heading`,
`strong`, `emphasis`, `code`, `quote`, `list`, and `link` (the URL). Use
`theme()` colors for light and dark layouts. Built-in syntax colors use a
dark-editor palette. Call
`state.set_soft_wrap(wrap)` from a view callback to switch between wrapping
long lines and scrolling sideways while keeping the editor's text and selection.
Tab indents by 2 spaces. Set `tab_size` (1 to 16) for the number of spaces per
indent and the spacing of the indent guides. Set `hard_tabs: true` to insert
literal tabs. The text renderer chooses the displayed width of tab characters.
Once a file's style is known, call `state.set_tab_size(4, false)`.
A viewer opens beside the shell as a pane: `pane.split {direction, mod, props: { file }}`.
The full surface is in `gpui-kit.d.ts` next to this file.

### The `apollo` module

All of it is in `apollo.d.ts`. In short:

- Live data: `spaces()` (each with its tabs, status, name, named, folder,
  machine, branch), `machines()` (name, null for this computer; layout:
  `loading`, `ready`, or `unavailable` on this connection; loading ends on
  the first read even if it fails, and offline machines are unavailable),
  `agents()` (status, app, space, tab, starter, depth, pinned, focused and `since`, which is
  null when the initial time is unknown and stays the same when looking at a
  "done" agent on any Apollo client turns it "idle"), `terminals()` (every core
  terminal), `focused()`, `layout()`, `theme()` (every color by
  name: background (the terminals', cards), canvas (behind cards), chrome
  (sidebars, bars), surface, popover, raised, hover, selected, border,
  input (a stronger border), foreground, muted, dim, accent,
  accent_foreground, solid and solid_foreground (a primary button),
  selection, working, blocked, done, idle, unknown, ansi0..15; light and
  dark themes name the same ones), `settings()` (with `dark`: the
  appearance now), `keys()`, `commands()` (every app
  command, its arguments and what it does), `layouts()` (the layout names).
  `focused().agent` is the agent an agent block shows, or one without a pane that is over the tab.
  `focused().space`/`tab` describe the current window context. With a layout terminal
  block focused, `pane` and `shown` are null; `terminal` and `cwd` describe that block,
  not its source pane. A terminal in a window (`openOverlay` with a `layout`) that has
  the keyboard is reported the same way; pane commands without a `pane` still act on
  the focused pane under the window. Check `focused()?.pane` before offering pane controls.
  `panes()` still lists only model panes; none is focused while a terminal block is.
  `terminalRows(terminal, from, count)` reads up to 128 terminal rows with their cell
  text, widths and wraps for copy-mode motions and searches, or returns null without
  an attached view. Reading rows does not subscribe to terminal output.
  For composition navigation: `run("pane.focus", {terminal: nextAddress})`.
  Terminal copy/paste and implicit right-click routing follow the focused block.
- Floating: `placement()` (null unless this copy floats).
- Act: `run(command, args)`.
- Overlays: `openOverlay({ mod, props, kind: "dialog" | "popup" | "window", width, height, at, frame })`
  returns an id; the mod gets `props().overlay` and closes itself with
  `closeOverlay(id)`; Esc closes the top dialog or popup. `frame: "none"`
  drops Apollo's border, corners and shadow so the mod draws its own.
  `notify({ title, body, level, icon, timeout })` posts a notification using the
  delivery selected in Settings > Alerts. In-app delivery uses the layout's toast mod.
- Windows (`kind: "window"`): stay open until closed, over the layout and
  under dialogs. Drag a window to move it. Selectable text and inputs handle
  their own drags, so let mouse-down propagate there. Stop it on controls
  like title bar buttons. The window stays where dropped, and the one
  pressed last is on top. Sized by content unless `width`/`height`; at `at`
  or centered. `key: "name"` remembers its spot (opening that key again
  replaces it); `keep: true` with a key reopens it on the next start. A
  layout switch closes windows; kept ones come back with their layout.
  A window can hold a layout, terminals too: a terminal keeps its presses
  (selecting text), so give it a mod block to drag by, a title bar:
  `openOverlay({ kind: "window", key: "t7", width: 600, height: 400, layout: { type: "column", children: [{ type: "block", size: { px: 28 }, content: { mod: "my-titlebar" } }, { type: "block", content: { terminal: "t7" } }] } })`.
- Machine: `exec(cmd, args, { cwd, on, timeout })` (the user's real environment; use this,
  not `process.run`; `on: space.machine` runs there, omitted means local).
  `timeout` is milliseconds, defaults to 30,000 and is capped at 600,000 (10 minutes),
  locally and remotely. It rejects on timeout, if the program cannot start or the machine cannot be reached.
  `apc(args)` (`apc read <t>` gives a terminal's text),
  `home()`, `appHome()`, `playSound("done" | "blocked" | file)`.
  `knownAgents({ on, fresh })`: the agents people can start (programs.json's
  `run`), most picked first, each `installed` or not there (asked of the
  shell agents start in; a remote Unix machine's login/interactive shell when supported);
  asked at most once a minute unless `fresh`; rejects if the check fails (failed checks are not
  cached); start one with `argv: agent.run`. On this computer, `install` is its
  `{ command, argv }`: show the command, then run `argv` in a new tab when the person asks.
  `pickFolder({ prompt })`: the system's folder picker (here only),
  resolves with the folder or null.
  `pickFiles({ prompt, multiple })`: the system's file picker (here only),
  resolves with the files' paths or null on cancel, and rejects if the picker fails
  or a path cannot be represented as a string.
- Code: `highlightCode(language, texts)` resolves with `[start, end, name][]` for each text, for
  `SelectableText`'s runs; map the names (`keyword`, `string`, `comment`, …) to theme colors.
  `pasteText(terminal, text)` puts text in a shown terminal's input as one paste, without Enter
  and without control characters. It rejects when the window has no view of that terminal (show it
  first, with `agent.focus`) or its program takes no pastes. To type and press Enter, use
  `apc send` instead, or `sendText(terminal, text)`: one line and Enter into any core terminal, shown
  or not, without putting the text on a command line (for an answer such as a password).
- Files: `readTextFile(path, { on })` (here, or on that machine),
  `writeTextFile(path, text, expected)` (here only), and
  `watchFolder(dir)` (here only; poll a remote space's folder): resolves with the changed paths the next time anything
  under `dir` changes. In WSL, use Linux paths for guest files and watch results.
  `appHome()` stays on Windows.
  On Linux, Git-ignored directories and Git objects are skipped,
  and trees above 4096 non-ignored directories reject the watch; use a timer fallback.
  macOS and Windows watch recursively, including ignored directories.
  A returned root path means refresh everything (the pending paths are bounded).
  At most 64 folders can have pending watches at once; further folders reject.
  Idle watches can be reclaimed to make room, so reload when starting a watch.
  The returned promise also has `cancel()`: keep it and cancel when you stop
  showing the folder. Cancellation resolves with `[]` and releases this call
  without stopping other callers: `const watch = watchFolder(dir); watch.cancel();`.
  Closing a mod copy cancels its pending calls.
  `cx.spawn(async (cx) => { for (;;) { await watchFolder(dir); this.reload(); cx.notify(); } })`.
  Files and Changes coalesce watch events and poll while the window is focused.
  Polling starts at 10 seconds, and both kinds of refresh wait longer after slow Git scans.
- Window title: `setWindowTitle(title)` sets the OS window's title, which window switchers,
  taskbars and time trackers read. The last call wins; `null` restores `Apollo`. Call it when the
  title changes, not on every render.
- App icon badge: `setBadge(text)` puts `text` on the app's Dock icon (macOS; other platforms
  ignore it), e.g. `setBadge(blocked ? String(blocked) : null)`. The last call wins; `null` or `""`
  clears it.
- System notifications: `systemNotify({ tag, title, body })` posts a native notification
  (Notification Center on macOS) as Apollo. A newer one from this mod with the same `tag`
  replaces the older one; other mods' tags never clash with yours. `withdrawSystemNotification(tag)`
  takes it down. `nextSystemNotificationClick()` resolves with `{ tag }` when the person clicks
  one this mod posted, after Apollo comes forward; the mod decides what a click does
  (e.g. `run("agent.focus", { terminal })`). If the OS launches Apollo from a notification,
  the click waits until a copy of the mod calls `nextSystemNotificationClick()`.
  Check `window().active` if a mod's notification should only show while the person is away.
  On macOS, run Apollo from an app bundle and use Send a test notification in Settings > Alerts
  (`app.test_notification`) to request permission the first time.
- `notify({ ..., action: { name, args } })` runs the command when clicked. System
  notification actions for `notify()` are available in the session that posted them.
- This copy: `props()`, `shared(key)` / `setShared(key, value)` (every mod
  sees it; setting re-renders the copies that read that key), `nextCommand()` (key commands for this
  mod: `cx.spawn(async (cx) => { for (;;) { const c = await nextCommand(); …; cx.notify(); } })`).

Mods are trusted code: commands and network access (including `fetch`) are unrestricted.
Other built-ins: `localStorage` (shared by mod and props), `console` (`apollo-app check` prints
its `warn` and `error`; `app.log` never has their text), `fetch`,
`import * as fs from "fs/promises"` (read in home, write under `~/.config/apollo-app`).

## apollo-core (`apc`)

`apollo-app --skill` prints the manual for driving this window;
`apc --skill` prints the manual for running and coordinating programs and agents.
`apollo-app commands` lists app commands and arguments without needing an open window.
`apollo-app import <folder>` brings settings, keys, layouts, themes and mods from another
app home into an empty one, once.

- `apc ls --json`, `apc read t3 --lines 50`, `apc run --json --cwd <dir> --label k=v -- <cmd>`,
  `apc label t3 k=v`, `apc send t3 "text"`, `apc wait t3`. `apc --help` for all.
- Other machines: `apc machine ls`; `apc run --on <machine> ...` starts a
  terminal there (`vps/t7`), `apc exec --on <machine> git status` runs one
  command there and prints exactly its output.

## Keep in mind

- A task's `cx` belongs to the copy that started it: `cx.notify()` redraws
  that copy, even when another copy woke it (a shared promise).
- One mod per idea. Don't edit `AGENTS.md` or the `.d.ts` files (the app
  rewrites them). Don't touch other mods unless the request
  needs it.
