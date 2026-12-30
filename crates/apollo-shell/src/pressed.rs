//! Which elements of mods are under a press that something on top of them takes.
use gpui::{App, Bounds, Pixels, Point, SharedString};
use std::cell::{Cell, RefCell};

thread_local! {
    static WATCHED: Cell<bool> = const { Cell::new(false) };
    static UNDER: RefCell<Vec<(SharedString, Bounds<Pixels>)>> = const { RefCell::new(Vec::new()) };
}

/// Remembers what this press is over. For its capture phase, before the elements hear of it.
pub fn watch_press(cx: &mut App) {
    UNDER.take();
    WATCHED.set(true);
    cx.defer(|_| WATCHED.set(false));
}

/// The names (`id`) of the clickable elements that were under the watched press, where `at` is
/// still in the place they had then.
pub fn under_press(at: Point<Pixels>) -> Vec<SharedString> {
    UNDER.take().into_iter().filter(|(_, place)| place.contains(&at)).map(|(name, _)| name).collect()
}

pub(crate) fn note(name: &SharedString, place: Bounds<Pixels>) {
    if WATCHED.get() { UNDER.with_borrow_mut(|under| under.push((name.clone(), place))); }
}
