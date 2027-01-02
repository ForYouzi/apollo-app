# apollo-app: drive the person's window

Apollo shows spaces, tabs and panes. apollo-core (`apc`) runs their terminals
and keeps them alive when the window closes. Use `apollo-app` only to change
what the person sees. For starting, reading, messaging, waiting on or cleaning
up agents and programs, read `apc --skill` and use apc.
Your terminal address is `$APC_TERMINAL_ID`; it is not a pane ID.

## Inspect before acting

```sh
apollo-app ls          # spaces > tabs > terminals, including pane IDs
                       # --space <id or name> or --mine (where your terminal is) for one space; --table to read
apollo-app status      # current layout, focus, overlays, zoom and file/mod errors
                       # app.log in the app's home: what failed before, one line each
apollo-app commands    # available commands, arguments and descriptions; --schema: types and answers as JSON Schema
apollo-app check-settings  # what is wrong in settings, keys, programs, themes and layouts; exits 1 then
apollo-app report      # versions, system and counts to paste into a bug report; nothing private
```

`ls` and `status` talk to the running window, not a new app. `commands`
prints the built-in command list even without an open window; `check-settings` and
`report` don't need one either. Do not launch bare
`apollo-app` to inspect it: that opens or raises the window. Do not stop,
signal or restart the person's app or core. A window closing does not kill
its terminals.

`app.check_updates` checks for newer Apollo and apollo-core releases on demand.
In release builds, `updates` modes `"auto"` and `"notify"` both check hourly
and only notify; `"off"` still allows manual checks. `APOLLO_APP_NO_UPDATE=1`
disables in-app checks and updates. Only a successful check reports Up to date;
on failure, check the connection and retry. `app.download_update` and `app.update`
only open Apollo's GitHub Releases page. Apollo never downloads or installs
itself. `app.update_core` updates apollo-core separately, keeping terminals running.
Package-managed cores are checked but updated through their package manager.
Dismiss a core update error with its × or `overlay.close {id:"core-update-error"}`;
it stays dismissed until the error changes or the update recovers.

## Show something when asked

New spaces and tabs are shown immediately unless the person moves elsewhere
while the launch starts (use the returned IDs rather than assuming focus): only
create them when asked.
To start one the person will look at later without moving them there, pass
`--focus false`:

```sh
apollo-app do space.new --name eng-123 --folder ~/code/app/eng-123 --argv '["claude"]' --task "Implement ENG-123" --focus false
```

Pick an explicit, useful name for every new space and tab; don't rely on
default names. Use IDs from `ls` rather than guessing or acting on the wrong
focused pane.
Tabs opened from the + agent menu are unnamed. `ls` lists their position
even when the tab bar shows the program or its session title.

```sh
apollo-app do space.new --name api --folder /path/to/api
apollo-app do tab.new --name "fix login" --argv '["claude"]' --task "Look at the login bug"
apollo-app do pane.split --direction right --pane w1:p12
apollo-app do agent.focus --terminal t7
apollo-app do agent.select --index 3
apollo-app do pane.move --pane w1:p2 --to w2
apollo-app do app.notify --title "Build done" --body "42 s" --level success
```

`pane.move {pane?, to, place?, focus?}` gives a pane another place; its program runs on. `to` is `tab` (a new tab),
`space` (a new space), or the id of a space (a new tab there), a tab or a pane (beside it, `place` right, left, up or down).
`left`, `right`, `up` and `down` move it one step in its tab; it stays where it is at the edge.
In a tab of another machine the program is only seen: it runs on where it is, and `tab` gives it back a tab there. In another space the pane gets a new id, which the answer has.

`tab.merge {id?, to, place?, focus?}` puts a whole tab, with its splits, beside a pane or all of another tab; its
programs run on. `place` is right, left, up or down. In another space its panes get new ids. `pane.move` to `tab` takes a pane out again.

A split you make for yourself must not take the person's typing: pass `--focus false`. `--ratio 0.7` leaves the split
pane 70% of the room. `--env '{"PORT":"3000"}'` starts the program with variables; `space.new`, `tab.new` and
`terminal.open` take it too.

`agent.select` uses the same navigation order as `agent.next` (1 = first).
In `keys.json`, `agent.select:3` selects the third agent in that order.
Agents that other agents started are in it too, right after the one that started them; one without a pane opens over the tab.

`tab.close --id w1:t2 --keep_agents true` closes a tab, and its agents run on in the background; `agent.background --terminal t7`
does that for one. `ls` has them in `background`. `terminal.keep --terminal t7` brings one back, and `terminal.kill` ends it.

`agent.rename --terminal t7 --name "Fix login"` names an agent; an empty name takes it away.
A name means one agent on its machine: one that is in use fails. apollo-core keeps it for that kind of
agent, so it is there after a restart, in every window and in Apollo TUI. Where a command takes
`--terminal`, that name works too: `apollo-app do agent.focus --terminal "Fix login"`.
`ls` and `status` (in `terminals`) print it as `agent_name` for each terminal, `null` without one; `status` also has the
one of the agent that is shown. What a person sees is `names` in `ls`: `agent` is the whole name (`Shop · Fix the login`),
`short` the same without the space. Call an agent by that name when you speak to a person, not by its address. In `ls`, `started` has the terminals an agent started that have no pane. Its address and its `apc run --name` stay as they are.

After a crash or a restart, agents come back in their conversations when their hook is installed:
`apollo-app integration status`, `install <agent>`, `update`, `uninstall <agent>`, with `--machine <name>`
for another machine. It changes the agent's settings: ask the person first.

For work on a branch of its own, make a git worktree with a space. In a shell, the
commands are about the repository of the folder you run them in:

```sh
apollo-app do worktree.new --from main --argv '["claude"]' --task "Fix the login" --focus false
apollo-app do worktree.list
apollo-app do worktree.open --branch fix-login
apollo-app do worktree.remove --branch fix-login --check true
apollo-app do worktree.remove --branch fix-login --confirmed true
```

`worktree.new` gives a suggested branch name unless you pass `--branch`, and prints `path`,
`branch`, `space` and `terminal`. `--path` picks the folder. For a repository on another machine
pass `--space`, or `--machine` and `--folder`. `worktree.remove` keeps the branch, closes the space
(`--confirmed true`) and refuses while work would be lost: uncommitted changes, commits on no
branch, or a submodule's unpushed commits. Commit that work, or ask the person before `--force true`.

For a remote space:

```sh
apollo-app do space.new --name "remote api" --machine vps --folder /srv/api
```

The folder is on that machine; tabs and splits in the space stay there.
A space can be on several machines, with a part on each. Start something of it on another one:

```sh
apollo-app do tab.new --space w1 --machine vps --folder /srv/shop --argv '["claude"]'
```

`space.join --id w1 --with vps/w3` makes two spaces one, and `space.leave` takes a part out again. Do it only when the
person asks. `space.close --id` closes only that part, with `--all true` the whole space.
New-space keys and clicks follow the focused space's machine. Script commands
without `--machine` still use this computer; `--machine ''` explicitly chooses it.
The agent menu checks and starts agents in the remote Unix user's
login/interactive shell (sh, bash, zsh, dash, ksh or fish), including its
configured PATH. Other shells keep the sh launcher.
`terminal.open --folder /path --place down` starts the split in that folder,
including when `--argv` supplies a program. Without `--folder`, it starts in
`start_folder` of settings.json if that is set, else in the focused terminal's folder. If an inherited local folder was deleted, new spaces,
tabs and splits retry in that machine's home. An explicit invalid folder
still fails.
`apc machine ls` lists machines. Use `apc run --on vps ...`, `apc exec --on vps ...`
and `apc file ... --on vps ...` for remote work, not your local file tools.

`do` accepts `--key value` arguments (JSON for arrays/objects) or one JSON
object. Unknown argument names fail and list valid names. Target IDs (`id`,
`pane`, `space`, `target`, `terminal`) must be strings; other non-null types fail before
the current-target default can apply. Null keeps its omitted-argument meaning.
Use `commands` to confirm the command's exact shape:

```sh
apollo-app do pane.split '{"direction":"right","pane":"w1:p12"}'
```

`app.settings {section?}` opens or raises the movable Settings window. With a
section, it selects that page. Escape backs out of the current picker, edit,
or device page before it closes Settings.

`pane.swap {pane?, direction | target}` trades the places of `pane` (default:
the focused one) and its neighbor in a direction, or `target`, another pane of
the same tab. Give `direction` or `target`, not both. Focus stays with the same pane:

```sh
apollo-app do pane.swap '{"pane":"w1:p12","target":"w1:p14"}'
```

`pane.info {pane?}` says where a pane is in its tab: `x`, `y`, `width`, `height` in px, `columns`, `rows`,
its `share` of the splits around it, and the pane on each side (`left`, `right`, `up`, `down`; null at the
edge), also in a tab in the back. `pane.resize {pane, direction, share}` gives it that share:

```sh
apollo-app do pane.resize --pane w1:p12 --direction right --share 0.3
```

`shell.run {line, place?}` runs a line in the person's shell, over the tab, in a `tab`, `right`, `down`, or in
the `background`, where only a failure shows. It is for the person's own keys in keys.json; for your own
work use `apc run` or your shell. Its popup takes the keyboard: open one only when asked.

`terminal.send_key {keys, terminal?}` sends one key such as `ctrl-b` in keys.json
syntax. It defaults to the focused terminal, requires an attached view, and uses
the program's current keyboard mode and the same connection as typing.

`terminal.clear {terminal?}` empties a terminal, screen and history; the line being typed stays.
`terminal.history {terminal?}` opens all it has printed in the person's editor, on that terminal's machine.
It is for the person: read a terminal yourself with `apc read`.

`terminal.select_all {terminal?}` selects a terminal's whole screen and scrollback,
ready for `terminal.copy`. Without a target it follows keyboard focus. In vim and
other alternate-screen apps, it selects only that screen. Cmd+A runs it on macOS;
Linux and Windows have no default, so Ctrl+A stays with the shell.

`terminal.select {terminal?, at?: {row, col} | "cursor", to?: {row, col}, mode?: "cell" | "word" | "line"}`
replaces the selection, at the program cursor by default. Cells are zero-based and rows
count from the oldest retained history through the active screen. With `to`, the view
follows the exact moving end. Line mode with `to` covers whole screen rows, including blank
and soft-wrapped rows. Without `to`, word and line act like double and triple click.
`terminal.adjust_selection {terminal?, direction}` moves
the inclusive moving end and follows it in the view: left, right, up, down, page_up,
page_down, home, end, line_start, line_end. It fails without a selection.
`terminal.clear_selection {terminal?}` clears it; `terminal.copy` copies the focused terminal's selection.
These add no default keys or built-in copy mode. Mods read the inclusive selection
endpoints from `focused().selection` or `terminals()`; null means none (or no
attached view). Use `selection.end` as a copy-mode cursor. Selection facts update
when the selection changes, without refreshing readers on ordinary terminal output.
A copy-mode mod can read an attached view with `terminalRows(terminal, from, count)`.
It returns up to 128 rows at a time in the same coordinate space as the selection,
with cell text, wide-character flags, and soft-wrap boundaries.

`terminal.search` opens a find bar in the focused terminal. It searches that
terminal's screen and scrollback; Enter and Shift-Enter move between matches,
Escape closes the bar while its find field has focus, and each terminal keeps its own query (reopening selects it, so typing replaces it).
Clicking the terminal while the bar is open puts typing, including Escape, back in the program; the bar and its matches stay.

It prints the created IDs (for example `{ "pane": "...", "terminal": "..." }`)
or `{ "error": "..." }` and exits 1. Read the result, then inspect `ls` or
`status` to confirm. Commands invoked by an agent never open a missing-argument
dialog: supply all required arguments. A successful launch reply means the
terminal was created, not that its program started correctly. If it exits
with a nonzero code within two seconds, the window shows an error toast with
the exit code and last output lines.

On Windows, Settings → Machines can run "This computer" inside a WSL
distribution. The person can choose Restart to apply a selection; until then
the current environment stays active. If the selected distribution lacks
apollo-core, Setup offers to install it there. Apollo keeps WSL running after
closing the window. Switching environments lets the old distro stop.
Local folders, shells, and commands use that distribution, while the app home
stays on Windows.

`app.restart` saves layout documents and relaunches Apollo without installing
an update. Terminals keep running. Leave the restart to the person.

A terminal started with apc opts into the window with `apollo.space=<id>`.
`apollo.tab=<id>` chooses its tab; without it, Apollo creates a tab in that space.
Both labels go once it has its pane. Apollo TUI shares spaces, tabs and panes.
Workers without a label or a pane stay hidden, but an agent that no agent started is listed under
**Background**. Do not add labels just to run a background worker. Use app commands when the user wants to see a new tab or
split, apc for orchestration that need not change the screen.

Closing a pane, tab or space ends the terminals in it. Core ends their dependent
children and keeps children started with `--outlive-parent` running. `terminal.kill`
always follows the sub-agent tree, and stops at children with a pane or an
`apollo.space` label. Core still applies parent-lifetime rules to every exit.
A helper that `terminal.keep` gave a pane outlives the agent that started it;
`terminal.park` ties it to that agent again, unless it was started to outlive it.
Terminals of Apollo TUI (a `tui.` label, and what they started) can be shown in a
pane, but Apollo never ends them. The only label it puts on them is a name a
person gives the agent.

## Customize layouts, keys, or mods

First read `~/.config/apollo-app/AGENTS.md` (or `$APOLLO_APP_HOME/AGENTS.md` if
set). It is the installed guide to settings, layouts, commands and mods.
Read the generated `.d.ts` files beside it for full API details; do not edit
those files or the generated guide. The app rewrites them on start.

- Settings > Alerts chooses In-app or System delivery for app and agent
  notifications (`notifications` in settings.json). Use
  `apollo-app do app.test_notification` to send a test system notification.
- `terminal_line_height` (default 1, 0.8..2) adjusts terminal rows;
  `terminal_cell_width` (default 1, 0.8..2) adjusts terminal columns;
  `terminal_scroll_speed` (default 1, 0.1..5) adjusts wheel and trackpad
  scrolling, including mouse reports. Set them in settings.json or the
  layout's look; the layout wins.
- Layout containers can round their corners with `corners` and square pane
  frames follow the curve. See the installed guide for the four radii,
  outside color and when the corners stay square.
- Give a tab block a solid background and set its `pane.corners` against
  that same color to round each pane. The focus line and program fill follow
  the curve. A lone pane still rounds when its frame is hidden.
  An enclosing container cover takes precedence.
- Apollo (`main`) offers Pane gaps, Sidebar button and Space marks
  in Settings > Look.
  Pane gaps can be off or 2, 4, 8 or 12 pixels. The sidebar button can fold
  the sidebar to a strip of icons or hide it. Space marks use colors or letters.
- A layout can declare switches and short choices with root `options`.
  Settings > Look shows them for the active layout. Choices live in
  `settings.json` under `layouts.<layout name>`. Mods read the resolved
  values with `layoutOptions()` and re-render when they change. A value's
  `set` can change look, visibility and size fields of existing nodes before
  they render. Set fields win over saved clicks while selected. Values
  that would reveal missing mods are unavailable in Settings. `layout()`
  returns the layout as written with saved clicks. Option sets affect
  the window only.
- Home defaults to `~/.config/apollo-app`; `APOLLO_APP_HOME` selects another.
- `worktrees.directory` in settings.json sets where `worktree.new` and its dialog put checkouts,
  e.g. `{"worktrees":{"directory":"~/Developer/worktrees"}}`. Default:
  `~/.apollo/worktrees`; checkouts use `<directory>/<repo>/<branch>` (slashes in
  branches become dashes). Use an absolute path or `~` / `~/...`, resolved on the
  space's machine. Read for each new one; existing checkouts stay put. No clones
  needed, and the app does not read Apollo TUI's config.toml.
- Mods live in `mods/<name>/` with `main.js` for a view or `link.js` for
  Ctrl/Cmd-clicked terminal links. They are trusted JavaScript with command
  and network access. `mod.json` declares link rules. A personal layout's
  root `link_handlers` array selects the mods and their order. An optional
  `palette` list in `mod.json` adds named actions to the command palette.
  `"focusable": true` in `mod.json` lets `pane.go` move onto a copy; it receives
  `"focus"` from `nextCommand()` and focuses its own keyboard handle.
- A mod's `watchFolder(dir)` promise has `cancel()`; cancel it when the folder
  is no longer shown. It resolves with `[]` and releases only that call.
- Shipped mods belong to Apollo: duplicate with `mod.clone` before editing.
  Shipped layouts likewise use `layout.clone` for a personal copy.
  Discover required arguments with `apollo-app commands`.
- `InputState`, `TextareaState` and `EditorState` use `focus()` to take the
  keyboard and `blur()` to hand it back to Apollo. `release()` frees the state.
- Save to reload. A broken save keeps the old version running and reports
  an error in `status`; a still-working screen is not proof the edit worked.
- Make only the requested change. Don't touch unrelated mods or settings.
- To pause streaming or polling while the window is hidden, check
  `window()?.visible` in the timer and stop when false (`window()` is null
  during `apollo-app check`). Read it in `render` and restart when true. See
  `apollo.d.ts` for platform differences.
- Use theme colors. Do not retain a mod's `cx` across callbacks; each
  callback receives its own. Native animations, not redraw timers, keep
  the window cheap to run. Root `on_size_change((size, cx) => …)` reports
  logical pixels after layout, including resizes without pointer movement.
  For a drag that leaves its element, use `on_window_mouse_move` and
  `on_window_mouse_up` on a plain layout element. The installed guide covers
  cancellation when the pointer returns without the held button.
  Optional `View.close(cx)` gets one bounded final call; start cleanup there,
  not in an earlier task. The installed guide explains its 250 ms quit budget
  and which cleanup commands go out before shutdown.

After every mod change:

```sh
apollo-app check ~/.config/apollo-app/mods/<name>
apollo-app status
apollo-app shot /tmp/mod.png   # then look at the picture
```

`apollo-app mod install <owner/repo[/folder][@tag]>` brings a mod from GitHub, `mod update`, `mod remove`
and `mod list` look after those. Without `--yes` it only shows what the mod is; ask the person before you add it.

`check` loads and renders the mod's view if it has one. It validates link rules.
For mods with link rules and standalone link mods, it checks the `handleLink`
export in `link.js` without running the module.
It exits nonzero with the exact error. Its shared state starts empty and stays
in memory, leaving shared.json untouched. Its `init()` still runs: import
`checking` from `"apollo"` and guard
process side effects with `if (checking()) return;`. It is true throughout a
check and false in a live window; `exec`, `apc` and `writeTextFile` still run
and warn during checks. Never call a mod done without a passing check.
Then confirm it is shown correctly in the running window with `shot`; don't claim a visual
check you haven't made.

`apollo-app shot [file.png]` saves the window's current frame and prints its
absolute path (default: `apollo-shot.png` in your current folder). It is the
app's own rendering at full pixel size: terminals, images, overlays and
floats included, even when the window is covered or minimized. No screen
capture or permissions. It needs a running window that has drawn a frame;
`APOLLO_APP_HOME` selects the window, as for `status`.

## Problems and safety

Never experiment with pointer/key automation on the person's real display.
When developing the app on Linux, its `scripts/sandbox` provides an isolated
home, core and display: `up`, `do`, `status`, `shot`, then `down` when done.
Never stop a server or session you didn't start.
