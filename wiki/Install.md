# Install

Download a zip from [Apollo's releases](https://github.com/apollo-dev-tools/apollo-app/releases/latest):

| Zip | For |
|---|---|
| `apollo-app-<version>-macos-aarch64.zip` | macOS on Apple silicon |
| `apollo-app-<version>-windows-x86_64.zip` | Windows on x64 |

There is no build for Intel Macs. [Apollo 0.2.5](https://github.com/apollo-dev-tools/apollo-app/releases/tag/v0.2.5) is the last one that runs there.

Each release also has `SHA256SUMS` to check the download.

## macOS

Unzip it and move `Apollo.app` to Applications.
The release notes say how the macOS build is signed.
A build signed with a Developer ID and notarized opens like any app.
An ad-hoc signed build is blocked on first launch:
right-click Apollo and choose Open, or clear the quarantine flag once:

```sh
xattr -dr com.apple.quarantine /Applications/Apollo.app
```

## Windows

Unzip the `apollo-app` folder anywhere; `apollo-app.exe` opens the app.
Adding the folder to your PATH gives you the `apollo-app` command.
To upgrade, quit Apollo and replace the whole `apollo-app` folder; unzipping over it would keep files an older release had.

If you installed Apollo from source with `just install`, uninstall it from **Settings → Apps → Installed apps**. This keeps your settings, mods and apollo-core. The zip doesn't register an uninstaller; quit Apollo and delete the extracted folder instead. Windows then still knows the name of Apollo for notifications. That does nothing; this takes it away:

```powershell
reg delete "HKCU\Software\Classes\AppUserModelId\apollo.dev.tools.apollo" /f
```

### Without a GPU

On a machine without a GPU (a VM, Remote Desktop, or the Microsoft Basic Render Driver), Apollo draws the cheaper way meant for a CPU:

- about 30 frames a second
- antialiased path tiles without a separate MSAA pass, and simple shadows
- an opaque window instead of `window_blur` (what a theme leaves transparent shows black)
- grayscale text with no contrast boost instead of ClearType, whose colored edges blur over Remote Desktop

Set `GPUI_SOFTWARE_RENDER` to `force` to draw that way on a GPU too, or `off` to never do it. The default, `auto`, decides from the graphics adapter.

## apollo-core

Apollo runs your terminals in [apollo-core](https://github.com/apollo-dev-tools/apollo-core), and in no other core. Its command is `apollo-core`, or `apc` for short.

- **It is missing.** Click **Install it for me**. Apollo runs apollo-core's own installer from GitHub, and shows that command first. It goes into `~/.local/bin`, or `%LOCALAPPDATA%\Programs\apollo-core` on Windows. With WSL, it goes into the distribution you use.
- **It is somewhere else.** Click **I have it somewhere…** and pick the file.
- **It is too old.** Click **Update apollo-core**. Your terminals keep running.

Another program called `apc` is never used or replaced.

Apollo keeps its settings in `~/.config/apollo-app`.

## Coming from version 0.2 or from herdr

Up to v0.2.5 Apollo used herdr's settings folder and ran its terminals in herdr-core. This version has its own folder and its own core, beside the old ones. It changes nothing of theirs.

**Settings.** Bring yours along once, before you open the new Apollo for the first time:

```sh
apollo-app import ~/.config/herdr-app
```

- It copies your settings, keys, themes, fonts, and the layouts and mods you made or changed. On Windows the folder is `%USERPROFILE%\.config\herdr-app`.
- In mods it changes the names Apollo has changed, such as the module they import, and the names of commands where a command is run. It lists the files it changed, and the lines it isn't sure of. The old files stay as they are.
- The new folder must be empty. If you have opened the new Apollo already, quit it and move `~/.config/apollo-app` aside first.
- On macOS the command is there after the first start. Before it, run `/Applications/Apollo.app/Contents/MacOS/Apollo import ~/.config/herdr-app`.

**Running terminals** keep running in herdr-core, and the new Apollo doesn't show them. Look at them with the old app, or with `hc ls` and `hc attach` in a terminal.

**Spaces and tabs** aren't moved, because their terminals are in the other core. Make them again.

**Other machines** are added again, once each. Your SSH settings stay as they are. Apollo offers to install apollo-core there, beside a core that is there already.

**Mods you wrote** import from `"apollo"` now, and `hc()` is `apc()`.

**A build installed with `just install` on Windows** moves from `Programs\herdr-app` to `Programs\apollo-app` when you run `just install` again, with its PATH entry, its shortcut and its entry in Installed apps. A folder with other files in it is left alone.

## Updates

Apollo never downloads or installs itself. In release builds, **Settings → Updates** controls checks for new Apollo releases on GitHub and for apollo-core:

- `"auto"` (default) and `"notify"` both check hourly and notify you. Download opens [Apollo's releases](https://github.com/apollo-dev-tools/apollo-app/releases).
- `"off"` checks only when you choose **Check now**. Set `"updates": "off"` in `settings.json` to use this mode.

`APOLLO_APP_NO_UPDATE=1` disables in-app checks and updates. On macOS, Finder and Dock launches don't inherit shell environment variables.

Update apollo-core separately in **Settings → Updates** or through its package manager. Terminals keep running in the core.
What's New in the menu and the command palette opens the GitHub Releases page.

[Home](Home) · [简体中文](Install-zh-CN)
