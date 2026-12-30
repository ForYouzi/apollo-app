# Customize

Open the command palette to find an action by name. Ctrl+Shift+P shows every command and its key (Cmd+Shift+P on macOS).
Open **Settings** to change fonts, colors, sounds and other preferences.

**Settings → Look** also adjusts terminal line height, cell width and scroll speed. All default to 100%; layouts can override them with `terminal_line_height` (0.8–2), `terminal_cell_width` (0.8–2) and `terminal_scroll_speed` (0.1–5).

Apollo draws its own text (panels, menus, dialogs, link previews) in the interface font and in three sizes. **Settings → Look** sets each one, from 70% to 150%:

| Setting | In `settings.json` | Default | Used for |
| --- | --- | --- | --- |
| Normal text | `ui_text_normal` | 100% | Names of spaces, agents, tabs and files, menus, buttons, the command palette and what you type |
| Small text | `ui_text_small` | 100% of normal | Section headings, folders and branches, agent status, counts, keys, hints, messages and link previews |
| Big text | `ui_text_big` | 100% of normal | Titles of pages and dialogs, such as Settings, Add a machine and Keybinds |

Small and big text follow normal text: make it bigger and all three grow. In `settings.json`, write 90% as `0.9`.

A layout can override them. Terminals, diffs and the file viewer keep the terminal font and size. Zoom scales everything.

For right-to-left terminal text, set `"terminal_rtl": true` in `settings.json`. This is off by default.

## Settings only in the file

These have no control in **Settings**. Write them in `~/.config/apollo-app/settings.json`:

```json
{
  "notifications": "off",
  "sounds": { "off_for": ["codex"] },
  "start_folder": "~/code",
  "history_mb": 50
}
```

| Setting | What it does | Without it |
| --- | --- | --- |
| `"notifications": "off"` | Shows no notification when an agent needs you or finishes. The sounds still play, and messages about the app itself still show | They show in Apollo |
| `off_for` in `sounds` | No sounds for these kinds of agents, by their names in `programs.json`, such as `claude` or `codex` | Every agent makes them |
| `start_folder` | Where a new space, tab or split starts. `"~"` is your home, on another machine the home there. A folder that is not there gives the home | Where the focused terminal is |
| `history_mb` | How much history each terminal keeps, from 0 to 1024 MB. It counts for terminals you start after the change, and takes up to that much memory for each | 5 MB in apollo-core, or what its own settings say, and up to 10,000 lines in the window |

Choosing **In-app** or **System** in **Settings → Alerts** takes the place of `"off"`.
`apollo-app check-settings` says if something in the file is wrong.

## Layouts and themes

A **layout** arranges the window. The built-in layouts are Apollo and Terminals. Each layout keeps its own light and dark theme.

**Mods** are small JavaScript programs that draw the window's panels, menus and dialogs. See [Layouts and Mods](Layouts-and-Mods).

Duplicate a shipped layout or mod before changing its structure or code. Your copies stay yours; Apollo updates the shipped ones on start.
Save a personal layout, mod or key file and the window reloads it.
A broken edit keeps the last good version and reports the error.

## Keys

Change any key in `keys.json`; see [the keys section](https://github.com/ForYouzi/apollo-app/blob/main/defaults/AGENTS.md#keys-keysjson) of the mod guide for the format, including JSON objects for named, typed command arguments.
The [command reference](Commands) lists every command you can bind.

[Home](Home) · [简体中文](Customize-zh-CN)
