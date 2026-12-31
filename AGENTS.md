# Apollo

Apollo is a native GPUI desktop app for terminals and coding agents. It runs
its terminals in [apollo-core](https://github.com/apollo-dev-tools/apollo-core). It
began as a fork (see `NOTICE`), and the two projects are separate now: a fix
from there is ported by hand, never merged.

If AGENTS.local.md exists, read it too: the maintainer's local rules.

## Names

There is one name. The command is `apollo-app` on every system, the settings
home is `~/.config/apollo-app` (`APOLLO_APP_HOME` picks another), the
variables are `APOLLO_*`, mods import from `"apollo"`, and labels are
`apollo.*`. The core is `apollo-core`, `apc` for short. Labels are shared with Apollo TUI, so
their meaning and spelling change in both or not at all.
`scripts/check-name` fails when an old name shows up anywhere but in the places
it lists, or the GitHub account from before `apollo-dev-tools` anywhere.

The brand (name, bundle id, icon, executable) lives in `src/brand.rs`;
`scripts/brand-plist` renders the macOS Info.plist from
`packaging/Info.plist.in`. The macOS icon is `assets/icons/Apollo.icon` (Icon
Composer), compiled into the committed `assets/icons/Assets.car` by
`scripts/mac-icon`; its Dark look keeps the yellow. Rerun the script after
editing the icon. The agents' icons (`defaults/icons/`)
are apollo-tui's glyphs, in the brand's color where it has one (`tint: false` in `defaults/programs.json`).

Apollo never updates itself (`src/update.rs`). Release builds (`APOLLO_RELEASE`
set at build time) check GitHub for new Apollo releases. `app.download_update`
and `app.update` only open the GitHub Releases page. `app.restart` just
relaunches Apollo. The shared `updates` modes `auto` and `notify` both notify
only; `off` leaves manual checks. Only apollo-core can be updated in place.
`APOLLO_APP_NO_UPDATE=1` disables checks and updates.

## Compatibility

Preserve compatibility with installed user data in `~/.config/apollo-app`, and
with layout documents and labels in core that other Apollo windows wrote.
Apollo works with apollo-core `distribution/core-version` or newer of the same
generation, and with no other core.

The mod API (`gpui-kit.d.ts` and `defaults/apollo.d.ts`) is locked in `api/`
and `api/released/`. Run `just api-update` after additions so they appear in
the PR diff. Breaking changes fail the TypeScript compatibility check and
need the maintainer's approval before `just api-bless`.

## The app's core stays small

The app's core (the model, machine layout documents, commands, and shared
mod APIs) stays small; everything else is mods. Before adding to it, ask:

1. Does the app itself act on it (it changes what the app does, not only
   how something looks)?
2. Can only the app see it (e.g. a change that happens while no mod is
   watching)?
3. Can mods not do it correctly, even with care?

If all three are no, it belongs in mods.

`apollo-app --skill` prints the window manual in `src/SKILL.md`.
Keep it current when changing agent-facing behavior.

## The guide users' agents read

`defaults/AGENTS.md` is written into every user's `~/.config/apollo-app` on
every start: it's how their agents learn what the app can do. A change to
what users or agents can do (a command, a setting, a layout or mod
feature, a file) updates it in the same commit. `cargo test` checks that it
names every command and settings.json key; the rest is on you. The `.d.ts`
files are the full API.

## What ships in the box

`defaults/` is built into the app: mods, `layouts/*.json`, `keys.json`
(Linux, Windows) and `keys.macos.json` (Mac). Shipped layouts and mods are
replaced on start; edited versions are moved to personal copies. `keys.json`
is installed when missing; files matching an earlier shipped original
byte-for-byte are upgraded. Edited keys files are never replaced. Keep
release originals in `src/keys/shipped/` when changing defaults.

## Logs

`src/logs.rs` is the one place that writes the app's log; a test fails when code goes
around it. `logs::error!`, `info!` and `debug!`, no other levels. Write in our own words, with
`logs::why` for an error: never a text that came from a person, a program, a server or a mod.
Something that repeats goes through `logs::failing`. The mod runtime
(`crates/apollo-shell`) reports with the macros of its `logs.rs`: what comes after the `;` is
for `apollo-app check`, not for the log.

## Platform differences

Gate per OS only where the OS really behaves differently. A one-line
`cfg!(windows)` next to the quirk is fine, with a comment saying why; anything
bigger goes behind one small module per concern. Give the quirk a test on its
platform and keep the other platforms' behavior unchanged (and tested).

## Building and testing

Clone with submodules. Use Rust 1.101.0 and Zig 0.16.0 (the versions in
`rust-toolchain.toml` and `.github/workflows/ci.yml`; set `ZIG` if `zig` is not on PATH).

- `just build`, `just test`, `just check`. The full test recipes (including
  `just pre-release`) are for humans, not agent sessions.
- In agent sessions run `cargo test --locked --bins` plus the non-screenshot
  `--test` targets. For the mod runtime in `crates/apollo-shell`, run
  `cargo test --locked -p apollo-shell --lib`. Never run `shot_pixels` (or a
  bare `cargo test`, which includes it) in an agent session: it opens windows.
- Nothing stays that nothing uses: after a build,
  `python3 scripts/dead-code.py test --locked -p apollo-app --bins --no-run`
  lists unused Rust of our crates (public items too) and unused dependencies,
  and `bun test scripts/unused.test.ts` the same for the shipped mods and the runtime's script. What
  only tests need is behind `#[cfg(test)]`, what one system needs behind its
  `cfg`: CI runs both on each system.
- Tests named `..._on_a_real_core` do nothing by themselves. `scripts/on-core
  <test program> [test]` runs each on an apollo-core in folders and a session of
  its own; `APC_BIN` is the folder with `apollo-core` and `apc`. CI runs them on Linux
  and on Windows, there without administrator rights. The few that Windows can't
  do are in `scripts/not-on-windows.txt`, each with its reason. A program that a
  test starts comes from `src/on_core.rs`, which has it for each system.
- Only on GitHub's machines: `scripts/on-wsl` (the app on a real WSL, in the Windows job of ci.yml)
  and `scripts/on-app` (the packaged app as a process on a Mac, in mac-app.yml: for a release's
  tag or by hand, `gh workflow run mac-app.yml --ref <branch>`; no pull request waits for it).
- `bun test scripts/docs.test.ts` and `bun scripts/docs.ts check` check the
  docs; `just docs-generate` refreshes `wiki/Commands*.md` from `src/commands.rs`.
- When dependencies or bundled assets change, run `just notices`.

Never launch the app in an agent session: no `cargo run`, no bare
`target/*/apollo-app`, no `open`. Subcommands and `--help`/`--version` only
talk; run them with `APOLLO_APP_HOME` pointing at a scratch folder
(`APOLLO_APP_HOME=$(mktemp -d) target/debug/apollo-app --version`). Never stop,
signal or restart the person's app or core.

`scripts/package` builds a release zip into `dist/` (macOS: ad-hoc signed
`Apollo.app` unless `APPLE_CERTIFICATE_P12` is set, then notarized and
stapled when `APPLE_API_KEY`, `APPLE_API_KEY_ID` and `APPLE_API_ISSUER` are
set; Windows: an `apollo-app` folder). The release workflow passes these from
the repository's secrets of the same names; the release notes say which
signing a release got. `scripts/install-macos` writes `~/Applications/Apollo.app`;
don't run it in agent sessions.

## Documentation

`wiki/` is the only documentation, and it describes the current version only:
no history, no changelog, no plans. What a release changed is on its page on GitHub, which
`scripts/release-notes` writes.

Each page has an English `<Page>.md` and a Simplified Chinese `<Page>-zh-CN.md`
with the same headings and facts, linked to each other and listed in
`wiki/_Sidebar.md`. Change both in the same commit. The Chinese text of a command
description is in `scripts/commands-zh-CN.json`; `bun scripts/docs.ts check`
fails when one is missing.

## Contributing

Always milestone, then issue, then pull request:

1. Every change has an issue, and every issue a milestone. A milestone is called `vX.Y.Z` and
   nothing else. Search first; open what is missing before the work.
2. Work on a branch and open a pull request into `main`. It links its issues, each with
   `Fixes #n` at the top of its text; one pull request can resolve several. One without an issue
   is not opened and not merged. Look at the links again right before the merge
   (`gh pr view <n> --json closingIssuesReferences`), and after it that the issues are closed.
3. Merge when every check passes on the exact commit. Never go around a failing check. The tests
   on a Mac (`mac-tests`) are the exception: GitHub has too few Macs, so nothing waits for them.
   The whole suite on the maintainer's Mac on that same commit counts, and the pull request says
   so in one line. A `mac-tests` that ran and failed is looked at first. A release still builds,
   signs and tries the Mac package on GitHub, and publishes nothing without it.
4. Merge with a squash whose message is written by hand (`gh pr merge <n> --squash --subject …
   --body-file …`). GitHub would copy every commit message into it, and `[skip ci]` anywhere in
   it stops CI and the Wiki on `main`, and the release for a tag on that commit.

CI and release jobs run on the newest image of each system: `ubuntu-latest`, `macos-latest`,
`windows-latest`, and `ubuntu-26.04-arm` where ARM Linux is needed, since that has no such name.
A newer push cancels the run before it. Push what is ready at once; only the run of the commit that
is to be merged is waited for, and what is merged needs one complete run.
What people download still runs on older systems: the release checks that the Mac program starts
from macOS 11.

Commit messages: lowercase conventional commits (`feat:`, `fix:`, `ci:`,
`build:`, `chore:`, `docs:`).

## Releases

Bump `version` in Cargo.toml and Cargo.lock. Write what is new for people into
`distribution/whats-new.md`, about this release only, with its tag on the first line; the rest of the
page comes from the milestone and the commits (`scripts/release-notes`, the same parts as in core and TUI). Run `just api-bless`
and commit the updated `api/released/` compatibility floor with the release.
Settings shows the version, so draw the pictures of `README.md` again after the bump:
`scripts/look <test program> assets/screenshots` (it opens no window).
Every picture in the docs has "Rec Mono St.Helens" for code and "Rec Sans Mt.Baker" for the
rest, so both have to be installed. The app's own defaults are other fonts.
For a manual release on Unix, run `just pre-release` before tagging; it fails if `api/released/`
is behind `api/` or the API changes are uncommitted. Then push the tag
`v<version>` on a `main` commit whose ci passed. Only that tag push runs
`.github/workflows/release.yml`: it checks the tag matches Cargo.toml and is
on `main`, waits for that commit's ci, builds zips for macOS on Apple silicon
and Windows (none for Intel Macs), and publishes them with `SHA256SUMS` to the GitHub
release (a tag with a `-`, like `v0.0.3-rc.1`, is a prerelease).

`scripts/publish` does that last step: a draft, each file alone and tried again, everything
downloaded and compared, and only then public. When GitHub has no Mac and the maintainer says so,
the Mac package can come from the maintainer's Mac: build it with `scripts/package` from a clean
checkout of the tag, run the checks of release.yml on it, take the Windows zip from the run
(`gh run download <run> -n windows-x86_64`), cancel that run, and give both to
`scripts/publish <tag> <folder> <text>`, with the text of `scripts/release-notes <tag>`, changed to say
where the Mac package was built.
