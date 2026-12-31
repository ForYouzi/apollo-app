// Windows: a window app, but tests inherit Cargo's console for their child processes.
#![cfg_attr(all(windows, not(test)), windows_subsystem = "windows")]

mod alert;
mod badge;
mod bench;
mod brand;
mod check;
mod commands;
mod completion;
mod control;
mod core_bin;
mod files;
mod github_mods;
mod apc;
mod history;
mod hooks;
mod import;
mod install_folder;
mod integration;
mod keys;
mod layout;
mod layout_sync;
mod links;
mod logs;
mod model;
mod mirror;
mod mirror_sync;
mod place;
mod persist;
#[cfg(any(target_os = "macos", test))]
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
mod macos;
#[cfg(target_os = "macos")]
mod macos_check;
mod mods;
mod mod_files;
mod names;
#[cfg(test)]
mod on_core;
mod programs;
mod project_mods;
mod remote_shell;
mod report;
mod resume;
mod settings;
mod setup;
mod shared;
mod sound;
mod spawn;
mod sprites;
mod terminal;
mod typing;
mod update;
mod update_notes;
mod vt;
mod win32_keys;
mod window;
mod worktree;
mod wsl;

use gpui::*;

const HELP: &str = concat!("\
apollo-app: the ", brand::name!(), " desktop app. With no arguments it opens the window.

Usage:
  apollo-app                        open the window
  apollo-app ls                     spaces, their tabs and terminals, in the open window
                                    --space <id or name>: only that one; --mine: the one your
                                    terminal is in; --table: a line for each terminal
  apollo-app do <command> [args]    run a command: --name api --argv '[\"pi\"]', or one JSON object
  apollo-app commands               every command, its arguments, what it does
                                    --schema: their types and answers, as JSON Schema
  apollo-app status                 what the window shows, and any errors
  apollo-app shot [file.png]        save the current window frame (default: apollo-shot.png)
  apollo-app check <mod folder>     load a mod once and report what's wrong
  apollo-app check-settings         say what is wrong in settings, keys, programs, themes and layouts
  apollo-app report                 versions, system and counts for a report about a bug, nothing private
  apollo-app mod install <owner/repo[@tag]>   a mod from GitHub: says what it is, asks, checks it
  apollo-app mod update|remove|list     the mods that came from GitHub (--yes: don't ask)
  apollo-app integration install|uninstall <agent>   the hook that brings an agent back in its conversation
  apollo-app integration update|status       every hook; --machine <name>: those on another machine
  apollo-app import <folder>       bring settings, keys, layouts, themes and mods from another home, once
  apollo-app completion <shell>     a script that completes these in zsh, bash, fish or powershell
  apollo-app --skill                Agent Skill: driving the window, and where apc fits
  apollo-app --version

The terminals run in apollo-core (`apc`), which keeps them alive when the
window closes. `apc --help`: start, read, wait on and talk to terminals and
agents. The app shows them and arranges them in spaces and tabs.

Home: ~/.config/apollo-app (APOLLO_APP_HOME picks another).
");

/// The folder tests put their scratch data in: `APOLLO_TEST_TMPDIR` if set, else /var/tmp.
#[cfg(test)]
fn test_tmp() -> std::path::PathBuf {
    let folder = std::env::var_os("APOLLO_TEST_TMPDIR").unwrap_or_else(|| "/var/tmp".into());
    // With its drive on Windows: Git's own shell has another /var/tmp.
    std::path::absolute(folder).unwrap()
}

/// A Windows window app has no console: answers to `apollo-app ls` and the
/// like go to the terminal it was started from. Output already piped (agents,
/// scripts) keeps its pipes.
#[cfg(windows)]
fn attach_console() {
    use windows_sys::Win32::System::Console::{ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE};
    // Attaching would point the output at the console instead of the pipe or file.
    let out = unsafe { GetStdHandle(STD_OUTPUT_HANDLE) };
    if out.is_null() || out == windows_sys::Win32::Foundation::INVALID_HANDLE_VALUE {
        unsafe { AttachConsole(ATTACH_PARENT_PROCESS) };
    }
}

fn link_check_path(args: &[String]) -> Option<&std::path::Path> {
    let mut paths = args.iter().filter(|arg| !matches!(arg.as_str(), "--print-spec"));
    let path = paths.next()?;
    (!path.starts_with('-') && paths.next().is_none()).then(|| std::path::Path::new(path))
}

/// A check runs real mod operations: with the window's core, never another program called `apc`.
fn prepare_check() -> Result<(), String> {
    if std::env::var_os(mods::HELD).is_some() {
        core_bin::use_none();
        return Ok(());
    }
    let choices = settings::load_connection_choices().unwrap_or_default();
    wsl::init(choices.wsl);
    match (core_bin::find(choices.core.as_deref())?, wsl::active()) {
        (Some(bin), _) => core_bin::use_core(bin),
        (None, Some(distro)) => return Err(format!("No guest apollo-core found in WSL ({distro}); install it in Setup before checking mods.")),
        (None, None) => core_bin::use_none(),
    }
    Ok(())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    #[cfg(target_os = "macos")]
    macos_check::startup(&args);
    #[cfg(windows)]
    if args.len() > 1 {
        attach_console();
    }
    // `apollo-app check <mod>` / `apollo-app types <mod>`: gpui-shell's own checker, with Apollo's module installed.
    if matches!(args.get(1).map(String::as_str), Some("check" | "types")) {
        if args[1] == "check" && let Err(error) = prepare_check() {
            eprintln!("apollo-app check: {error}");
            std::process::exit(1);
        }
        mods::install_check_policy();
        if args[1] == "check" && let Some(path) = link_check_path(&args[2..]) {
            let dir = if path.is_file() { path.parent().unwrap_or(path) } else { path };
            if let Err(error) = hooks::check(dir) {
                eprintln!("apollo-app check: {error}");
                std::process::exit(1);
            }
            match mods::check_link_mod(dir) {
                Ok(true) if dir.join("link.js").is_file() && !dir.join("main.js").is_file() => {
                    println!("check passed: {}", dir.display());
                    return;
                }
                Ok(_) => {}
                Err(error) => {
                    eprintln!("apollo-app check: {error:#}");
                    std::process::exit(1);
                }
            }
        }
        apollo_shell::host::main();
        return;
    }
    if matches!(args.get(1).map(String::as_str), Some("do" | "status" | "ls" | "commands" | "shot")) {
        std::process::exit(control::client(&args[1..]));
    }
    if args.get(1).is_some_and(|a| a == "import") {
        std::process::exit(import::run(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "check-settings") {
        std::process::exit(check::run(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "report") {
        std::process::exit(report::run(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "completion") {
        std::process::exit(completion::run(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "integration") {
        std::process::exit(integration::run(&args[2..]));
    }
    if args.get(1).is_some_and(|a| a == "mod") {
        std::process::exit(github_mods::run(&args[2..]));
    }
    // Anything else from a shell answers in the shell; only a bare launch opens the window.
    match args.get(1).map(String::as_str) {
        // Already open on this home: that window comes to the front.
        None if control::raise_running() => return,
        None => {}
        Some("-h" | "--help" | "help") => return print!("{HELP}"),
        Some("--skill") => return print!("{}", include_str!("SKILL.md")),
        Some("-V" | "--version" | "version") => return println!("apollo-app {}", env!("CARGO_PKG_VERSION")),
        Some(other) => {
            eprint!("apollo-app: unknown argument {other:?}\n\n{HELP}");
            std::process::exit(2);
        }
    }

    logs::start();
    #[cfg(target_os = "macos")]
    core_bin::fill_path();
    install_folder::leave();
    // A first start sizes the app to the screen and the system's text size.
    let fresh = !settings::path().exists();
    let person = settings::load_person();
    logs::set_level(settings::log_setting(&person));
    logs::info!("started, {} {}", brand::NAME, env!("CARGO_PKG_VERSION"));
    update::set_mode(settings::updates_setting(&person).unwrap_or_default());

    // The core people installed; without one, the setup screen installs it.
    let choices = settings::load_connection_choices().unwrap_or_default();
    wsl::init(choices.wsl);
    let core: Result<std::sync::Arc<apc::Core>, setup::Need> = match core_bin::find(choices.core.as_deref()) {
        Err(error) => {
            logs::error!("cannot look for apollo-core: the window says why");
            Err(setup::Need::Connect(error))
        }
        Ok(None) => {
            logs::info!("there is no apollo-core yet");
            Err(setup::Need::Install)
        }
        Ok(Some(bin)) => {
            core_bin::use_core(bin);
            match apc::Core::connect() {
                // One that can't serve this app gets the screen that fixes it.
                Ok(core) => apc::check(&core.hello).map(|()| core).map_err(|why| {
                    logs::error!("the apollo-core that runs cannot serve this app");
                    setup::Need::Fix(why)
                }),
                Err(e) => {
                    logs::error!("cannot connect to apollo-core: {}", logs::why(e.as_ref()));
                    Err(setup::Need::connection(e))
                }
            }
        }
    };
    #[cfg(target_os = "macos")]
    core_bin::install_cli_link();
    update::start();
    bench::start();
    if let Err(e) = mods::write_workspace() {
        logs::error!("cannot write the app's own files in {}: {}", mods::app_dir().display(), logs::why(&e));
    }

    gpui_platform::application()
        // Mods run programs already; the user's own links (dotfiles, Nix) may point out.
        .with_assets(apollo_shell::AppAssets::new(mods::app_dir()).following_links())
        .run(move |cx| {
            cx.set_app_identity(brand::BUNDLE_ID, brand::NAME);
            #[cfg(windows)]
            brand::forget_old_id();
            let fonts = settings::BUNDLED_FONTS.iter().map(|f| std::borrow::Cow::Borrowed(*f)).collect();
            if cx.text_system().add_fonts(fonts).is_err() {
                logs::error!("cannot load the fonts that come with the app");
            }
            settings::note_fonts(cx.text_system().all_font_names());
            settings::load_home_fonts(cx);
            mods::init(cx);
            cx.on_app_quit(|cx| {
                if let Some(active) = wsl::active()
                    && settings::load_connection_choices().is_ok_and(|choices| choices.wsl.as_deref() != Some(active))
                {
                    wsl::keep_awake(false);
                }
                let deadline = std::time::Instant::now() + std::time::Duration::from_millis(250);
                // Where the window was, for the next start (a quit never asks the window).
                for w in cx.windows() {
                    if let Some(w) = w.downcast::<window::AppWindow>() {
                        let _ = w.update(cx, |this, window, cx| {
                            this.drain_documents(window, cx);
                            this.close_mods_now(deadline, window, cx);
                            place::save(window, cx);
                        });
                    }
                }
                mods::finish_shared();
                logs::info!("ended: it was quit");
                async {}
            })
            .detach();
            #[cfg(target_os = "macos")]
            macos::init(cx);
            window::follow_notification_clicks(cx);
            if fresh {
                let width = cx.primary_display().map(|d| f32::from(d.bounds().size.width));
                let zoom = settings::first_zoom(width);
                if zoom != 1.0 {
                    let _ = settings::change_person(|person| person.zoom = zoom);
                }
            }
            let requests = mods::install_policy();
            if let Some(tx) = mods::request_sender() {
                control::listen(tx);
            }
            match core {
                Ok(core) => open_main(core, requests, cx),
                Err(need) => setup::open(need, requests, cx),
            }
            logs::opened();
        });
}

/// The main window, on a connected core.
pub fn open_main(core: std::sync::Arc<apc::Core>, requests: async_channel::Receiver<mods::Request>, cx: &mut App) {
            let (window_bounds, display_id) = place::initial(cx);
            let options = WindowOptions {
                window_bounds: Some(window_bounds),
                display_id,
                // macOS: always see-through, so a layout can draw its own title bar
                // live; the app drags the window (window/titlebar.rs).
                titlebar: Some(TitlebarOptions {
                    title: Some(crate::brand::NAME.into()),
                    // Windows: hidden for good (it can't change live); the app draws it.
                    appears_transparent: cfg!(any(target_os = "macos", windows)),
                    traffic_light_position: cfg!(target_os = "macos").then(|| point(px(12.0), px(7.0))),
                }),
                app_owns_titlebar_drag: cfg!(target_os = "macos"),
                // Linux: open with the title bar the shipped layouts draw. Turning the
                // system's off on the first render, while KWin maps the window, shrinks
                // it to 20x20; turning it on later (a "system" layout) is fine.
                window_decorations: Some(WindowDecorations::Client),
                // Apollo Dev and other side-by-side builds get their own dock icon.
                app_id: Some(std::env::var("APOLLO_APP_ID").ok().filter(|s| !s.is_empty()).unwrap_or_else(|| crate::brand::APP_ID.into())),
                ..Default::default()
            };
            cx.open_window(options, |window, cx| cx.new(|cx| window::AppWindow::new(core, requests, window, cx)))
                .expect(concat!("cannot open the ", brand::name!(), " window"));
            cx.activate(true);
}
