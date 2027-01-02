<div align="center">

<img src="assets/icons/apollo-ui-icon.png" alt="Apollo icon: a black A on a yellow rounded square" width="128" height="128"/>

# Apollo

**A desktop home for your terminals and coding agents.**

[![Version](https://img.shields.io/github/v/release/apollo-dev-tools/apollo-app?label=version&color=f5b82e)](https://github.com/apollo-dev-tools/apollo-app/releases/latest) [![CI](https://github.com/apollo-dev-tools/apollo-app/actions/workflows/ci.yml/badge.svg)](https://github.com/apollo-dev-tools/apollo-app/actions/workflows/ci.yml) [![License: Apache-2.0](https://img.shields.io/badge/license-Apache--2.0-5ab8ff.svg)](LICENSE)

**[Download](https://github.com/apollo-dev-tools/apollo-app/releases/latest)** · **[Documentation](wiki/Home.md)**

<sub>macOS on Apple silicon · Windows x64</sub>

</div>

<p align="center">
  <a href="assets/screenshots/hero.png">
    <img src="assets/screenshots/hero.png" alt="Apollo with a storefront space open: tabs, a dev server beside a shell with git status and the project tree, and a sidebar with a box for this computer that lists its spaces, which agents work or need you, one that a person called Reviewer, a new one called storefront #2, two agents set in below the one that started them, and one in the group Background" width="100%"/>
  </a>
  <br/>
  <sub><b>One space per project.</b> Tabs and split panes inside; the sidebar keeps every space and agent one click away.</sub>
</p>

## Why Apollo

- **Spaces, tabs and panes.** Keep each project in its own space, and split terminals side by side.
- **See which agent needs you.** Agents show as working, blocked or done, across every space.
- **Terminals outlive the window.** [apollo-core](https://github.com/apollo-dev-tools/apollo-core) runs them; close the window and come back later, even over SSH.
- **Clickable everything.** Hold Ctrl (Cmd on macOS) over a link to see where it goes; click to open the URL or go to the file's folder, even when a program wraps the link.
- **Make it yours.** Layouts, themes and JavaScript mods change the whole window, not just its colors.

## A closer look

<table>
  <tr>
    <td colspan="2"><a href="assets/screenshots/joined.png"><img src="assets/screenshots/joined.png" alt="A space called storefront with a part on this computer and one on devbox: in the sidebar its agents stand below the machine where they run, and in one tab an agent of this computer works beside one of devbox that asks whether it may push" width="100%"/></a><br/><sub><b>One space, several machines</b> — an agent on this computer and one on devbox work side by side in one tab. The sidebar says who runs where, and who needs you.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/diff.png"><img src="assets/screenshots/diff.png" alt="A tests tab showing a colored git diff and passing bun tests" width="100%"/></a><br/><sub><b>Tabs</b> — a dev server in one, your diff and tests in the next.</sub></td>
    <td width="50%"><a href="assets/screenshots/changes.png"><img src="assets/screenshots/changes.png" alt="The Changes page: a row that says which worktree is shown and that one more has work, a list of files beside a colored diff with changed words marked, a comment under a line, and a button that gives it to an agent" width="100%"/></a><br/><sub><b>Changes</b> — read what your agents changed, comment on lines, and give the comments back, also in worktrees.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/child.png"><img src="assets/screenshots/child.png" alt="An agent called Write the cart tests, in a card over the dimmed tab of the agent that started it: on top its name, that it works, for how long and who started it, then its work, and at the bottom its own input" width="100%"/></a><br/><sub><b>Agents of agents</b> — they stand below the one that started them; click one to look in and write to it.</sub></td>
    <td width="50%"><a href="assets/screenshots/background.png"><img src="assets/screenshots/background.png" alt="The menu of an agent in the sidebar, with Keep in the background; below the other agents, the group Background has one that works without a tab" width="100%"/></a><br/><sub><b>Background</b> — an agent runs on without a tab, and stays in the list.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/palette.png"><img src="assets/screenshots/palette.png" alt="The command palette open over a split-pane tab: a field with an accent block where to type, and below it the actions, with their keys in a column on the left" width="100%"/></a><br/><sub><b>Command palette</b> — every action, with its key.</sub></td>
    <td width="50%"><a href="assets/screenshots/settings.png"><img src="assets/screenshots/settings.png" alt="Settings, Look: the zoom, the terminal and interface fonts, and the sizes of normal, small and big text with what each covers" width="100%"/></a><br/><sub><b>Settings</b> — pick a layout, a theme, your fonts and the size of each kind of text.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/folded.png"><img src="assets/screenshots/folded.png" alt="The sidebar folded to a strip: a box with a letter for each space and an icon for each of eight agents, with a dot on those that work or need you" width="100%"/></a><br/><sub><b>Folded sidebar</b> — one click leaves only icons, and a dot shows who needs you.</sub></td>
    <td width="50%"><a href="assets/screenshots/files.png"><img src="assets/screenshots/files.png" alt="The Files panel beside a terminal: a row says which worktree is shown, the project's folders are open, and an M marks the two files that changed" width="100%"/></a><br/><sub><b>Files</b> — the space's folder beside your work.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/remote.png"><img src="assets/screenshots/remote.png" alt="A sidebar with a box for this computer and one for devbox, each with its spaces, its agents and one that an agent started, beside two terminals whose headers start with devbox and api" width="100%"/></a><br/><sub><b>Other machines</b> — each has a box with its own spaces and agents, and a pane says where it runs.</sub></td>
    <td width="50%"><a href="assets/screenshots/remote-away.png"><img src="assets/screenshots/remote-away.png" alt="The same window with the connection lost: the devbox box is red and says away 2m, its agents say what they were doing, and a note over the dimmed terminals says Apollo keeps trying" width="100%"/></a><br/><sub><b>Connection lost</b> — see what was going on there, while Apollo keeps trying.</sub></td>
  </tr>
  <tr>
    <td width="50%"><a href="assets/screenshots/setup.png"><img src="assets/screenshots/setup.png" alt="Add a machine: build-box is connected, apollo-core isn't there yet, and a button installs it and adds the machine" width="100%"/></a><br/><sub><b>A new machine</b> — sign in and install what it needs, without a terminal.</sub></td>
    <td width="50%"><a href="assets/screenshots/link.png"><img src="assets/screenshots/link.png" alt="An underlined file name in a terminal on devbox, with a small box over it that shows its full path there" width="100%"/></a><br/><sub><b>Links</b> — see where one goes before you click, also on other machines.</sub></td>
  </tr>
</table>

## Get started

Download the [latest release](https://github.com/apollo-dev-tools/apollo-app/releases/latest) for your platform and open it. It installs apollo-core, which runs your terminals, when you say so. See [Install](wiki/Install.md) for first-launch steps and for bringing settings from an older version.

After a reboot or core crash, kept panes return in their last folders. Agents come back in the same conversation, most of them once you have installed their hook; [Usage](wiki/Usage.md#back-in-the-conversation) says how, and when they can't. Other programs that tell the terminal how to resume them ([OSC 7577](https://www.superlogical.com/rex/docs/build/program-resume)) start again too, and the other panes get a fresh shell.

Apollo never updates itself. See [Updates](wiki/Install.md#updates) for release notifications and separate apollo-core updates.

## Documentation

[Install](wiki/Install.md) · [Usage](wiki/Usage.md) · [Customize](wiki/Customize.md) · [Layouts and Mods](wiki/Layouts-and-Mods.md) · [Commands](wiki/Commands.md) · [For Agents](wiki/For-Agents.md) · [Security and Privacy](wiki/Security-and-Privacy.md) · [Building](wiki/Building.md)

## Thanks, herdr

Apollo is a fork of [herdr-app](https://github.com/herdrdev/herdr-app), whose terminals ran on [herdr-core](https://github.com/herdrdev/herdr-core). Thank you to everyone who built them. Apollo keeps their [license](LICENSE); [NOTICE](NOTICE) says what changed.

## License

[Apache-2.0](LICENSE)
