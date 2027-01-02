# Usage

## Spaces, tabs and panes

A **space** holds your work on one thing, usually in one repo. It can be on [several machines](#a-space-on-several-machines). Each space has **tabs**. Split a tab into **panes** to put terminals or mod panels beside each other.

An unnamed space follows its first terminal's folder. Name a space or tab when you want a label that stays.
New tabs start in the focused terminal's folder.

The window arranges terminals; [apollo-core](https://github.com/apollo-dev-tools/apollo-core) runs them.
Closing the window leaves them running; closing a pane or tab ends its terminals.
[Apollo TUI](https://github.com/apollo-dev-tools/apollo-tui) on the same core has the same spaces, tabs and panes: close one, open the other, and go on. The page [Layout](https://github.com/apollo-dev-tools/apollo-core/wiki/Layout) says what they share.
A helper that an agent started ends with that agent. Give it a tab or pane of its own and it goes on; **Send back** ties it to the agent again. If the agent was closed while the helper's machine was away, the helper can go on alone. It then says **Starter closed** in the sidebar, and you keep it as a tab or end it.
After a reboot or core crash, kept panes return in their last folders. Programs that report how to resume via [OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume) start again there; other panes get a fresh shell.

Agents come back in the same conversation: see [Back in the conversation](#back-in-the-conversation).

If the folder of an agent is gone when it should come back, its pane waits and keeps the conversation. A notification says which folder is missing. The agent starts by itself when the folder is there again. To start it in another folder, click the notification, or choose **Start in another folder…** in the command palette. An agent may find a conversation only in the folder it belongs to.

Programs go on while apollo-core restarts, or while the line to another machine is away. What you type or paste meanwhile goes to the same program when it is back, all of it and in order. After 10 seconds, with more than 64 KB, or when another program runs there, all of it is dropped, so that half a line never runs. A notice names the pane, and a click on it goes there. With an apollo-core older than 0.1.0 on another machine, nothing you type meanwhile is kept.

In the default layout, a line marks the tab you are in. A spinner shows that an agent works in a tab, and a dot that it needs you or is done. The `#2` after a name is the number for the key that goes there. On Windows, a shield marks tabs that run as administrator. Double-click a tab to rename it. Double-click a pane's header to rename its agent, or the pane when no agent runs there. F2 always renames the pane. Right-click a space for **New tab**, **Move up**, **Move down** and more.

Drag a pane by its header onto a tab: the tab opens, and you choose the place as in the same tab. Let go over the tab itself and the pane goes to the right of the active one there; over **+** or the free part of the bar it gets a tab of its own. Esc puts everything back. Any other key ends the drag too, and goes nowhere. The drag also ends when a machine it is about gets another name or goes. **Move pane to…** in the command palette does the same, and also moves a pane to another space. Its program runs on, and always on the machine where it was started.

Arrange the panes of a tab with the mouse or the keyboard:

- **One step.** **Move pane left**, **right**, **up** and **down** move the pane you are in past or into what is beside it, or out of its row or column. Two panes side by side can so stand one above the other. The keys are Cmd+Alt+Shift and an arrow on macOS, and Alt+Shift+H, J, K or L elsewhere. A `keys.json` that you changed keeps what it has. **Swap pane with…** lets two panes trade places.
- **Drag a pane** by its header. Near a side of another pane it goes beside that one, and in the middle the two trade places. At the edge of the tab it goes beside all others. Esc stops it.
- **Move a whole tab into another one.** Drag it out of the tab bar over a pane: it goes to the side you are nearest to. To reach another tab, rest on it for a moment first. Or choose **Move tab into…** in the menu of the tab or in the command palette. All its panes come along, and their programs run on. A space closes with its last tab.
- **Take a pane out again** with **Move pane to a new tab**.

### A space on several machines

A space can have agents and terminals on this computer and on other machines. Each machine has its own part of it, in its own folder. You see one space, with one name and one tab bar.

- **Start something there.** The **+** button says where a new tab starts. Choose a machine, then a terminal or an agent. The first time, Apollo asks for the folder there.
- **Join two spaces** with **Join with…** in the menu of a space, or **Join space with…** in the command palette. The first one keeps its name. A space has one part on each machine, so two spaces with a part on the same machine cannot be joined.
- **Take a machine out** in the same menu. What ran there is then a space of its own.
- **A machine sign** at the left of a tab says that something in it runs on another machine. The header of a pane names the machine. While a machine is away, its sign is red and crossed out.
- **One tab can show programs of several machines.** Drag a tab of another machine into it, or use **Move tab into…** and **Move pane to…**. Each program runs on where it is. A split beside one starts on that one's machine. **Move pane to a new tab** gives it back a tab of its own. Close it there and it ends; while its machine is away, only its pane goes and the program runs on.
- **Close the space**, or only what runs on one machine. Apollo first says what ends now, what ends when a machine is back, and what runs on. It names the place of a program that you see in another tab. A program of another space that is only shown here goes back to its own tab. If anything is different by the time you answer, it asks again. What runs on a machine that is away is not closed, also not later.

Devices of your Apollo Network keep their spaces for themselves. Programs never move to another machine: only where you see them changes.

**Next pane** and **Previous pane** go through the panes of a tab in turn. **Go back to the last pane** goes to the one you were in before, also in another tab or space (Cmd+; on macOS).

The command palette (Cmd+Shift+P on macOS, Ctrl+Shift+P elsewhere) has every action of Apollo by name, with its key when it has one, so you can keep your hands on the keyboard. It has what the right-click menus of spaces, tabs, panes, agents and machines do, goes to an agent and starts one. A key in `keys.json` can need another one before it, such as `ctrl-b x`. The palette and the list of keys show such a key; menus and hints do not. Most of these are [commands](Commands) too: run one with `apollo-app do`, or bind a key to it in `keys.json`.

In the default layout, click a hidden-tab count to see the tabs beyond that edge. The sidebar is one list of boxes. By machine, there is a box for this computer and one for each other machine, with its spaces and agents as cards. By space, there is a box for each space with its agents, and in it a part for each machine that it is on. It scrolls as a whole, and only when it does not fit. A space's card has a bar in its color, and its folder and Git branch below its name; a narrow sidebar leaves out the branch. The space and the agent you are in have a tint and a full bar in the space's color. An agent's card has the same bar in its space's color, its task, and below it its status, its space and how long it has been so. The button at the top right of the list says which one it is. Its menu has **Group by** and the order of the agents, and Cmd+Shift+G (Ctrl+Shift+G on Linux and Windows) changes between the two. Only the sidebar changes: the tab in front stays. The box that you are in has a frame. By space, an agent on another machine shows the name of that machine; by machine, an agent shows the name of its space when that space is on another machine. The sidebar button folds it to a strip of icons, where a dot in the status's color marks what works, needs you or is done. Only the button folds it. Click it again to get everything back, at the width you had, or drag the strip's edge wider. **Settings → Look** can make it hide the sidebar instead, and controls pane gaps and space marks.

On Windows, choose a WSL distribution in **Settings → Machines** and restart Apollo to switch. Local terminals, agents and files then use that distribution. Apollo and its settings stay on Windows.

## Agents

The agents sidebar brings agents from your spaces into one list. An agent that another agent started stands below that one, set in, with a small ↳ before its icon. It moves with it in the list, and one that needs you brings both up. **Keep as a tab** gives it a tab in the same space, and from then on it is a card like every other. A server or a test an agent started is no agent, so it is not in the list. The menu at the top right of the sidebar sorts the list: those that need you first, or in the order of the spaces and tabs.
Agents that report status show as:

| Status | Means |
|---|---|
| **Working** | still busy |
| **Needs you** | waiting for you |
| **Done** | finished while you were looking elsewhere |
| **Idle** | not working, or a finished agent you have looked at |

An agent that another agent started and that has no pane is never **Done**: it reports to that agent, not to you.

The **+** button beside the tabs starts an agent. Choose which agents it lists in **Settings → Agents**. An agent you install later is listed until you turn it off. Turning one off does not stop it where it runs. For an agent that is not installed, **Install** runs its vendor's command in a new tab. The page shows that command first. Some agents have no **Install** button, because Apollo knows no command for them.

Choose **Settings → Alerts** to show notifications in Apollo or through the operating system. Send a test notification there to check system delivery. An alert waits a second: when the agent goes on by itself in that time, there is none. An agent that another agent started calls you once when it needs you, and is silent when it is done. **Go to the newest alert** in the command palette (Cmd+Shift+A on macOS) takes you to the agent that needs you or finished last. A script shows a message of its own with `apollo-app do app.notify --title "Build done"`. To see none about agents and keep the sounds, see [Settings only in the file](Customize#settings-only-in-the-file).

Right-click an agent or its pane and choose **Rename agent** to name it. The command palette has it too, for the agent you are in. You can name every agent, also one that another agent started or one on another machine. Right-click an agent to pin it to the top with those it started, interrupt it, split its pane or close it, or choose **Use its own title** to take your name away.

Without a name from you, an agent is called by the title of its session, and before it has one by its folder and the number of its pane, such as `api #2`. A tab is called after its first agent (without one, after its first terminal), and a space after the checkout that its first terminal is in. Apollo TUI, `apc ls` and messages between agents use the same names, with the space in front: `Shop · Fix the login`.

A name means one agent on its machine. When another agent there has it already, the box says **Agent name already in use**. If two agents get the same name anyway, for example from two programs at once, the older one keeps it and the next one gets a number, such as `Fix login 2`.

apollo-core keeps the name. It is still there after Apollo, apollo-core or the computer restarts, and every window and Apollo TUI show it. The name belongs to that agent: when it ends, or another kind of agent runs in the terminal, the usual name shows, and another agent can take the name. Yours is back when the agent runs there again.

In a shell, a command that takes a terminal takes the name too: `apollo-app do agent.focus --terminal "Fix login"`. An address such as `t7` wins over a name. `box/Fix login` is only the agent on the machine `box`. When agents on two machines have the same name, the name alone is refused, and the error lists their addresses.

A pane is called by the first of these that there is:

1. the name you gave its agent
2. the name you gave the pane
3. what its agent says it is doing, or the agent's own name, such as `Claude Code`
4. its space and a number, such as `storefront #1`

The number is the smallest one free in the space when the pane is made. It stays with the pane until you close it. A tab shows the name you gave the tab, then the name you gave the agent in its focused pane.

Click an agent to see it, or go through the list from top to bottom with the keys for the next and the previous agent: Alt+↓ and Alt+↑, on macOS Cmd+] and Cmd+[. An agent without a pane opens in **peek**, over your tab. It is a card in the middle, and the rest is dimmed. The bar on top says its name, what it does and for how long, and who started it. The keyboard is in its program, as in a pane: Esc goes there, too. Close the card with **✕**, with Ctrl+Shift+W (macOS: Cmd+W), or with a click beside it. The agent runs on, and the tab below stays. Going to a tab or a space closes it, too. When it ends, you are back at the agent that started it. Keep it as a tab if you want it beside your other work. Right-click it to do that at once, or to end it.

![An agent in peek, a card over the dimmed tab of the agent that started it: on top its name, that it works, for how long and who started it, then its work, and at the bottom its own input](https://raw.githubusercontent.com/apollo-dev-tools/apollo-app/main/assets/screenshots/child.png)

Ctrl-click a live terminal address in terminal text to peek at it; use Cmd-click on macOS.
An address such as `t7` means a terminal on the same machine as the terminal showing it. `vps/t7` names one on another machine.

### Back in the conversation

After a crash, a restart, an update or a shutdown, an agent is back in the conversation it had open. It works on this computer, on other machines and in WSL.

For that, install the **hook** of the agent once on the machine where it runs. The hook is a small script that tells apollo-core which conversation is open:

```sh
apollo-app integration install claude
apollo-app integration install codex --machine box
apollo-app integration status
apollo-app integration update
apollo-app integration uninstall claude
```

- Hooks are there for `pi`, `omp`, `claude`, `codex`, `copilot`, `devin`, `droid`, `kimi`, `opencode`, `kilo`, `hermes`, `qodercli`, `qwen`, `cursor`, `mastracode`, `antigravity-cli`, `grok` and `letta`.
- `status` says which hooks are installed and current. `update` replaces those that are out of date, and repairs those that are only partly there.
- `install` adds the hook to the settings of the agent, and `uninstall` takes it out. Everything else in these files stays. When you save a file in the meantime, Apollo reads it again and changes what is there now. Your change is never lost.
- On this computer, Apollo writes a hook of an older version again when it starts. It does so only when nothing but Apollo's own files has to change. Everywhere else, `update` does it.
- The hooks of Claude Code, Codex and GitHub Copilot CLI also tell the agent that it runs in Apollo, its id and its name, and to use `apc` first: for other agents, messages, helpers and programs that keep running. Claude Code gets the name you gave it in Apollo as the title of its session.
- Apollo TUI uses the same hooks.

Without a hook, Claude Code on this computer still comes back while Apollo is open. Copilot and Pi also tell apollo-core by themselves.

An agent comes back with the options it was started with, never with more rights, and its first message is not sent again. The pane gets a shell instead when that is not possible: with an option Apollo does not know, a value with line breaks, or a very long command. Apollo knows the options of Claude Code and Codex. The other agents come back when you started them without options, or only with one that picks a conversation.

A conversation that is open in two terminals comes back in the newer one; the other gets a shell. On Windows, no agent comes back while apollo-core runs as administrator, and Claude Code and Codex do not with `CLAUDE_CONFIG_DIR` or `CODEX_HOME` set. Set `"restore_agents": false` in settings.json, and no agent comes back. Agents that you started in Apollo TUI follow the setting of Apollo TUI.

### Agents in the background

An agent can run on without a tab. Right-click a tab and choose **Close, keep agents**: the tab goes, its agents run on, and everything else in it ends, such as shells and servers. **Close** still ends all of it. When agents that it started end too and still work or wait for you, Apollo asks first and names everything that ends, also an agent on a machine that is away, which ends when that machine is back. For one agent, right-click its card and choose **Keep in the background**. It asks too when something in the tab runs on, as its machine is away or you moved it to another tab. The last tab takes its space along. Apollo asks first when something in it ends. While a program in the tab is only just starting, Apollo does not close it this way: try again in a moment.

These agents are in the group **Background** at the end of the list, with those that they started below them. A pinned one stays under **Pinned**. An agent that a script or Apollo TUI left without a pane is there, too. They count and alert like every other agent, and the keys, the picker (**Go to space or tab…**) and the command palette reach them.

Click one to see it in **peek**. Right-click it for more: **Keep as a tab** brings it back to the space it came from, or to the shown space when that one is gone. **End** stops it.

![The sidebar with two agents set in below the one that started them, the group Background with one agent, and the menu of another agent with Keep in the background](https://raw.githubusercontent.com/apollo-dev-tools/apollo-app/main/assets/screenshots/background.png)

They are still there after you close the window, and after apollo-core or the computer restarts.

## Git worktrees

A Git worktree is one more checkout of a repository, with a branch of its own. In Apollo it has its own space, on this computer or on another machine. Right-click a space for **New worktree**, **Open worktree** and **Remove worktree**; the command palette has them too.

New worktrees go to `~/.apollo/worktrees/<repository>/<branch>`. `"worktrees": { "directory": "..." }` in settings.json picks another folder.

Agents and scripts have the same as commands. In a shell, they are about the repository you are in:

```sh
apollo-app do worktree.new --from main
apollo-app do worktree.list
apollo-app do worktree.open --branch fix-login
apollo-app do worktree.remove --branch fix-login --confirmed true
```

`worktree.new` starts a new branch at the current commit, or at `--from`. Without `--branch` it picks a name such as `worktree/calm-river-3f2a`. `--path` picks the folder and `--name` the space's name.

Removing a worktree closes its space and keeps its branch. Files that Git ignores go with it. When uncommitted changes, commits on no branch or a submodule's unpushed commits would be lost, the dialog says so first. It also names the programs that end. The command refuses then, until you pass `--force true`.

## Files and changes

**Files** shows a folder beside the terminals. **Changes** shows what changed in the repository, in place of the terminals. Both are about the current agent's work: the one whose pane has the focus, or had it when you clicked the button. Its program's folder now counts, not the one its terminal began in, so agents side by side in one tab can each have a repository of their own. The header says which repository you see. Both open from the tab bar, or from the command palette with **Show files** and **Show Git changes**, which also puts the keyboard there.

In **Files**, ↑ and ↓ move, → and ← open and close a folder, Enter opens a file or a folder, and Esc goes back: from a file to the list, from the list to the terminal.

## Reviewing changes

Click **Changes** to open it. Click it again, press Esc, use the keys that close a tab, or go to any tab, space or agent to get back to the terminal. It stays on that agent's repository while it is open, on this computer or another machine, and keeps your place. When you come back to it with another agent, it is about that one. **Files** follows at once. Your comments, ticks and an unsent commit message stay with their repository.

It puts every changed file in one scroll: source first, then tests, documents and generated files.

- **Uncommitted**: everything since the last commit.
- **New since 14:05**: only what changed after you gave comments or ticked files, also when the agent committed it. Changes opens here when an agent answered your comments.
- **Whole branch**: everything on this branch since it left the main one, committed or not. Changes opens here when nothing is uncommitted.

A view shows only when it has something in it.

- **Long lines** wrap. An arrow (↪) marks each wrapped row. **Wrap** turns this off: each line stays on one row, and a bar at the bottom scrolls the code left and right. Line numbers and signs stay in view.
- **Side by side** puts the old text left and the new text right. It needs a wide window. With **Wrap** off, both sides scroll left and right together.
- **Changed words** are marked inside each changed line.
- **Hidden code**: click **Show 42 unchanged lines** to read it.
- **Find** looks in every file of the view, folded ones too. A capital letter makes the search exact. It says when a file can't be searched.
- **Viewed**: tick a file when you have read it. It folds, and the next one comes up. If the file changes later, it opens again and says **Changed**. A file Apollo can't read has no box: a repository inside this one, or a new file over 20 MB.

The line you are reading stays where it is when an agent edits the files. A file with more than 1,500 changed lines starts folded, and a view lists the first 1,000 files. A line shows its first 10,000 characters. Copying takes the selected lines that are on screen.

### Worktrees

An agent can work in a [Git worktree](#git-worktrees) while its terminal stays in the main checkout. When the repository has more than one worktree, **Changes** and **Files** have a row under their header with the branch and folder of the one you see, and how many others have work. Click the branch, or press `b`, for the list: each worktree with its branch, its folder, and how many files changed or how many commits it has of its own. Those where nobody works are under **Older, without work**. One choice counts for both.

When the current agent works in a worktree beside the main checkout, they show that one, until you choose another. In the main checkout, they show the worktree you chose before, as long as there is something to see in it. Else they show the folder in front. When that is the main checkout without changes, and exactly one other worktree has work, they show that one. Work is changed files, or commits of its own with the last one less than a day old. They say that they load until this is decided. What you see then doesn't move to another worktree by itself. When it is removed, you are back in the folder in front, and a line says so.

Apollo can't tell which agent made a change.

### Comments for an agent

1. Click a line and write what should change. Enter adds the comment; Shift+Enter starts a new line. The comment stays under its line, and is still there after a restart. Text you have not added yet stays there as a draft until Apollo closes.
2. Click **Give 2 comments to Claude**. Apollo shows that agent and puts the comments in its message box.
3. Read them there, add to them if you like, and press Enter yourself. Apollo never sends them for you.
4. Open Changes again when the agent is done. Each comment says **Code changed since** or **No change here**. Click **Resolve** when you are happy with it, or click **Ask again** to change it and give it once more.

The button offers agents in any worktree of this repository, first those in the one you see. When an agent is in another folder, the comments begin with the folder and the branch they are about. When there are several, you pick one; when there is none, it copies the comments. Apollo says that code changed, never that it is fixed; when it can't tell, it says nothing. A comment you gave goes away when you resolve it, or when its file is committed just as it was.

### Right-click

Right-click a line for: comment, ask the agent about it, open the file at that line, copy, and undo. With text selected, asking and copying use the selection. Right-click a file for: viewed, open, show in Finder (Explorer on Windows), copy its path, and undo. **Git changes: actions for this line…** in the command palette opens the same menu for the row the keys are on.

**Open in …** lists the editors it finds: VS Code, Cursor, Zed, Sublime Text, Xcode, Neovim, Vim and Helix. The editor named in `$VISUAL` or `$EDITOR` comes first. Those that run in a terminal open in a new tab of that space. Without another editor, **Open with its app** uses what the system opens such files with. On another machine only the terminal ones are offered.

### Undo

**Undo this change…** takes back the changed lines around the one you clicked, and **Undo changes in this file…** the whole file. Under **New since**, a file goes back to how it was at your last look. Apollo asks first, and **Put back** brings the change back.

Nothing is undone when the file changed after you read it, is staged, has a conflict, or holds something Git does not show, such as mixed line endings. A disk that can't link files, such as some network drives, has no undo here either. If an agent writes the file at that very moment, its version stays. The file as it was is also kept in the repository's Git folder, under `apollo-undo`; delete these copies when you no longer need them.

### Commit

**Commit all** commits every uncommitted file with your message. When some files are ticked, the button says **Commit 3 viewed** and takes only those. It commits what is on screen: anything an agent wrote after that stays uncommitted, and shows up next. It stops when something was committed or another branch was checked out meanwhile, or when a file has a staged version that is not the one on screen. **Commit all** takes files you staged before too, as `git add -A` does. It says how many files Git could not take in. A commit hook of the repository can still change what goes in; Apollo says so.

While it commits or undoes, Apollo holds Git's own lock, so nobody can stage or commit halfway. An agent that tries gets Git's message that the index is locked, and can try again.

Committing is off while files have conflicts or a merge or rebase is not finished. In the other views, **Commit 3 uncommitted files…** takes you there.

### Keys

| Key | Does |
| --- | --- |
| ↑ ↓ | Previous or next row |
| `n` `p` | Next or previous change |
| `Shift+N` `Shift+P` | Next or previous file |
| Enter | Comment on the line, fold the file, or show the hidden code |
| `c` | Comment on the line |
| `v` | Tick the file as viewed |
| `w` | Wrap on or off |
| `s` | Side by side on or off |
| `b` | The list of worktrees |
| `/`, Cmd+F (macOS), Ctrl+F | Find; Enter and Shift+Enter go through the results |
| Cmd+Enter (macOS), Ctrl+Enter | Give the comments to the agent |
| Esc | Close the comment box or Find, then go back to the terminal |

## Links and paths

Cmd+click (macOS) or Ctrl+click (Windows and Linux) a URL to open it, or a file path to show the file selected in its folder (Finder or Explorer) instead of opening it.
Hold the key without clicking to see the link underlined, with its full address or path in a small box beside it. A very long one is cut at the end. Some programs, such as Claude Code, show a box of their own when you point at a link. Holding the key replaces it with Apollo's. A plain click goes to the program.
In a terminal on another machine, the box starts with the machine, such as `devbox:/home/sam/proj`. Click a path there to open a new tab in its folder on that machine.

Links are found the way [SonicTerm](https://github.com/D0n9X1n/SonicTerm) finds them:

- URLs: `http`, `https`, `mailto`, `file`, plus `ftp`, `ssh`, `git`, `tel` and others.
- Paths that exist: absolute, `~/`, `./`, relative and bare names (in the terminal's folder), `$HOME/…`, Windows drive and `\\server\share` paths, paths with spaces or in quotes.
- `file.rs:12:3` and `file.rs:12-20`, and paths inside `Read(…)`, `[label](…)` or `key=…`.

A link a program breaks across rows still opens whole:

- A URL that brackets close: `(https://…` / `…)`, and a URL in Claude Code's numbered diff or markdown view.
- A URL or an absolute path that starts its row (a bullet may come first), fills it to the right edge, and goes on below its first letter. A path must exist.
- In a full-screen program such as tmux, a URL that runs through the right edge into the next row.

When Apollo can't tell where a broken URL ends, it links nothing instead of a cut-off address.

## Which terminal programs see

Apollo tells programs that it is `kitty`: `TERM_PROGRAM` is `kitty`, and the terminal answers `kitty apollo <version>` when a program asks (XTVERSION). `TERM` is `xterm-256color`. Programs don't know Apollo's name, and this one makes them use what Apollo can do, such as images. Claude Code shows images only under a name that starts with `kitty` or `ghostty`, and under `ghostty` it also opens links on a plain click. A terminal that is already running keeps the name it started with.

## Selecting text

On macOS, Cmd+A selects the terminal's whole screen and scrollback, ready for Cmd+C.
In vim and other alternate-screen apps, it selects only that screen.
Linux and Windows keep Ctrl+A for the shell; bind `terminal.select_all` in `keys.json` if you want it.

## Emptying a terminal and its history

**Empty terminal** in the command palette (Cmd+K on macOS) takes away the screen and the history. The line you are typing stays. A full-screen program is left alone.

**Open history in editor** opens all that a terminal has printed, up to the newest 8 MB. It uses `$VISUAL`, else `$EDITOR`, else the first editor that **Open in …** in Changes finds. An editor that runs in a terminal opens in a new tab, and its file is removed when you close it. An editor with its own window leaves the file in the temporary folder. The history of a terminal on another machine opens there, in an editor that runs in a terminal; that machine needs `sh`.

## Other machines

Add an SSH machine from **Settings → Machines**, the sidebar's Add a machine action or the command palette.
Pick a host from your SSH config or type how SSH reaches it, such as `sam@lisbon` or `ssh -p 2222 sam@lisbon`.

Apollo then connects and says what it needs:

- **apollo-core is not there yet.** Click **Install and add**. Apollo puts it in your home folder on that machine. It needs no administrator rights, and nothing is installed before you click. You can close the window while it installs. When the one there is too old, the button says **Update and add**.
- **A new machine.** Compare the fingerprint with the one from the person or service that runs the machine, then click **Trust and connect**.
- **A password, a key passphrase or a code.** Type it in the box. See [how Apollo handles it](Security-and-Privacy#passwords-for-other-machines).
- **Another question.** Click **Answer in the terminal** and answer it there.

When SSH wants you to sign in again later, click **Sign in** beside the machine.

Right-click a machine in the sidebar to manage it. The command palette and **Settings → Machines** have the same actions:

- **Rename.** A machine is called after its host. Give it a name of up to 32 letters, digits, spaces, `-`, `_` or `.`, such as `Dev Box`. Apollo shows it as you typed it; commands and addresses use it in small letters, with `-` for a space: `dev-box`. Its terminals keep running.
- **Disconnect.** Apollo lets go of the machine. Its terminals and agents keep running there, and its box stays in the sidebar. Click **Connect** to get everything back. Until then `apc` on this computer does not connect to the machine either, also after a restart.
- **Update apollo-core.** Copies this computer's apollo-core to the machine. Its terminals keep running. When the one there is too old for what you do, a notice says so; click it to update.
- **Remove.** Apollo forgets the machine. Its terminals keep running there.

On Windows without WSL, Apollo cannot ask for a password or trust a new machine. The box says what to do instead.

Spaces on that machine run their terminals there, not on your computer.

Each machine you add gets its own box in the sidebar, with its spaces and agents. Click a box's name to close or open it; a closed one still marks an agent that needs you. The header of a remote pane starts with the machine and the space.

When a machine cannot be reached, its box says **away** and for how long. What runs there is dimmed and says what it was doing, such as **Was working**. A note over its terminals says that Apollo keeps trying, or what you have to do. When Apollo has not reached the machine since it started, its terminals take nothing you type until then.

Each machine keeps its spaces, tabs and splits in its core. Connected screens share that structure and the live terminals, but keep their own focus and zoom.
Remote work keeps running when your local window closes or your laptop sleeps, as long as the remote machine and core stay up.

## From a shell

`apollo-app --help` lists what the command can do. These work without a window or apollo-core:

### Complete commands with Tab

`apollo-app completion` prints a script for your shell. It completes the words of `apollo-app`, every [command](Commands) and its arguments. Load it when the shell starts:

| Shell | Line | File |
| --- | --- | --- |
| zsh | `source <(apollo-app completion zsh)` | `~/.zshrc`, after `compinit` |
| bash | `eval "$(apollo-app completion bash)"` | `~/.bashrc` |
| fish | `apollo-app completion fish \| source` | `~/.config/fish/config.fish` |
| PowerShell | `apollo-app completion powershell \| Out-String \| Invoke-Expression` | `$PROFILE` |

### Check your settings

`apollo-app check-settings` reads `settings.json`, `keys.json`, `programs.json`, your themes and your layouts, and changes none of them. It says what does not count and why, and names settings that Apollo does not have. If something is wrong, it exits with 1.

### Report a bug

`apollo-app report` prints what a bug report needs, ready to paste:

- the versions of Apollo and apollo-core, and whether apollo-core runs
- the system and the shell
- whether the settings are all right, and whether Apollo looks for updates
- how many mods, layouts and themes of your own there are, and errors in the log
- how many spaces, tabs, terminals and other machines the open window has

It has no names, folders, texts or settings of yours. It sends nothing and does not start apollo-core.

## Logs

Apollo writes `app.log` in its home, `~/.config/apollo-app`. Each entry is one line: the time in UTC, the level, the app with its process ID, and what happened.

```text
2026-12-29T17:30:12.123Z info  app[4242]: started, Apollo 1.1.0
2026-12-29T17:30:12.391Z info  app[4242]: connected to apollo-core 0.1.4
2026-12-29T17:31:40.007Z info  app[4242]: machine "devbox": unreachable
2026-12-29T17:32:08.310Z error app[4242]: cannot end t7 (agent "Fix login", pane "server", space "storefront"): core says unavailable
```

A terminal has its address and, in parentheses, the names that you gave its agent, pane and space, as far as there are any.
apollo-core writes its own [logs](https://github.com/apollo-dev-tools/apollo-core/wiki/Usage#logs) in the same form.

Choose how much is logged in `settings.json`:

```json
{ "log": "info" }
```

| Level | What it adds |
| --- | --- |
| `error` | Something did not work, and you lost something or may have to act |
| `info` | The life of the app: its start and end, apollo-core and machines that come and go, updates, a mod that fails. This is the default |
| `debug` | What helps to find a fault, such as each new try to connect, and terminals that start and end |

A change counts as soon as you save the file. `APOLLO_APP_LOG=debug` sets the level for one start, whatever the settings say.

What fails again and again is one line when it begins. Each further try is `debug`. When it works again, one more line may say so.
At 1 MB the log moves to `app.log.1`, in place of an older one. There are never more than these two.

The log never holds what you type, what programs print, prompts and messages, the arguments of programs, the clipboard, contents of documents and settings, or keys.
What ssh, a server, an agent or a mod says can quote such things. So the log says what failed in Apollo's own words, with an error code.
It does hold terminal addresses, the names that you gave agents, panes and spaces, the names of machines and mods, and paths in Apollo's home.
A window started from a shell prints there only why it can't start.

[Home](Home) · [简体中文](Usage-zh-CN)
