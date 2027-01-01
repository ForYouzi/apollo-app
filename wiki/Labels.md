# Shared state in labels

Apollo clients (this desktop app and Apollo TUI) share three things through
apollo-core terminal labels: which agents a person has seen, which are pinned,
and what a person calls them. Look at an agent on one client and it stops being
"done" on all of them; pin it on one and it's pinned everywhere.

Labels live on the terminal, so this state ends with it. Every client
already gets them: `events.subscribe` snapshots carry `labels` and `turn`,
and each `labels` event carries the whole map. Remote terminals
(`mac/t7`) work the same way.

Clients that don't know these labels keep working: everything here is
optional, and a missing label falls back to what the client did before.

## `apollo.seen=<turn>`: the last turn a person looked at

`turn` is core's counter: it goes up each time the terminal stops working.

Showing an agent:

1. `blocked` or `error`: needs you.
2. `working`: working.
3. Otherwise (`idle`, `done`, ...): **done** when `turn > apollo.seen`,
   else **idle**.

With no `apollo.seen` label, use your own seen rules for that terminal.
A missing label is not `0`.

Writing it:

- When a person is looking at an agent, write `apollo.seen=<turn>`. Write
  only to raise it, and also when it's missing (so terminals started
  elsewhere join).
- "Looking" means really in front of someone: the window or app in the
  foreground and that agent drawn on screen (a peek or a floating view
  counts; a pane covered by another terminal doesn't). A screen left on in an empty room
  shouldn't clear everyone's "done".
- Write once per turn while it stays on screen, not on every update: then
  a "mark unread" from another client isn't overruled by a screen nobody
  watches. Looking again later raises it again.
- A turn ends with a `status` event first, then a `turn` event. Decide on
  the `turn` event.
- Mark unread is the one lower write: `apollo.seen=<turn - 1>`. At turn 0
  nothing has finished yet, so there is nothing to mark.
- A terminal a client starts gets `apollo.seen=0`.

Last writer wins. Turn counts observed progress: an agent that goes from
blocked to idle without working again keeps its turn.

How long a done row stays in place while you look at it is up to each
client.

## `apollo.pinned=1`: pinned

Present and non-empty: pinned. Unpin by writing it empty
(`apollo.pinned=`), which removes it. Pinned agents go first, in the
client's usual order.

In the desktop app, mods pin with `terminal.pin {terminal, pinned}` and
read `pinned` from `agents()`.

## `apollo.name=<text>`, `apollo.name-kind=<kind>`: an agent's name

What a person calls the agent, exactly as typed: one line of any text, at most
1024 bytes. The names are in the document `apollo.names` of the machine's core, where
one name means one agent; the labels follow it. The page
[Agents](https://github.com/apollo-dev-tools/apollo-core/wiki/Agents) has its rules. A name that a program writes only
as a label is taken over, with a number when another agent has it.

`apollo.name-kind` is the kind of agent it was given to: its word on that page
(`claude`), else the app the agent reports, else its program's name. Show the
name only while an agent of that kind runs in the terminal; without a kind, don't
show it. Write both in one `terminal.label` call.

In the desktop app, mods name with `agent.rename {terminal, name}` and read
`names` from `agents()`; they never write the labels themselves.

## `apollo.conversation`, `apollo.resume`: how an agent comes back

The hook of an agent writes `apollo.conversation`, `apollo.conversation-pid` and
`apollo.conversation-folder`; the first client that sees the agent writes `apollo.resume`. They count
only for the process that they name. The page
[Agents](https://github.com/apollo-dev-tools/apollo-core/wiki/Agents) describes them. Other programs don't write them.

## `apollo.given-pane`, `apollo.given-tab`, `apollo.given-space`: names that people gave

What a person called the pane that shows the terminal, its tab and its space. Without such a
name there is no label: an automatic name is never written. Both clients write them, with the
other labels of the shared [layout](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout): `apollo.pane`,
`apollo.tab-id`, `apollo.pane-number`, `apollo.order`, `apollo.op`, `apollo.by` and `apollo.detached`.

From these, the title and the folder, the core works out what the terminal, its tab and its space
are called. It is in the terminal's record as `names`, and every client shows that:

| Of | First one that there is |
| --- | --- |
| Agent | The name a person gave it, its pane, or its tab when it is alone there; the name of `apc run --name`; the title of its session; its folder and the number of its pane, such as `api #2` |
| Tab | The name a person gave it; what its first agent is called; without an agent, what its first terminal is called, such as `api #1` |
| Space | The name a person gave it; the checkout of its first terminal |

`names.agent` has the space in front of a title or a folder (`Shop · Fix the login`), and `names.short` doesn't.
A name that a person gave, and one of `apc run --name`, stands alone.

## `apollo.group=<mark>`: one space on several machines

The mark of the space that the program belongs to, when that space is on more than one machine. All its parts have the
same one. Both clients write it with the labels of the place. When a part has to be made again, such as after a start that an
older client finished, it gets its mark from here.

## `apollo.space=<id or name>`, `apollo.tab=<id or name>`: a place for a program

A program that somebody starts with `apollo.space` gets a pane in that space, and with
`apollo.tab` in that tab. A name that is no id makes a new one, and the next program
with this name finds it. Once it has its pane, both labels are removed.

## `apollo.untied=1`: a helper that got a pane

A helper that an agent started with `apc run` ends with that agent. In a pane
of its own it goes on: the client calls `terminal.keep {outlive_parent: true}`
and sets this label. When the helper is sent back, the client calls
`terminal.keep {outlive_parent: false}` and removes the label. A client that finds the
label on a program without a pane does the same: the one that sent it back is gone. Without the
label it was started to go on by itself, and stays that way.

## `apollo.popup=<writer>`: a command over the tabs

A person's own command that a window of the desktop app shows over its tabs. It is in no
layout. The value says which window it is, as JSON: `{computer, pid, started_ms}`, the writer of the
shared [layout](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout). When that window is
gone, the next one on that computer ends the command. When the command gets a pane, the label is removed.

## Terminals of Apollo TUI

The panes of Apollo TUI are in the shared layout, so the desktop app shows them like
its own. A terminal with the label `tui.popup` or `tui.helper`, and
everything it started, belongs to one window of Apollo TUI. The desktop app can show
it in a pane, but it doesn't take it into a space, bring its agent back or end it.
The one label a person can put on it there is the agent's name.

Every other label that starts with `tui.` is only a note. A pane that Apollo TUI imported has
`tui.import.run` and waits without a program. The first window that shows it starts the program,
an agent with its conversation and options, and removes this label.

## Adding more

Labels suit small values that change at human speed. Use the `apollo.`
prefix. Bigger or app-wide state belongs in documents (`doc.get`,
`doc.set`), and state for one device stays on that device.

[Home](Home) · [简体中文](Labels-zh-CN)
