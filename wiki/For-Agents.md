# For Agents

```sh
apollo-app --skill
```

This prints the agent guide for driving the window. `apc --skill` prints the one for running programs and other agents.
Use apollo-core (`apc`) for running and coordinating programs; use the app to change what you see.

```sh
apollo-app ls
apollo-app status
apollo-app commands
```

The first two inspect the open window. The command list also works without one.
See the [command reference](Commands) for arguments.

```sh
apollo-app ls --space api
apollo-app ls --mine --table
apollo-app commands --schema
```

- `--space` takes the id or the name of a space, and `--mine` is the space your own terminal is in. A helper without a pane is in the space of the agent that started it.
- `--table` prints a line for each terminal, to read; without it `ls` prints JSON. An agent in the background has `-` for its space and its tab.
- With `--space` or `--mine`, agents in the background are left out: they are in no space.
- `--schema` prints JSON Schema: the type of every argument, and what each command, `ls` and `status` answer.

```sh
apollo-app do pane.info --pane w1:p2
apollo-app do pane.resize --pane w1:p2 --direction right --share 0.3
```

`pane.info` says where a pane is in its tab: its place and size in pixels and in columns and rows, its share of the splits around it, and the pane on each side (`null` at the edge). It works for a tab in the back too.
`pane.resize` with `share` gives the pane that much of the nearest split in that direction, and answers the share it has then. Neither side goes below a twentieth.

Apollo writes `~/.config/apollo-app/AGENTS.md` on every start: the installed guide to settings, layouts, commands and mods, with `.d.ts` files beside it for the full API.

Apollo clients share which agents a person has seen, which are pinned and what they are called through terminal labels; see [Labels](Labels).

[Home](Home) · [简体中文](For-Agents-zh-CN)
