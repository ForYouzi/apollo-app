# Usage

## Spaces, tabs and panes

A **space** holds work on one machine, usually in one repo. Each space has **tabs**. Split a tab into **panes** to put terminals or mod panels beside each other.

An unnamed space follows its first terminal's folder. Name a space or tab when you want a label that stays.
New tabs start in the focused terminal's folder.

The window arranges terminals; [herdr-core](https://github.com/herdrdev/herdr-core) runs them.
Closing the window leaves them running; closing a pane or tab ends its terminals.
After a reboot or core crash, kept panes return in their last folders. Programs that report how to resume via [OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume) start again there; other panes get a fresh shell.

Claude Code and Copilot come back in the same conversation. Copilot reports how by itself; Apollo reports it for Claude Code on this computer, while its window is open. Claude Code keeps the options it was started with, and its first message is not sent again. If Apollo cannot carry everything over exactly, the pane gets a shell instead: for example an option it does not know, a value with line breaks, or a very long command. This needs herdr-core 0.1.23 or later: update it in **Settings → Updates**, then open the agent in a new terminal. Set `"restore_agents": false` in settings.json to turn off Apollo's part.

On Windows, neither comes back while herdr-core runs as administrator. Claude Code does not come back in WSL, or with `CLAUDE_CONFIG_DIR` set.

In the default layout, click a hidden-tab count to see the tabs beyond that edge. **Settings → Look** controls pane gaps, space marks, the sidebar button and whether helpers start folded.

On Windows, choose a WSL distribution in **Settings → Machines** and restart Apollo to switch. Local terminals, agents and files then use that distribution. Apollo and its settings stay on Windows.

## Agents

The agents sidebar brings agents from your spaces into one list, including workers started by another agent.
Agents that report status show as:

| Status | Means |
|---|---|
| **Working** | still busy |
| **Blocked** | waiting for you |
| **Done** | finished while you were looking elsewhere |
| **Idle** | not working, or a finished agent you have looked at |

Choose **Settings → Alerts** to show notifications in Apollo or through the operating system. Send a test notification there to check system delivery.

Click an agent to see it. A worker without a pane opens in **peek**, over your tab. Keep it as a tab if you want it beside your other work.
Ctrl-click a live terminal address in terminal text to peek at it; use Cmd-click on macOS.
An address such as `t7` means a terminal on the same machine as the terminal showing it. `vps/t7` names one on another machine.

## Files and changes

**Files** shows the space's folder. **Changes** shows what Git sees as changed since the last commit. Both open from the tab bar.

## Reviewing changes

**Changes** puts every changed file in one scroll: source first, then tests, documents and generated files. It follows the repository of the focused pane, on this computer or another machine.

- **Long lines** wrap. An arrow (↪) marks each wrapped row. **Wrap** turns this off, and lines scroll sideways instead.
- **Changed words** are marked inside each changed line.
- **Hidden code**: click **Show 42 unchanged lines** to read it.
- **Viewed**: tick a file when you have read it. It folds, and the next one comes up. If the file changes later, it opens again and says **Changed**.
- **Open wide** shows the same review in a tab, with a list of files. Comments and ticks are the same in both.
- **Commit** adds everything (`git add -A`) and commits it with your message. It is off while files have conflicts.

The line you are reading stays where it is when an agent edits the files. A file with more than 1,500 changed lines starts folded, and the panel lists the first 1,000 files. A line shows its first 10,000 characters. Copying takes the selected lines that are on screen.

### Comments for an agent

1. Click a line and write what should change. Enter adds the comment; Shift+Enter starts a new line. The comment stays under its line, and is still there after a restart. Text you have not added yet stays there as a draft until Apollo closes.
2. Click **Give 2 to Claude**. Apollo shows that agent and puts the comments in its message box.
3. Read them there, add to them if you like, and press Enter yourself. Apollo never sends them for you.

The button offers agents that work in this repository. When there are several, you pick one; when there is none, it copies the comments. Click a comment to change or delete it. **Line changed since** means the text of its line is different now.

### Keys

Click the panel first.

| Key | Does |
| --- | --- |
| ↑ ↓ | Previous or next row |
| `n` `p` | Next or previous change |
| `Shift+N` `Shift+P` | Next or previous file |
| Enter | Comment on the line, fold the file, or show the hidden code |
| `c` | Comment on the line |
| `v` | Tick the file as viewed |
| `w` | Wrap on or off |
| `o` | Open wide |
| Cmd+Enter (macOS), Ctrl+Enter | Give the comments to the agent |
| Esc | Close the comment box, then go back to the terminal |

## Links and paths

Cmd+click (macOS) or Ctrl+click (Windows) a URL to open it, or a file path to show the file selected in its folder (Finder or Explorer) instead of opening it.

Links are found the way [SonicTerm](https://github.com/D0n9X1n/SonicTerm) finds them:

- URLs: `http`, `https`, `mailto`, `file`, plus `ftp`, `ssh`, `git`, `tel` and others.
- Paths that exist: absolute, `~/`, `./`, relative and bare names (in the terminal's folder), `$HOME/…`, Windows drive and `\\server\share` paths, paths with spaces or in quotes.
- `file.rs:12:3` and `file.rs:12-20`, and paths inside `Read(…)`, `[label](…)` or `key=…`.

A URL a program breaks across rows still opens whole when brackets close it: `(https://…` / `…)`, and a markdown link in Claude Code's numbered diff or markdown view.

## Selecting text

On macOS, Cmd+A selects the terminal's whole screen and scrollback, ready for Cmd+C.
In vim and other alternate-screen apps, it selects only that screen.
Linux and Windows keep Ctrl+A for the shell; bind `terminal.select_all` in `keys.json` if you want it.

## Other machines

Add an SSH machine from **Settings → Machines** or the sidebar's Add machine action.
Pick a host from your SSH config or type how SSH reaches it.
Spaces on that machine run their terminals there, not on your computer.

Each machine keeps its spaces, tabs and splits in its core. Connected screens share that structure and the live terminals, but keep their own focus and zoom.
Remote work keeps running when your local window closes or your laptop sleeps, as long as the remote machine and core stay up.

[Home](Home) · [简体中文](Usage-zh-CN)
