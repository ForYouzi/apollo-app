use crate::{PlatformDispatcher, Priority, RunnableVariant};
use scheduler::Instant;
use scheduler::{Clock, Scheduler, SessionId, TestScheduler, TestSchedulerConfig, Yield};
use std::{
    sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

/// TestDispatcher provides deterministic async execution for tests.
///
/// This implementation delegates task scheduling to the scheduler crate's `TestScheduler`.
/// Access the scheduler directly via `scheduler()` for clock, rng, and parking control.
#[doc(hidden)]
pub struct TestDispatcher {
    session_id: SessionId,
    scheduler: Arc<TestScheduler>,
    num_cpus_override: Arc<AtomicUsize>,
}

impl TestDispatcher {
    pub fn new(seed: u64) -> Self {
        let scheduler = Arc::new(TestScheduler::new(TestSchedulerConfig {
            seed,
            randomize_order: true,
            allow_parking: false,
            capture_pending_traces: std::env::var("PENDING_TRACES")
                .map_or(false, |var| var == "1" || var == "true"),
            timeout_ticks: 0..=1000,
        }));
        Self::from_scheduler(scheduler)
    }

    pub fn from_scheduler(scheduler: Arc<TestScheduler>) -> Self {
        TestDispatcher {
            session_id: scheduler.allocate_session_id(),
            scheduler,
            num_cpus_override: Arc::new(AtomicUsize::new(0)),
        }
    }

    pub fn scheduler(&self) -> &Arc<TestScheduler> {
        &self.scheduler
    }

    /// APOLLO: with `GPUI_TEST_THREADS` set, background tasks run on threads of their own, as in an
    /// app, for tests that measure how long something takes.
    pub(crate) fn background_scheduler(&self) -> Arc<dyn Scheduler> {
        if std::env::var_os("GPUI_TEST_THREADS").is_some() {
            Arc::new(OnThreads(self.scheduler.clone()))
        } else {
            self.scheduler.clone()
        }
    }

    pub fn session_id(&self) -> SessionId {
        self.session_id
    }

    pub fn drain_tasks(&self) {
        self.scheduler.drain_tasks();
    }

    pub fn advance_clock(&self, by: Duration) {
        self.scheduler.advance_clock(by);
    }

    pub fn advance_clock_to_next_timer(&self) -> bool {
        self.scheduler.advance_clock_to_next_timer()
    }

    pub fn simulate_random_delay(&self) -> Yield {
        self.scheduler.yield_random()
    }

    pub fn tick(&self, background_only: bool) -> bool {
        if background_only {
            self.scheduler.tick_background_only()
        } else {
            self.scheduler.tick()
        }
    }

    pub fn run_until_parked(&self) {
        while self.tick(false) {}
    }

    pub fn allow_parking(&self) {
        self.scheduler.allow_parking();
    }

    pub fn forbid_parking(&self) {
        self.scheduler.forbid_parking();
    }

    /// Override the value returned by `BackgroundExecutor::num_cpus()` in tests.
    /// A value of 0 means no override (the default of 4 is used).
    pub fn set_num_cpus(&self, count: usize) {
        self.num_cpus_override.store(count, Ordering::SeqCst);
    }

    /// Returns the overridden CPU count, or `None` if no override is set.
    pub fn num_cpus_override(&self) -> Option<usize> {
        match self.num_cpus_override.load(Ordering::SeqCst) {
            0 => None,
            n => Some(n),
        }
    }
}

impl Clone for TestDispatcher {
    fn clone(&self) -> Self {
        let session_id = self.scheduler.allocate_session_id();
        Self {
            session_id,
            scheduler: self.scheduler.clone(),
            num_cpus_override: self.num_cpus_override.clone(),
        }
    }
}

impl PlatformDispatcher for TestDispatcher {
    fn is_main_thread(&self) -> bool {
        self.scheduler.is_main_thread()
    }

    fn now(&self) -> Instant {
        self.scheduler.clock().now()
    }

    fn dispatch(&self, runnable: RunnableVariant, priority: Priority) {
        self.scheduler
            .schedule_background_with_priority(runnable, priority);
    }

    fn dispatch_on_main_thread(&self, runnable: RunnableVariant, _priority: Priority) {
        self.scheduler.schedule_local(self.session_id, runnable);
    }

    fn dispatch_after(&self, _duration: Duration, _runnable: RunnableVariant) {
        panic!(
            "dispatch_after should not be called in tests. \
            Use BackgroundExecutor::timer() which uses the scheduler's native timer."
        );
    }

    fn as_test(&self) -> Option<&TestDispatcher> {
        Some(self)
    }

    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        std::thread::spawn(move || {
            f();
        });
    }
}

/// APOLLO: a test scheduler whose background tasks don't wait for each other.
struct OnThreads(Arc<TestScheduler>);

impl Scheduler for OnThreads {
    fn block(&self, session_id: Option<SessionId>, future: std::pin::Pin<&mut dyn Future<Output = ()>>, timeout: Option<Duration>) -> bool {
        self.0.block(session_id, future, timeout)
    }

    fn schedule_local(&self, session_id: SessionId, runnable: RunnableVariant) {
        self.0.schedule_local(session_id, runnable);
    }

    fn schedule_background_with_priority(&self, runnable: RunnableVariant, _: Priority) {
        std::thread::spawn(move || { runnable.run(); });
    }

    fn spawn_realtime(&self, f: Box<dyn FnOnce() + Send>) {
        self.0.spawn_realtime(f);
    }

    fn timer(&self, timeout: Duration) -> scheduler::Timer {
        self.0.timer(timeout)
    }

    fn clock(&self) -> Arc<dyn Clock> {
        Scheduler::clock(&*self.0)
    }

    fn spawn_dedicated(
        self: Arc<Self>,
        f: Box<dyn FnOnce(scheduler::LocalExecutor) -> std::pin::Pin<Box<dyn Future<Output = Box<dyn std::any::Any + Send + Sync>> + 'static>> + Send + 'static>,
    ) -> scheduler::Task<Box<dyn std::any::Any + Send + Sync>> {
        self.0.clone().spawn_dedicated(f)
    }
}
