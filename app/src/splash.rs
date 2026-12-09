//! The start window: shown right after the start, closed as soon as the first window
//! (welcome or project) is ready to draw, at the latest after [`TIMEOUT`] with an error. The decisions only; the app
//! shows and closes the windows.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// How long the start window waits for the first window before it shows an error.
pub const TIMEOUT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Waiting,
    Ready,
    GaveUp,
}

/// Whether the start window still waits, may close, or gave up.
pub struct Splash {
    started: Instant,
    phase: Mutex<Phase>,
}

impl Splash {
    /// The start window shown at `started`.
    pub fn new(started: Instant) -> Splash {
        Splash {
            started,
            phase: Mutex::new(Phase::Waiting),
        }
    }

    /// A window is ready to draw: whether the start window closes now and that window shows. True for the first
    /// ready window only; also after giving up, so that a slow start still ends in a window.
    pub fn ready(&self) -> bool {
        let mut phase = self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        let first = *phase != Phase::Ready;
        *phase = Phase::Ready;
        first
    }

    /// Whether the start window may show now that its page has drawn its content: not once
    /// the first window is ready, which closes it.
    pub fn may_show(&self) -> bool {
        *self.phase.lock().unwrap_or_else(PoisonError::into_inner) != Phase::Ready
    }

    /// Whether the start window gave up and shows its error: no window was ready in time, nor since.
    pub fn failed(&self) -> bool {
        *self.phase.lock().unwrap_or_else(PoisonError::into_inner) == Phase::GaveUp
    }

    /// Whether the start window gives up at `now` and shows its error: true once, when [`TIMEOUT`] has passed
    /// without a ready window.
    pub fn give_up(&self, now: Instant) -> bool {
        let mut phase = self.phase.lock().unwrap_or_else(PoisonError::into_inner);
        if *phase != Phase::Waiting || now.duration_since(self.started) < TIMEOUT {
            return false;
        }
        *phase = Phase::GaveUp;
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splash_gives_up_after_10_s() {
        let start = Instant::now();
        let splash = Splash::new(start);
        assert!(!splash.give_up(start + Duration::from_millis(9_999)));
        assert!(!splash.failed());
        assert!(splash.give_up(start + TIMEOUT));
        assert!(!splash.give_up(start + TIMEOUT * 2), "the error shows once");
        assert!(splash.failed(), "and stays for a page that asks later");
        assert!(splash.ready(), "a window that comes late still shows");
        assert!(!splash.failed());
        assert!(!splash.ready());
    }

    #[test]
    fn splash_shows_only_until_a_window_is_ready() {
        let start = Instant::now();
        let splash = Splash::new(start);
        assert!(
            splash.may_show(),
            "its page drew before any window was ready"
        );
        assert!(splash.give_up(start + TIMEOUT));
        assert!(splash.may_show(), "the error shows");
        let splash = Splash::new(start);
        assert!(splash.ready());
        assert!(
            !splash.may_show(),
            "the first window came first: never shown"
        );
    }

    #[test]
    fn splash_closes_on_first_ready() {
        let start = Instant::now();
        let splash = Splash::new(start);
        assert!(splash.ready());
        assert!(
            !splash.ready(),
            "only the first window closes the start window"
        );
        assert!(
            !splash.give_up(start + TIMEOUT),
            "no error once a window is ready"
        );
    }
}
