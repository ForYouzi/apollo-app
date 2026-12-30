//! What the runtime has to say, such as that a script failed. Whoever embeds it gives `listen` a
//! function for it: Apollo writes its log, `check` prints to the terminal it was started from.
//! Nobody listens: nothing is said.
//!
//! A report keeps the words of this crate apart from what it quotes. A script, its errors and the
//! files it opens can hold anything a person typed or a server said: that is for whoever writes
//! the script, never for a log.

use std::cell::RefCell;
use std::fmt::{Arguments, Display};
use std::rc::Rc;
use std::sync::OnceLock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// The runtime could not do its work.
    Error,
    /// A script failed.
    Failed,
    /// A script asks for something that does nothing.
    Advice,
    /// What a script prints and is no problem.
    Printed,
    /// What helps to find a fault.
    Debug,
}

pub struct Report<'a> {
    pub kind: Kind,
    /// The module of this crate it comes from, or `SCRIPT`.
    pub from: &'static str,
    pub line: u32,
    /// The application whose script runs or is drawn at the moment, by the name of its policy.
    pub application: Option<Rc<str>>,
    /// In the words of this crate.
    pub text: Arguments<'a>,
    /// What a script or an error says.
    pub quote: Option<&'a dyn Display>,
}

/// Where what a script prints comes from.
pub const SCRIPT: &str = "gpui_shell::script";

static LISTENER: OnceLock<fn(&Report)> = OnceLock::new();

/// The first one stays.
pub fn listen(listener: fn(&Report)) {
    let _ = LISTENER.set(listener);
}

thread_local! {
    static DRAWN: RefCell<Option<Rc<str>>> = const { RefCell::new(None) };
}

/// Says whose view is drawn, until it is dropped: no script runs then that could tell.
pub(crate) struct Drawing(Option<Rc<str>>);

impl Drawing {
    pub fn new(policy: &crate::policy::Policy) -> Self {
        Self(DRAWN.replace(Some(policy.name())))
    }
}

impl Drop for Drawing {
    fn drop(&mut self) {
        DRAWN.set(self.0.take());
    }
}

pub(crate) fn say(kind: Kind, (from, line): (&'static str, u32), text: Arguments, quote: Option<&dyn Display>) {
    let Some(listener) = LISTENER.get() else { return };
    let application = crate::scope::current_policy().map(|policy| policy.name()).or_else(|| DRAWN.with_borrow(Clone::clone));
    listener(&Report { kind, from, line, application, text, quote });
}

/// `error!("words of ours, with {names} of ours"; what_it_quotes)`, and the same for the other kinds.
macro_rules! report {
    ($kind:ident, $text:literal $(, $arg:expr)* $(,)? $(; $quote:expr)?) => {
        $crate::logs::say($crate::logs::Kind::$kind, (module_path!(), line!()), format_args!($text $(, $arg)*), None$(.or(Some(&$quote)))?)
    };
}
macro_rules! error { ($($report:tt)*) => { $crate::logs::report!(Error, $($report)*) }; }
macro_rules! failed { ($($report:tt)*) => { $crate::logs::report!(Failed, $($report)*) }; }
macro_rules! advice { ($($report:tt)*) => { $crate::logs::report!(Advice, $($report)*) }; }
macro_rules! debug { ($($report:tt)*) => { $crate::logs::report!(Debug, $($report)*) }; }
pub(crate) use report;
