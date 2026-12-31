# Layouts and mods

You can change the whole window, not just its colors. Layouts arrange it; mods draw the panels inside it.

Read the [layout and mod guide](https://github.com/apollo-dev-tools/apollo-app/blob/main/defaults/AGENTS.md). This is the same guide Apollo writes into your app home on every start, so people and agents work from one source of truth.
It covers layouts, settings, keys, overlays, mod code and the app API.

For live folder updates, `watchFolder(path)` returns an awaitable promise with
`cancel()`. Keep the promise and cancel it when the folder is no longer shown;
it resolves with `[]` and releases that call without stopping other mods' watches.

The generated `apollo.d.ts` and `gpui-kit.d.ts` beside your installed guide describe the full API for your version.

Start with Settings for fonts, colors and sounds.
For deeper changes, duplicate a shipped layout or mod from the command palette, then edit the copy.
Shipped files update on start; personal copies do not.
A mod can add its own entries to the command palette with a `palette` list in its `mod.json`.
Save to reload. Check for errors, even when the old screen still looks fine.

```sh
apollo-app check ~/.config/apollo-app/mods/my-panel
apollo-app status
```

The check loads a mod and renders it once. It does not replace looking at the result in the window.

## Commands on events

A mod can run a command when something happens, for example when an agent needs you or a tab opens. This works with no window open, too.
Put a file `apollo-plugin.toml` in the folder of the mod:

```toml
[[events]]
on = "pane.agent_status_changed"
command = ["sh", "-c", "echo $APOLLO_PANE_ID >> $APOLLO_PLUGIN_STATE_DIR/log"]
```

Plugins of Apollo TUI use the same file. The page [Hooks](https://github.com/apollo-dev-tools/apollo-core/wiki/Hooks) lists the events and what a command gets.

```sh
apollo-app do hooks.list
apollo-app do hooks.runs
```

The first lists every command. The second says what they did: how each ended and what it wrote.
A command hears only what happens on this computer. It runs once, also when Apollo TUI is open.
When you uninstall Apollo, remove the mod first. Its commands run in apollo-core, which stays.

## Mods from GitHub

```sh
apollo-app mod install owner/repo
apollo-app mod install owner/repo/mods/clock@v1.2
apollo-app mod list
apollo-app mod update
apollo-app mod remove clock
```

A mod is a folder with a `main.js`. It can be the whole repository, the only folder in its `mods/`, or the folder you name.
After `@` comes a tag, a branch or a commit. Without it you get the default branch. This needs `git`.

- Apollo shows the commit, the files and what the code names, such as programs or the network. Then it asks. `--yes` answers for scripts.
- Your answer is about one commit. `update` shows what changed since then, and asks again.
- `apollo-app check` loads the mod once before it counts. In this check it can't start programs, use the network or write files. Nothing else runs.
- A mod you changed is never updated or removed. To take a new version, rename your folder and install the mod again.
- Your own `jsconfig.json` in a mod stays when you update the mod. While it is there, the mod is not removed.
- A tag or commit stays the one you named. To move to another one, install the mod again with it.

Apollo refuses links, paths that leave the folder, files over 4 MB and mods over 16 MB. It leaves hidden files out.
It does not add the keys in a mod's `keys.json` to yours, and it does not install layouts.

Mods can run programs, read files and use the network. Only install code you trust.
See [security and privacy](Security-and-Privacy).

[Home](Home) · [简体中文](Layouts-and-Mods-zh-CN)
