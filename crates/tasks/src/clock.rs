//! Time as the manager sees it. Injected so that tests control it instead of waiting.

use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

/// Source of time for remaining-time estimates, throttling and pauses.
pub trait Clock: Send + Sync {
    /// The current instant.
    fn now(&self) -> Instant;

    /// Registers `wake`, to be called whenever the clock jumps forward. Clocks that follow real time never call
    /// it; the manager then wakes paused tasks on its own.
    fn on_advance(&self, wake: Box<dyn Fn() + Send + Sync>) {
        drop(wake);
    }
}

/// Real time.
#[derive(Clone, Copy, Default, Debug)]
pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Instant {
        Instant::now()
    }
}

/// Time that only moves when told to, for tests and simulations.
pub struct ManualClock {
    start: Instant,
    elapsed: Mutex<Duration>,
    wakers: Mutex<Vec<Box<dyn Fn() + Send + Sync>>>,
}

impl ManualClock {
    /// A clock standing at the current instant.
    pub fn new() -> Self {
        Self {
            start: Instant::now(),
            elapsed: Mutex::new(Duration::ZERO),
            wakers: Mutex::new(Vec::new()),
        }
    }

    /// Moves the clock forward by `by` and wakes whoever waits for it.
    pub fn advance(&self, by: Duration) {
        {
            let mut elapsed = self.elapsed.lock().unwrap_or_else(PoisonError::into_inner);
            *elapsed += by;
        }
        let wakers = self.wakers.lock().unwrap_or_else(PoisonError::into_inner);
        for wake in wakers.iter() {
            wake();
        }
    }
}

impl Default for ManualClock {
    fn default() -> Self {
        Self::new()
    }
}

impl Clock for ManualClock {
    fn now(&self) -> Instant {
        self.start + *self.elapsed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn on_advance(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.wakers
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .push(wake);
    }
}
