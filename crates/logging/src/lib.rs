//! The one way of the core into the log.
//!
//! The log never holds what the user wrote: no literals, no axioms, no comments, no text of a file. The types see to
//! it: a sentence is a literal of the code, and a field takes only a [`LogValue`]. Numbers, durations, paths, checked
//! IRIs and texts fixed in the code are; `String` and borrowed text are not, whatever they hold, nor does a value
//! pass by its `Debug` or `Display`. A type that carries content says itself what of it may be told.
//!
//! ```
//! logging::warn!("file not loaded", file = std::path::Path::new("a.ttl"), line = 3_u32);
//! ```
//!
//! Text made at run time does not compile:
//!
//! ```compile_fail,E0277
//! logging::warn!("file not loaded", why = String::from("found \"secret\""));
//! ```
//!
//! ```compile_fail
//! fn log(literal: &str) {
//!     logging::warn!("file not loaded", why = literal);
//! }
//! ```
//!
//! ```compile_fail
//! let literal = "secret";
//! logging::warn!(format!("found {literal}"));
//! ```
//!
//! An error is logged once, where it ends: at the boundary to the app, in the report of a save, or by the background
//! work that goes on without it. Who passes it on logs nothing.

// Rebuilds this crate when another checkout built into the same `target/` (`.cargo/config.toml`).
const _: &str = env!("NOESIS_CHECKOUT");

mod panic;
mod setup;
mod value;

pub use panic::panic_text;
pub use setup::{ENV, OWN_TARGETS, default_directives, filter, install, own_at, subscriber};
pub use tracing::Level;
pub use value::{HIDDEN, Iri, LogValue, Origin, Shown, iri};

std::thread_local! {
    static COMMAND: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

/// Names the command on events from this thread while `work` runs, even when the filter skips its timing span.
/// Enter on the worker itself, never across an await or while submitting work to another thread.
pub fn with_command<T>(name: &'static str, work: impl FnOnce() -> T) -> T {
    struct Restore(Option<&'static str>);
    impl Drop for Restore {
        fn drop(&mut self) {
            COMMAND.set(self.0);
        }
    }
    let _previous = Restore(COMMAND.replace(Some(name)));
    work()
}

/// For the macros.
#[doc(hidden)]
pub mod __private {
    pub use tracing;

    /// Omitted by tracing when the thread is not handling a command.
    pub fn command() -> Option<&'static str> {
        super::COMMAND.get()
    }

    /// The sentence of an event, a literal of the code.
    pub const fn sentence(text: &'static str) -> &'static str {
        text
    }
}

/// An event at `$level` under the module of the call, unless `target` names another.
#[doc(hidden)]
#[macro_export]
macro_rules! __event {
    ($level:ident, target: $target:literal, $sentence:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::__private::tracing::event!(
            target: $target,
            $crate::__private::tracing::Level::$level,
            message = $crate::__private::sentence($sentence)
            $(, $name = $crate::__private::tracing::field::display($crate::Shown(&$value)))*
            , command = $crate::__private::command()
        )
    };
    ($level:ident, $sentence:literal $(, $name:ident = $value:expr)* $(,)?) => {
        $crate::__private::tracing::event!(
            $crate::__private::tracing::Level::$level,
            message = $crate::__private::sentence($sentence)
            $(, $name = $crate::__private::tracing::field::display($crate::Shown(&$value)))*
            , command = $crate::__private::command()
        )
    };
}

/// An unexpected fault, once, where it ends: `error!("sentence", name = value, …)`.
#[macro_export]
macro_rules! error {
    ($($event:tt)+) => { $crate::__event!(ERROR, $($event)+) };
}

/// Noesis goes another way, leaves something out or refuses what the user wanted: like [`error!`].
#[macro_export]
macro_rules! warn {
    ($($event:tt)+) => { $crate::__event!(WARN, $($event)+) };
}

/// What the user did, one sentence for each: like [`error!`].
#[macro_export]
macro_rules! info {
    ($($event:tt)+) => { $crate::__event!(INFO, $($event)+) };
}

/// A decision of the core: like [`error!`].
#[macro_export]
macro_rules! debug {
    ($($event:tt)+) => { $crate::__event!(DEBUG, $($event)+) };
}

/// A detail of a decision: like [`error!`].
#[macro_export]
macro_rules! trace {
    ($($event:tt)+) => { $crate::__event!(TRACE, $($event)+) };
}

/// A stage whose time counts, a span at `debug`: `span!("name", field = value, …)`. Its close tells the time.
#[macro_export]
macro_rules! span {
    ($name:literal $(, $field:ident = $value:expr)* $(,)?) => {
        $crate::__private::tracing::debug_span!(
            $name
            $(, $field = $crate::__private::tracing::field::display($crate::Shown(&$value)))*
        )
    };
}
