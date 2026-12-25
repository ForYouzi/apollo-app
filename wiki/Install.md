# Install

Download a zip from [Apollo's releases](https://github.com/ForYouzi/apollo-app/releases/latest):

| Zip | For |
|---|---|
| `apollo-app-<version>-macos-aarch64.zip` | macOS on Apple silicon |
| `apollo-app-<version>-macos-x86_64.zip` | macOS on Intel |
| `apollo-app-<version>-windows-x86_64.zip` | Windows on x64 |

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
Adding the folder to your PATH gives you the `apollo-app` command. On Windows the command is `apollo-app`: type it where the docs say `herdr-app`.
To upgrade, quit Apollo and replace the whole `apollo-app` folder; unzipping over it would keep files an older release had, such as `herdr-app.exe`.

If you installed Apollo from source with `just install`, uninstall it from **Settings → Apps → Installed apps**. This keeps your settings, mods and herdr-core. The zip doesn't register an uninstaller; quit Apollo and delete the extracted folder instead.

### Without a GPU

On a machine without a GPU (a VM, Remote Desktop, or the Microsoft Basic Render Driver), Apollo draws the cheaper way meant for a CPU:

- about 30 frames a second
- antialiased path tiles without a separate MSAA pass, and simple shadows
- an opaque window instead of `window_blur` (what a theme leaves transparent shows black)
- grayscale text with no contrast boost instead of ClearType, whose colored edges blur over Remote Desktop

Set `GPUI_SOFTWARE_RENDER` to `force` to draw that way on a GPU too, or `off` to never do it. The default, `auto`, decides from the graphics adapter.

## herdr-core

Apollo runs your terminals in [herdr-core](https://github.com/herdrdev/herdr-core). It installs the core when it is missing, and can update a core it cannot use.

Apollo shares Herdr's settings home, `~/.config/herdr-app`, and its core, so it uses your Herdr setup as is. The command is still `herdr-app` (`apollo-app` on Windows).

## Updates

Apollo never downloads or installs itself. In release builds, **Settings → Updates** controls checks for new Apollo releases on GitHub and for herdr-core:

- `"auto"` (default) and `"notify"` both check hourly and notify you. Download opens [Apollo's releases](https://github.com/ForYouzi/apollo-app/releases).
- `"off"` checks only when you choose **Check now**. Set `"updates": "off"` in `settings.json` to use this mode.

`HERDR_APP_NO_UPDATE=1` disables in-app checks and updates. On macOS, Finder and Dock launches don't inherit shell environment variables.

Update herdr-core separately in **Settings → Updates** or through its package manager. Terminals keep running in the core.
What's New in the menu and the command palette opens the GitHub Releases page.

[Home](Home) · [简体中文](Install-zh-CN)
