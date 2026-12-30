//! `apollo-app check <directory>` and `apollo-app types <directory>`: what an author runs on a mod.
//!
//! It parses the command line, installs a log sink, builds one runtime and checks the mod in one
//! hidden window. Every decision that outlives a single invocation lives in the library instead.

use std::{
    fmt::{self, Write as _},
    path::{Path, PathBuf},
};

use crate::{AppAssets, Capabilities, ShellRuntime};
use gpui::{App, AppContext as _, Bounds, WindowBounds, WindowOptions, px, size};
use tracing::{
    Event, Level, Metadata, Subscriber,
    field::{Field, Visit},
    level_filters::LevelFilter,
    span,
};

/// The name this command answers with.
const NAME: &str = "gpui-shell";

/// The entry file an application directory must contain. Duplicated from the
/// engine because the host resolves the application root itself: it needs the
/// resolved directory before any script is loaded.
const ENTRY: &str = "main.js";

/// The exit code for a command line this binary could not act on. Distinct from
/// 1, which is a runtime that failed to start.
const EXIT_USAGE: i32 = 2;

/// Answers the command line of this process.
pub fn main() {
    match parse(std::env::args().skip(1)) {
        Ok(Invocation::Types(directory)) => {
            // The root always, whether or not anything there imports the module:
            // this command was asked for explicitly, and an empty directory is a
            // reasonable place to start an application. Every other directory
            // that imports `gpui-kit` comes along with it.
            if let Err(error) = crate::typings::write_application(&directory) {
                eprintln!("{NAME}: {error}");
                std::process::exit(1);
            }
        }
        Ok(Invocation::Check(arguments)) => {
            // A check reports diagnostics, not progress, so only warnings and
            // errors reach the terminal. The runtime reports script errors,
            // unhandled promise rejections and illegal-phase calls through
            // `tracing`: without a subscriber they are discarded silently.
            install_log_sink(Level::WARN);
            check(arguments);
        }
        Ok(Invocation::Print(text)) => println!("{text}"),
        Err(message) => {
            eprintln!("{NAME}: {message}");
            eprintln!("Try `{NAME} --help` for the accepted arguments.");
            std::process::exit(EXIT_USAGE);
        }
    }
}

// ---------------------------------------------------------------------------
// Command line
// ---------------------------------------------------------------------------

/// What a successfully parsed command line asks the host to do.
///
/// `--help` and `--version` answer without starting a runtime, so they are an
/// outcome of their own.
#[derive(Debug, PartialEq, Eq)]
enum Invocation {
    /// Load and render once, report, and exit with a status.
    Check(CheckArguments),
    /// Write TypeScript declarations next to an application.
    Types(PathBuf),
    /// Text for stdout, followed by a successful exit.
    Print(String),
}

/// Parses the arguments after the program name.
///
/// Hand-rolled because the whole surface is a few flags and one path: a parser
/// dependency would be larger than the thing it parses. The error is the exact
/// sentence printed to stderr, so the caller decides nothing about wording.
fn parse(arguments: impl IntoIterator<Item = String>) -> Result<Invocation, String> {
    let arguments: Vec<String> = arguments.into_iter().collect();

    // Answered before anything else can fail. A caller who mistyped one flag is
    // exactly the caller who needs `--help` to still work.
    if arguments.iter().any(|it| it == "--help" || it == "-h") {
        return Ok(Invocation::Print(help()));
    }
    if arguments.iter().any(|it| it == "--version" || it == "-V") {
        return Ok(Invocation::Print(version()));
    }

    let mut directory: Option<PathBuf> = None;
    let mut check = false;
    let mut types = false;
    let mut print_spec = false;

    for argument in arguments {
        match argument.as_str() {
            // A subcommand rather than a flag, because it does something else
            // entirely: it never shows a window and it exits with a status.
            "check" if directory.is_none() && !check && !types => check = true,
            "types" if directory.is_none() && !check && !types => types = true,
            "--print-spec" => print_spec = true,
            // A path is never mistaken for a flag, and an unknown flag is never
            // mistaken for a path: silently treating a mistyped `--print-spec` as a
            // directory would report a missing entry file instead of the typo.
            other if other.starts_with('-') => {
                return Err(format!("unknown flag `{other}`"));
            }
            other if directory.is_none() => directory = Some(PathBuf::from(other)),
            other => {
                return Err(format!(
                    "unexpected argument `{other}`; {NAME} takes one application directory"
                ));
            }
        }
    }

    let Some(directory) = directory else {
        return Err("expected an application directory".to_owned());
    };

    if check {
        return Ok(Invocation::Check(CheckArguments {
            directory,
            print_spec,
        }));
    }

    if types {
        return Ok(Invocation::Types(directory));
    }

    Err("expected `check` or `types` before the directory".to_owned())
}

/// What `check` was asked to do.
#[derive(Debug, PartialEq, Eq)]
struct CheckArguments {
    directory: PathBuf,
    print_spec: bool,
}

/// One line per flag, no decoration — the tone the repository's documentation
/// uses everywhere else.
fn help() -> String {
    format!(
        "\
{version}

Usage: {NAME} check <directory> [--print-spec]
       {NAME} types <directory>

Arguments:
  <directory>  The application root, or the {ENTRY} inside it.

Commands:
  types        Write gpui-kit.d.ts next to the application, so an editor — or a
               model writing the code — sees the whole API and catches a
               mistyped style method before it runs.
  check        Load the application, build its description, and materialize its
               eager native elements in a hidden window. Exit 0 on success or
               1 on load or render errors.
               Does not check layout, paint, deferred slots, nested view renders,
               or later interaction and asynchronous states.

Options:
  --print-spec With check, also print the element description that was built.
  --help       Print this message and exit.
  --version    Print the version and exit.",
        version = version()
    )
}

fn version() -> String {
    format!("{NAME} {}", env!("CARGO_PKG_VERSION"))
}

// ---------------------------------------------------------------------------
// The host
// ---------------------------------------------------------------------------

/// Checks the application description and eager native materialization in a
/// hidden window. This does not draw or validate a complete frame.
fn check(arguments: CheckArguments) -> ! {
    let directory = arguments.directory.clone();

    // Assets are served from the application directory, so the source has to be
    // installed on the `Application` before the loop starts. Resolving the root
    // here rather than inside the loop is what makes that possible; a path that
    // does not resolve falls back to the argument and fails later with the
    // message that explains why.
    let asset_root = crate::runtime::resolve_app_root(&arguments.directory, ENTRY)
        .unwrap_or_else(|_| arguments.directory.clone());

    gpui_platform::application()
        // APOLLO: checks need a hidden native window, not a Dock/LaunchServices
        // foreground app. Apply this before AppKit's run loop, not in its callback.
        .with_activation_policy(gpui::ActivationPolicy::Prohibited)
        .with_assets(AppAssets::new(asset_root))
        .run(move |cx| {
            let mut outcome = CheckOutcome::default();
            crate::init(cx);
            install_palette(cx);

            let runtime = match ShellRuntime::new(cx) {
                Ok(runtime) => runtime,
                Err(error) => {
                    outcome.fail(format!("{error:#}"));
                    outcome.exit(&directory);
                }
            };

            let root = match crate::runtime::resolve_app_root(&arguments.directory, ENTRY) {
                Ok(root) => root,
                Err(error) => {
                    outcome.fail(format!("{error:#}"));
                    outcome.exit(&directory);
                }
            };

            let manifest = match read_local_manifest(&root) {
                Ok(manifest) => manifest,
                Err(error) => {
                    outcome.fail(error);
                    outcome.exit(&directory);
                }
            };
            grant_local_access(&root, manifest.as_ref());

            let options = hidden_window_options(cx);
            let result = cx.open_window(options, |_, cx| cx.new(|_| gpui::Empty)).and_then(|window| {
                window.update(cx, |_, window, cx| runtime.check(&root, window, cx))?
            });
            match result {
                Ok(spec) => outcome.succeed(spec, arguments.print_spec),
                Err(error) => outcome.fail(format!("{error:#}")),
            }

            // Reporting and exiting happen here rather than after `run` returns:
            // an application loop that has opened a window does not unwind just
            // because nothing is shown, and a check that never terminates is worse
            // than one that reports nothing.
            outcome.exit(&directory);
        });

    unreachable!("the check exits from inside the application loop")
}

/// A window is needed to render, but nothing should appear on screen for a
/// check: it runs in editors, in CI, and in an agent's loop.
fn hidden_window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        show: false,
        focus: false,
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(320.), px(240.)),
            cx,
        ))),
        ..Default::default()
    }
}

/// What the check found. Defaults to "nothing ran", which is itself a failure:
/// a check that silently does nothing must not report success.
#[derive(Default)]
struct CheckOutcome {
    error: Option<String>,
    spec: Option<String>,
    ran: bool,
}

impl CheckOutcome {
    // Quitting GPUI can terminate the native process with status zero before
    // the application loop returns, including failures before a window opens.
    fn exit(&self, directory: &Path) -> ! {
        self.report(directory);
        std::process::exit(self.status());
    }

    fn fail(&mut self, error: String) {
        self.ran = true;
        self.error = Some(error);
    }

    fn succeed(&mut self, spec: String, keep: bool) {
        self.ran = true;
        if keep {
            self.spec = Some(spec);
        }
    }

    fn status(&self) -> i32 {
        if self.ran && self.error.is_none() {
            0
        } else {
            1
        }
    }

    fn report(&self, directory: &Path) {
        match &self.error {
            Some(error) => {
                eprintln!("{error}");
                eprintln!("\ncheck failed: {}", directory.display());
            }
            None if !self.ran => {
                eprintln!("check did not run: the window never opened");
            }
            None => {
                if let Some(spec) = &self.spec {
                    println!("{spec}");
                }
                println!("check passed: {}", directory.display());
            }
        }
    }
}

/// Installs the storage location and the capability grant for a local run.
fn grant_local_access(root: &Path, manifest: Option<&crate::plugin::PluginManifest>) {
    // A directory this command was pointed at has no name of its own, so its
    // path is its identity — which is right while someone is editing it, and is
    // exactly what an installed application should not do. An installed one
    // passes its own bundle id.
    let id = crate::bundle_id_for_path(root);
    let store = match crate::set_bundle_id(&id) {
        Ok(store) => store,
        Err(error) => {
            tracing::warn!("storage is unavailable: {error}");
            return;
        }
    };

    if let Err(error) = std::fs::create_dir_all(&store) {
        tracing::warn!(
            "storage is unavailable: cannot create {}: {error}",
            store.display()
        );
        return;
    }

    crate::set_capabilities(local_capabilities(root, &store, manifest));
    tracing::debug!("storage: {}", store.display());
}

/// The palette this command ships.
///
/// It lives with the binary rather than with the runtime because a palette is a
/// product decision: `gpui-shell` the command is an application and gets to
/// have a look, while `gpui_shell` the library must not decide how everything
/// built on it appears. An embedder installs its own the same way.
const PALETTE: &str = include_str!("default-tokens.json");

#[derive(serde::Deserialize)]
struct CommandThemes {
    light: CommandTheme,
}

#[derive(serde::Deserialize)]
struct CommandTheme {
    colors: gpui_base::ColorTokens,
    #[serde(default)]
    radius: gpui_base::RadiusTokens,
    #[serde(default)]
    spacing: gpui_base::SpacingTokens,
    #[serde(default)]
    typography: gpui_base::TypographyTokens,
    #[serde(default)]
    shadow: gpui_base::ShadowTokens,
}

fn install_palette(cx: &mut App) {
    match serde_json::from_str::<CommandThemes>(PALETTE) {
        Ok(themes) => {
            let mut tokens = gpui_base::SemanticThemeTokens::default();
            tokens.colors = themes.light.colors;
            tokens.radius = themes.light.radius;
            tokens.spacing = themes.light.spacing;
            tokens.typography = themes.light.typography;
            tokens.shadow = themes.light.shadow;
            gpui_base::Theme::global_mut(cx).tokens = tokens;
        }
        // The file is compiled in, so a parse error is a build-time mistake
        // that reached a user; the neutral fallback keeps the window legible.
        Err(error) => tracing::error!("shipped palette did not parse: {error}"),
    }
}

/// Reads and validates inert application metadata before any entry code runs.
fn read_local_manifest(root: &Path) -> Result<Option<crate::plugin::PluginManifest>, String> {
    let path = root.join(crate::plugin::MANIFEST_FILE);
    if !path.exists() {
        return Ok(None);
    }

    crate::plugin::PluginManifest::read(root)
        .map(Some)
        .map_err(|error| format!("invalid {}: {error}", path.display()))
}

/// What a locally run application is allowed to do.
///
/// Running a directory from the command line is an explicit act of trust, the
/// same as `node app.js`: the application may read its own sources and use its
/// own storage. It is deliberately narrower than "everything" — no network, no
/// process execution, no clipboard, and no filesystem access outside those two
/// directories — because an installed plugin will run through the same code
/// path with a manifest deciding instead.
fn local_capabilities(
    root: &Path,
    store: &Path,
    manifest: Option<&crate::plugin::PluginManifest>,
) -> Capabilities {
    let capabilities = if let Some(manifest) = manifest {
        manifest.capabilities(root, store)
    } else {
        // Preserve the original local-app experience for source directories
        // that are not plugin bundles. Their private store is the only ambient
        // state they receive; network and clipboard stay denied.
        Capabilities::new().storage(true)
    };

    capabilities
        .read_roots([root.to_path_buf(), store.to_path_buf()])
        .write_roots([store.to_path_buf()])
        .exit(true)
}

// ---------------------------------------------------------------------------
// Logging
// ---------------------------------------------------------------------------

/// Sends `tracing` events to stderr.
///
/// The crate depends on `tracing` but not on `tracing-subscriber`, so without
/// this every `tracing::error!` the runtime emits — a throwing event handler, an
/// unhandled promise rejection, an overlay opened from the wrong phase — is
/// dropped on the floor and the author sees a view that simply stopped
/// responding. One line per event on stderr is the whole requirement here;
/// filtering, spans, and formatting are what `tracing-subscriber` is for, and
/// the day this binary wants any of them it should take that dependency rather
/// than grow the subscriber below.
fn install_log_sink(max_level: Level) {
    // An error means something already installed a subscriber, which is a
    // better sink than this one by definition.
    let _ = tracing::subscriber::set_global_default(StderrSubscriber { max_level });
}

struct StderrSubscriber {
    max_level: Level,
}

impl Subscriber for StderrSubscriber {
    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        *metadata.level() <= self.max_level
    }

    /// Lets `tracing` skip the callsite entirely instead of asking on every
    /// event, which is what keeps a disabled `debug!` in a render path free.
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::from_level(self.max_level))
    }

    /// Spans are not recorded, so every span shares one id. A subscriber that
    /// prints events and nothing else has no use for span identity.
    fn new_span(&self, _: &span::Attributes<'_>) -> span::Id {
        span::Id::from_u64(1)
    }

    fn record(&self, _: &span::Id, _: &span::Record<'_>) {}

    fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut fields = EventFields::default();
        event.record(&mut fields);
        eprintln!(
            "{:<5} {}: {}",
            event.metadata().level(),
            event.metadata().target(),
            fields.0
        );
    }

    fn enter(&self, _: &span::Id) {}

    fn exit(&self, _: &span::Id) {}
}

/// One event's fields, flattened to a line.
#[derive(Default)]
struct EventFields(String);

impl Visit for EventFields {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if !self.0.is_empty() {
            self.0.push(' ');
        }
        // The `message` field is the event's own text and is printed bare;
        // everything else is structured data and keeps its name.
        let _ = if field.name() == "message" {
            write!(self.0, "{value:?}")
        } else {
            write!(self.0, "{}={value:?}", field.name())
        };
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse_args(arguments: &[&str]) -> Result<Invocation, String> {
        parse(arguments.iter().map(|argument| (*argument).to_string()))
    }

    fn check_args(arguments: &[&str]) -> CheckArguments {
        match parse_args(arguments).expect("the arguments should parse") {
            Invocation::Check(arguments) => arguments,
            Invocation::Types(directory) => {
                panic!("expected a check, got types for {}", directory.display())
            }
            Invocation::Print(text) => panic!("expected a check, got: {text}"),
        }
    }

    #[test]
    fn check_takes_a_directory_and_an_optional_spec_dump() {
        let arguments = check_args(&["check", "examples/js_todolist"]);
        assert_eq!(arguments.directory, PathBuf::from("examples/js_todolist"));
        assert!(!arguments.print_spec);

        let arguments = check_args(&["check", "examples/js_todolist", "--print-spec"]);
        assert!(arguments.print_spec);
    }

    #[test]
    fn check_is_a_command_not_a_directory() {
        // A directory literally named `check` would be ambiguous; the command
        // wins, which is why the error for a missing path has to be clear.
        assert_eq!(
            parse_args(&["check"]).unwrap_err(),
            "expected an application directory"
        );
    }

    #[test]
    fn an_unknown_flag_is_reported_rather_than_taken_as_a_path() {
        let error = parse_args(&["check", "app", "--print-sepc"]).expect_err("a typo is not a directory");
        assert!(error.contains("--print-sepc"), "the message names the flag");
    }

    #[test]
    fn a_second_directory_is_reported() {
        let error = parse_args(&["check", "app", "other"]).expect_err("only one application is checked");
        assert!(error.contains("other"));
    }

    #[test]
    fn a_missing_directory_is_reported() {
        let error = parse_args(&[]).expect_err("there is nothing to run");
        assert!(error.contains("application directory"));
        assert!(parse_args(&["app"]).unwrap_err().contains("`check` or `types`"));
    }

    #[test]
    fn help_and_version_answer_before_anything_else() {
        // Reachable even when the rest of the line is unusable, which is when a
        // caller most needs to be told what the accepted arguments are.
        for arguments in [&["--help"][..], &["--nope", "--help"][..]] {
            assert!(matches!(parse_args(arguments), Ok(Invocation::Print(_))));
        }

        let Ok(Invocation::Print(text)) = parse_args(&["--version"]) else {
            panic!("--version prints");
        };
        assert!(text.contains(env!("CARGO_PKG_VERSION")));
    }

    #[test]
    fn help_lists_every_flag() {
        let help = help();
        for flag in ["--print-spec", "--help", "--version"] {
            assert!(help.contains(flag), "`{flag}` is missing from the help");
        }
    }

    #[test]
    fn a_local_application_manifest_grants_its_declared_network_capabilities() {
        let root = std::env::temp_dir().join(format!(
            "gpui-shell-local-manifest-current-{}",
            std::process::id()
        ));
        let data = root.join("data");
        std::fs::create_dir_all(&root).expect("temporary app directory");
        std::fs::write(
            root.join("gpui-shell.json"),
            r#"{
              "id": "com.example.market",
              "name": "Market",
              "version": "1.0.0",
              "entry": "main.js",
              "capabilities": {
                "network": { "hosts": ["quotes.example.com"] },
                "storage": true,
                "clipboard": { "write": true }
              }
            }"#,
        )
        .expect("manifest");

        let manifest = read_local_manifest(&root)
            .expect("valid manifest")
            .expect("present manifest");
        let capabilities = local_capabilities(&root, &data, Some(&manifest));
        assert!(capabilities.may_reach("quotes.example.com"));
        assert!(capabilities.has_storage());
        assert!(capabilities.is_clipboard_writable());
        assert!(!capabilities.is_clipboard_readable());
        assert!(!capabilities.may_reach("trade.example.com"));

        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn an_incompatible_local_manifest_is_refused_before_loading_script() {
        let root = std::env::temp_dir().join(format!(
            "gpui-shell-local-manifest-version-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&root).expect("temporary app directory");
        std::fs::write(
            root.join("gpui-shell.json"),
            r#"{
              "id": "com.example.future",
              "name": "Future",
              "version": "1.0.0",
              "shell-version": "99.0.0",
              "entry": "main.js"
            }"#,
        )
        .expect("manifest");

        let error = read_local_manifest(&root).expect_err("future shells are incompatible");
        assert!(error.contains("requires gpui-shell 99.0.0"), "{error}");

        let _ = std::fs::remove_dir_all(root);
    }
}
