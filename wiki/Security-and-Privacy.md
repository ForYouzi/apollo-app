# Security and privacy

## Mods have your access

A mod is trusted JavaScript running inside Apollo. It can run programs with your environment, fetch URLs and read files.
The built-in file API limits writes to the app home, but a mod can run a program to write elsewhere. That is not a security boundary.
Mods can also run programs on connected machines.

There is no permission prompt for each program or network request. Read a mod before installing it, and treat it like a shell script you would run yourself.
Layouts can load mods. Check those references too.

## Project mods

A local Git repository can offer views from `.apollo/mods/<name>/` in its main checkout, also while you work in a linked worktree. Review all of them before you accept. They have the same access as your own mods.
Remote and WSL terminals don't offer project mods.

- **Before you accept:** Apollo reads up to 1,024 entries, 16 levels and 16 MiB, rejects links, and records a SHA-256 hash of the files. Nothing from the repository runs.
- **When you accept:** Apollo copies those files to `mods/.projects/` in the app home. Only the copies run. Link handlers in them are off.
- **When the files change:** Apollo asks again, also when some are removed. **Not now** keeps the version you accepted.
- **When you go to another project:** its palette entries and floating views are hidden. Hidden views keep their state and can still run code.

`project-mods.json` in the app home records the checkout path, what you accepted, the installed names and hashes, and the last version you declined. Copies you edited stay on disk when they are replaced.

## What stays on disk

The default app home is `~/.config/apollo-app`, including on macOS and Windows (under your user home).
`XDG_CONFIG_HOME` changes the config root. `APOLLO_APP_HOME` selects an app home directly and takes precedence.

This folder holds your settings, keys, layouts, mods, generated agent guide and API types.
It also holds mod data, shared state, window positions, this screen's focus and zoom, the last version that ran, and telemetry while enabled.
Mods may store sensitive data here. Apollo does not encrypt this folder.
The [installed guide's file map](https://github.com/ForYouzi/apollo-app/blob/main/defaults/AGENTS.md#the-files) explains the files.

Spaces, tabs and splits are stored in each machine's core document, not in the app home.
Terminals and their output belong to [apollo-core](https://github.com/ForYouzi/apollo-core).
Removing the app home does not stop the core or erase its data.

The app exposes a local control socket in its home so agents can inspect and drive the window.
Treat access to that home as access to the window and its commands.
Remote connections use SSH through the core.

## Passwords for other machines

Apollo asks for a password, a key passphrase, a PIN or a code only when SSH waits for one. The answer goes to SSH in a hidden terminal on your computer. Apollo does not save it, log it or put it on a command line.

A machine cannot pose as your computer. Apollo asks for a key passphrase, or to trust a new machine, only when no text from the machine is around the question. Any other question stays in the terminal, for you to read and answer.

If a machine's identity has changed, Apollo does not connect and offers no button to accept it.
SSH keeps a login open for 10 minutes after its last use. A key in your SSH agent avoids typing a password again.

## Updates and signing

Apollo never updates itself, in release builds or source builds. Download new versions from [Apollo's releases](https://github.com/ForYouzi/apollo-app/releases); each release lists SHA-256 checksums in `SHA256SUMS`.
A checksum published beside the download detects a damaged file; it is not an independent signature.

Release builds check GitHub for newer Apollo releases. The shared `updates` modes `"auto"` and `"notify"` both check hourly and only notify you. `"off"` leaves manual checks available. `APOLLO_APP_NO_UPDATE=1` disables in-app checks and updates, including apollo-core updates. On macOS, Finder and Dock launches don't inherit shell environment variables; use `"updates": "off"` in `settings.json` to disable background checks.

apollo-core updates separately. Release builds check `https://releases.herdr.dev` for a newer core of the same generation, and Settings → Updates installs it with the core's own updater (`apc update`). A core a package manager owns is left to that package manager.

The [release notes](https://github.com/ForYouzi/apollo-app/releases) say whether the macOS builds are ad-hoc signed, signed with a Developer ID, or also notarized. Windows builds are not signed.
Do not assume a download is notarized or certificate-signed.

## Telemetry

Apollo does not collect or send usage data: no build sets `APOLLO_APP_RELEASE`, so the app has no report endpoint, and without one it keeps no usage report at all.
Apollo shares its home with Apollo, and it never writes, reads or deletes the `telemetry` folder there; Apollo's own reports stay Apollo's.
**Settings → Privacy** says "Off: Apollo collects no usage data." whatever the setting says.
Only if you point `APOLLO_TELEMETRY_URL` at a server does the app collect a small daily usage report, as below, and send it there.
Reports include app and core versions, OS and architecture, bucketed usage time and counts, known agent names, built-in layout names, mod counts, app command names, and fixed event counters.
Custom layout names become `custom`; custom mod names are not sent.
Terminal text, prompts, file contents, folder paths and free-text names are not included.

With `APOLLO_TELEMETRY_URL` set, turn it off in **Settings → Privacy**, or set this field in your existing `settings.json`:

```json
{
  "telemetry": false
}
```

Turning it off deletes the local install ID and unsent reports.
For one run, set `DO_NOT_TRACK=1` or `APOLLO_TELEMETRY=0`. CI environments disable collection too.

Telemetry being off does not stop update checks, mod network requests or feedback you choose to send.
Feedback is drafted for you to review and send, not sent silently.

[Home](Home) · [简体中文](Security-and-Privacy-zh-CN)
