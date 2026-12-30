//! GPUI Shell — a scriptable application runtime built on `gpui-base`.
//!
//! > **Experimental:** scripting interfaces, Standard Runtime compatibility,
//! > capability semantics and module behavior may change between minor
//! > releases.
//!
//! The host owns rendering, layout, text editing, virtualization and system
//! capabilities; the script owns composition, presentation and business logic. See
//! `docs/gpui-shell.md` for the design this implements.
//!
//! # Cargo feature impact
//!
//! The JavaScript fluent-style surface is generated from GPUI's inspector
//! reflection table, including in release builds. This crate therefore enables
//! `gpui-base/inspector`, which Cargo unifies across the embedding application's
//! dependency graph.

// # The surface a host may rely on
//
// Everything `pub` here is a promise. That is the point of the list being
// short: a module published because one item across a crate boundary needed it
// is not thereby an interface, and the crate spent a while with `engine`,
// `spec`, `materialize` and `scope` open for exactly that reason — an external
// test needed them. Tests moved inside instead (`src/tests`), because an
// integration test is a consumer like any other and a reason to publish an
// internal representation is still a reason to publish it.
//
// **What a host may name.** The root: `init`, the `set_*` entry points,
// and the types re-exported below. The modules: `host_modules` and `policy` to configure what a
// script may reach, `root` and `theme` for the window it lives in, `view` and
// `snapshot` for the view itself, `metrics` to measure. Hot reload is exposed
// through `ShellRuntime::watch`; its watcher implementation remains internal.
// `type_declarations` is the text of `gpui-kit.d.ts`; ordinary application loading writes it.
//
// **Crate-private, and why.** `engine` is the seam and its shape follows
// whatever is behind it. `spec`, `materialize`, `store`, `style` and `a11y` are
// an internal representation. `capability` publishes `Capabilities` and
// `ExecuteGrant` through the root and keeps the resolver — `Access`, `Grant` —
// to itself. `scope` publishes `with_current_app`, which is how a HostModule
// reaches the ambient `App`, and hides the frame stack. `scroll` is the one
// scroll area `materialize` needs, kept here because the shell builds on
// `gpui-base` alone and cannot borrow `gpui-component`'s copy. `runtime`,
// `error` and `assets` publish their types through the root.
//
// **Public because a script drives it.** `dock`. A script contributes panels
// and draws a dock's chrome through the engine, and a Rust host can build a
// `ScriptPanel` or install a `ScriptDockSkin` over the same seam. The plugin
// manifest is public because the shipped binary now applies a local
// application's declared capabilities before loading it.
//
// **Not reachable at all.** `value` and `entities`: a `Bridged` and an entity
// handle are the runtime talking to itself.
// Before the modules that use its macros.
#[macro_use]
pub mod logs;
pub(crate) mod a11y;
pub mod action;
pub(crate) mod assets;
pub(crate) mod capability;
mod component_callback;
mod input_tokens;
// APOLLO: syntax highlighting shipped with script editors.
mod syntax;
pub use syntax::highlight;
pub use input_tokens::InlineTokenCallbacks;
pub(crate) mod dependencies;
pub mod dock;
mod drag_paths;
mod pressed;
pub use pressed::{under_press, watch_press};
pub use drag_paths::DraggedPaths;
pub(crate) mod engine;
pub(crate) mod entities;
pub(crate) mod error;
pub mod host;
pub mod host_modules;
pub(crate) mod materialize;
pub mod metrics;
pub(crate) mod path;
pub mod plugin;
pub mod policy;
pub(crate) mod process;
pub mod root;
pub(crate) mod runtime;
pub(crate) mod scope;
mod script_callback;
pub(crate) mod scroll;
pub mod snapshot;
pub(crate) mod spec;
pub(crate) mod storage;
pub(crate) mod style;
#[cfg(test)]
mod tests;
pub(crate) mod theme_tokens;
mod typings;
pub(crate) mod value;
pub mod view;
pub(crate) mod watch;
pub use watch::application_file_counts;

pub use anyhow;
pub use value::{set_pixel_scale, set_text_sizes};
pub use assets::AppAssets;
pub use capability::{Capabilities, ExecuteGrant, NetworkGrant};
pub use component_callback::{ComponentCallback, ComponentDataValue, ComponentElementCallback};
pub use engine::ShellRuntime;
pub use gpui;
pub use host_modules::{
    HostArguments, HostError, HostModule, HostObject, HostResult, HostValue,
};
pub use root::ShellRoot;
pub use scope::{with_current, with_current_app};
pub use snapshot::RenderSnapshot;
pub use typings::EDITOR_CONFIG;
#[cfg(any(test, feature = "render-test-support"))]
pub use view::ScriptView;
pub use watch::Watcher;

use std::path::PathBuf;

use gpui::App;

/// The declarations of `gpui-kit.d.ts`.
pub fn type_declarations() -> String {
    typings::declarations()
}

/// Grants an application its capabilities.
///
/// Nothing is permitted until this is called: a script gets no file, storage,
/// clipboard or process access by default (design doc §5.7). The host decides,
/// because only the host knows how much the code it is about to run is trusted.
///
/// The grant lives above the engine seam, so no engine can be built that
/// quietly ignores it. It sets the *default* policy — what a call inherits when
/// nothing narrower is in force. A host running several applications at once
/// gives each its own [`policy::Policy`] instead, so that two of them can hold
/// two grants at the same time.
pub fn set_capabilities(capabilities: Capabilities) {
    capability::install(capabilities);
}

/// Names the application, and puts its data where that name says.
///
/// **This is how a host should place storage.** The bundle id is the
/// application's identity, so its data survives the directory being renamed,
/// moved, or replaced by an upgrade — which is what a user means by "my
/// settings". Keying on the path instead means an upgrade silently starts the
/// user over.
///
/// The id is the host's to decide and the runtime does not go looking for it in
/// a file: only the layer that installed the application knows what it is
/// called, and a runtime that read it out of a manifest of its own choosing
/// would be claiming authority over something it does not own.
///
/// Returns the directory it chose, because a host that grants filesystem access
/// needs to name it. The store is one file inside, which leaves room for other
/// per-application state later.
///
/// The id also becomes the namespace this application's dock panels persist
/// under — `shell:<id>/<panel>` — for the same reason it places storage: a
/// layout file has to find the panel again after a restart, and only a name
/// survives a move.
///
/// ```rust,ignore
/// let data = apollo_shell::set_bundle_id("com.example.notes")?;
/// apollo_shell::set_capabilities(Capabilities::new().write_roots([data]));
/// ```
///
/// A host running a directory it was pointed at — a command line, a dev
/// server — has no such name, and passing the path is right there: the path is
/// the identity while you are editing something. [`bundle_id_for_path`] builds
/// one.
///
/// Fails when the id could reach outside the data directory: it is joined onto
/// it, so `a-z`, `0-9`, `.`, `-`, `_` and no `..`.
pub fn set_bundle_id(id: &str) -> anyhow::Result<PathBuf> {
    let directory = runtime::app_data_dir(id)?;
    set_storage_path(directory.join("store.json"));
    // The same name namespaces the application's dock panels. Storage and a
    // persisted layout are the two things that have to survive a restart under
    // a name rather than a path, so they take the name from one place.
    policy::update_default(|policy| policy.with_application(id));
    Ok(directory)
}

/// A bundle id for a directory that has no name of its own.
///
/// The directory name with a digest of its full path: the same directory always
/// reaches the same data, and two never collide — including two checkouts of one
/// source, which really are two installations of something being edited.
pub fn bundle_id_for_path(root: &std::path::Path) -> String {
    runtime::path_identity(root)
}

/// Points `localStorage` at an exact file.
///
/// The mechanism under [`set_bundle_id`], which is what a host should normally
/// call. This is for a host that places its own data — a test, or an embedder
/// with its own layout.
///
/// Storage is per application, and the host chooses where that is — an
/// application cannot name its own storage location, or two applications could
/// collide on purpose. Like [`set_capabilities`], this configures the default
/// policy.
pub fn set_storage_path(path: PathBuf) {
    engine::set_storage_path(path);
}

/// Initializes the base layer and style reflection table.
///
/// Must be called once at application startup, before any script runs.
pub fn init(cx: &mut App) {
    gpui_base::init(cx);
    root::install_key_bindings(cx);
    // APOLLO (H1): pin global layout direction to LTR regardless of system
    // locale so sliders, input arrow keys/selection, and rich-text alignment
    // match master. Paragraph BiDi alignment (unicode_bidi::get_base_direction)
    // still derives from each paragraph's own text independently.
    gpui_base::LayoutDirection::Ltr.set_global(cx);
    style::init();
}

#[cfg(test)]
mod init_tests {
    use gpui::TestAppContext;

    #[gpui::test]
    fn shell_init_installs_the_base_globals(cx: &mut TestAppContext) {
        cx.update(super::init);

        cx.read(|cx| assert!(cx.has_global::<gpui_base::Theme>()));
    }

    #[gpui::test]
    fn shell_init_pins_layout_direction_to_ltr_for_sliders_and_inputs(cx: &mut TestAppContext) {
        use gpui::{
            AppContext as _, Axis, Bounds, Context, Entity, Focusable as _, IntoElement,
            ParentElement as _, Render, Window, div, point, px, size,
        };
        use gpui_base::{
            LayoutDirection,
            input::{Input, InputState},
            slider::{SliderState, SliderValue},
        };

        struct InputHost {
            input: Entity<InputState>,
        }
        impl Render for InputHost {
            fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
                div().child(Input::new(&self.input))
            }
        }

        // Simulate a system locale that resolved to RTL before shell init runs.
        cx.update(|cx| {
            LayoutDirection::Rtl.set_global(cx);
            assert_eq!(LayoutDirection::global(cx), LayoutDirection::Rtl);
            super::init(cx);
            assert_eq!(LayoutDirection::global(cx), LayoutDirection::Ltr);
        });

        let (host, vcx) = cx.add_window_view(|window, cx| InputHost {
            input: cx.new(|cx| InputState::new(window, cx).default_value("abcd")),
        });

        // Slider drag at x=0 must match master (5.0 / 0.0), not mirrored RTL (105.0 / 1.0).
        let (value, percentage) = vcx.update(|window, cx| {
            let slider = cx.new(|_| SliderState::new().min(3.).max(103.).step(5.));
            slider.update(cx, |state, cx| {
                state.set_bounds(Bounds::new(point(px(0.), px(0.)), size(px(100.), px(10.))));
                state.update_value_by_position(
                    Axis::Horizontal,
                    point(px(0.), px(0.)),
                    false,
                    window,
                    cx,
                );
            });
            let state = slider.read(cx);
            (state.value(), state.percentage())
        });
        assert_eq!(value, SliderValue::Single(5.));
        assert_eq!(percentage, 0.0..0.0);

        // Left arrow in "abcd" at byte 2 must move to byte 1, not mirrored RTL byte 3.
        let input = vcx.update(|window, cx| {
            let input = host.read(cx).input.clone();
            let focus = input.read(cx).focus_handle(cx);
            window.focus(&focus, cx);
            input.update(cx, |state, cx| state.set_selected_range(2..2, cx));
            window.draw(cx).clear(cx);
            input
        });
        vcx.simulate_keystrokes("left");
        let cursor = vcx.update(|_, cx| input.read(cx).cursor());
        assert_eq!(cursor, 1);
    }
}

/// Installs one module into the default policy; a host gives each policy its own.
#[cfg(test)]
pub(crate) fn export_module(module: HostModule) -> Result<(), HostError> {
    host_modules::add_module(module)
}

/// Withdraws every module [`export_module`] installed, also from a script that imported one.
#[cfg(test)]
pub(crate) fn clear_exported_modules() {
    host_modules::clear_modules();
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}
