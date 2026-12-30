//! What the runtime is actually spending, in numbers a test can assert on.
//!
//! The central claim of this runtime is that script cost follows application
//! activity rather than frame rate (`snapshot.rs`). A claim that cannot be
//! observed cannot be regression-tested, so it is a counter rather than a
//! comment: `tests/snapshot.rs` renders a clean view repeatedly and asserts that
//! [`RuntimeMetrics::script_renders`] has not moved, and the shell story shows
//! both counters live while a feed drives the view.
//!
//! Two counters, and the gap between them is the whole point. The window root
//! caches a clean view's GPUI subtree, so neither counter follows frames that
//! have no dirty script view:
//!
//! ```text
//! script_renders    ── follows cx.notify(), reloads, theme changes
//! materializations  ── follows dirty script-view renders
//! ```
//!
//! # What a `VirtualList` does to the two
//!
//! A virtualized list is the one component that enters the VM from inside a
//! frame: GPUI decides which rows exist while it is laying the list out, so the
//! item renderer is called from layout rather than from a script render. That
//! changes how these counters read, and the change is deliberate rather than
//! incidental:
//!
//! * **`script_renders` does not move.** It counts entries into the script's
//!   `render` — snapshot builds — and an item renderer is not one. The claim it
//!   backs, that script cost follows application activity rather than frame
//!   rate, is still exactly what it measures.
//! * **`materialize_time` does move, and now includes VM time.** Describing a
//!   window of rows and turning it into elements are timed together and added
//!   here, because both are spent on the frame's budget, which is the question
//!   this total answers. `materializations` deliberately does not move with
//!   them: a frame with a list in it materializes one snapshot and renders two
//!   or more windows of rows.
//!
//! So on a view containing a virtual list, `materialize_time` is not pure Rust, and `script_render_time` is no longer all of the script's cost. Both
//! remain the right number for the question each asks.

use std::{cell::Cell, time::{Duration, Instant}};

/// A reading of the runtime's counters.
///
/// Values are a snapshot taken at the moment
/// [`ShellRuntime::read_metrics`](crate::ShellRuntime::read_metrics) was called;
/// nothing here keeps updating behind the caller's back.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RuntimeMetrics {
    script_renders: u64,
    script_render_time: Duration,
    #[cfg(test)]
    frame_script_calls: u64,
    materializations: u64,
    materialize_time: Duration,
}

impl RuntimeMetrics {
    /// How many times script `render` has been entered.
    pub fn script_renders(&self) -> u64 {
        self.script_renders
    }

    /// Total time spent inside script `render`.
    ///
    /// The whole pass, which is more than JavaScript: every builder call
    /// crossing into Rust, every `SpecOp` recorded, and every HostModule call
    /// the script makes while describing itself.
    pub fn script_render_time(&self) -> Duration {
        self.script_render_time
    }

    /// Calls into JavaScript made from GPUI's frame path.
    #[cfg(test)]
    pub fn frame_script_calls(&self) -> u64 {
        self.frame_script_calls
    }

    /// How many times a snapshot has been turned into GPUI elements. A cached,
    /// clean window frame does not move this counter.
    pub fn materializations(&self) -> u64 {
        self.materializations
    }

    /// Total time spent materializing, which is the part of the runtime that
    /// belongs to the frame budget.
    pub fn materialize_time(&self) -> Duration {
        self.materialize_time
    }

    /// What this reading gained over an earlier one.
    ///
    /// Rates are what a live readout wants — "script renders in the last
    /// second" says something "script renders since start-up" does not — and a
    /// difference of two readings is the honest way to get one without the
    /// runtime having to know what a second is.
    #[cfg(any(test, feature = "render-test-support"))]
    pub fn since(&self, earlier: &Self) -> Self {
        Self {
            script_renders: self.script_renders.saturating_sub(earlier.script_renders),
            script_render_time: self
                .script_render_time
                .saturating_sub(earlier.script_render_time),
            #[cfg(test)]
            frame_script_calls: self
                .frame_script_calls
                .saturating_sub(earlier.frame_script_calls),
            materializations: self
                .materializations
                .saturating_sub(earlier.materializations),
            materialize_time: self
                .materialize_time
                .saturating_sub(earlier.materialize_time),
        }
    }
}

/// The live counters, owned by the runtime.
///
/// `Cell` rather than an atomic because the VM and GPUI's `App` are both
/// main-thread only, and rather than a `RefCell` because a counter that could
/// panic on a re-entrant borrow would be a poor thing to put on the render path.
#[derive(Default)]
pub(crate) struct Metrics {
    script_renders: Cell<u64>,
    script_render_nanos: Cell<u64>,
    #[cfg(test)]
    frame_script_calls: Cell<u64>,
    materializations: Cell<u64>,
    materialize_nanos: Cell<u64>,
}

impl Metrics {
    /// Times `build`, which is one entry into script `render`.
    pub fn time_script_render<R>(&self, build: impl FnOnce() -> R) -> R {
        let started = Instant::now();
        let result = build();
        let elapsed = elapsed_nanos(started);

        self.script_renders.set(self.script_renders.get() + 1);
        self.script_render_nanos
            .set(self.script_render_nanos.get() + elapsed);
        result
    }

    /// Times one script call GPUI makes from inside a frame: a window of a
    /// virtualized list's items, or one piece of a dock's chrome — the script
    /// call that describes it and the walk that turns it into elements.
    ///
    /// Added to the materialize total without moving the materialize count.
    /// The count is materializations *of a snapshot*, and these are not — they
    /// happen several times inside a single frame, from inside GPUI's layout
    /// pass rather than from `materialize`. The time belongs there all the
    /// same: it is spent on the frame's budget, which is the question that
    /// total answers. See [`Self::time_materialize`] and the note in this
    /// module's comment.
    pub fn time_frame_script<R>(&self, build: impl FnOnce() -> R) -> R {
        let started = Instant::now();
        let result = build();
        #[cfg(test)]
        self.frame_script_calls
            .set(self.frame_script_calls.get() + 1);
        self.materialize_nanos
            .set(self.materialize_nanos.get() + elapsed_nanos(started));
        result
    }

    /// Times `build`, which is one materialization of a snapshot.
    pub fn time_materialize<R>(&self, build: impl FnOnce() -> R) -> R {
        let started = Instant::now();
        let result = build();
        self.materializations.set(self.materializations.get() + 1);
        self.materialize_nanos
            .set(self.materialize_nanos.get() + elapsed_nanos(started));
        result
    }

    pub fn read(&self) -> RuntimeMetrics {
        RuntimeMetrics {
            script_renders: self.script_renders.get(),
            script_render_time: Duration::from_nanos(self.script_render_nanos.get()),
            #[cfg(test)]
            frame_script_calls: self.frame_script_calls.get(),
            materializations: self.materializations.get(),
            materialize_time: Duration::from_nanos(self.materialize_nanos.get()),
        }
    }
}

fn elapsed_nanos(started: Instant) -> u64 {
    u64::try_from(started.elapsed().as_nanos()).unwrap_or(u64::MAX)
}
