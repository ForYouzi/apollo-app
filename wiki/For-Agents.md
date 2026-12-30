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

Apollo writes `~/.config/apollo-app/AGENTS.md` on every start: the installed guide to settings, layouts, commands and mods, with `.d.ts` files beside it for the full API.

Apollo clients share which agents a person has seen, which are pinned and what they are called through terminal labels; see [Labels](Labels).

[Home](Home) · [简体中文](For-Agents-zh-CN)
