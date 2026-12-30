#[allow(non_camel_case_types, non_snake_case, non_upper_case_globals, dead_code, clippy::all)]
mod bindings {
    include!(concat!(env!("OUT_DIR"), "/bindings.rs"));
}
pub use bindings::*;

/// The Ghostty commit this was built from.
pub const COMMIT: &str = env!("GHOSTTY_COMMIT");
