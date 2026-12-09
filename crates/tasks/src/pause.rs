//! Named points where a test can stop a thread, so that an interleaving of running work happens for sure instead of
//! by luck. Without a hold a point costs one atomic load.
//!
//! A test calls [`hold`] with the name of a point; the next thread that reaches [`point`] with that name waits there
//! until the test calls [`Hold::release`] or drops the hold. [`Hold::reached`] waits for that thread to arrive.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// How many holds exist; points look at nothing else while there are none.
static HOLDS: AtomicUsize = AtomicUsize::new(0);

static STATE: Mutex<Vec<Entry>> = Mutex::new(Vec::new());

static CHANGED: Condvar = Condvar::new();

struct Entry {
    id: usize,
    name: &'static str,
    stage: Stage,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Stage {
    /// No thread has reached the point yet.
    Armed,
    /// A thread waits at the point.
    Reached,
    /// The thread may go on.
    Released,
}

fn lock() -> MutexGuard<'static, Vec<Entry>> {
    STATE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// A point named `name`: waits here if a test holds it and no other thread has taken the hold yet.
pub fn point(name: &'static str) {
    if HOLDS.load(Ordering::Acquire) == 0 {
        return;
    }
    let mut entries = lock();
    let Some(id) = entries
        .iter_mut()
        .find(|entry| entry.name == name && entry.stage == Stage::Armed)
        .map(|entry| {
            entry.stage = Stage::Reached;
            entry.id
        })
    else {
        return;
    };
    tracing::debug!(name, "held at a pause point");
    CHANGED.notify_all();
    while entries
        .iter()
        .any(|entry| entry.id == id && entry.stage == Stage::Reached)
    {
        entries = CHANGED
            .wait(entries)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

/// Holds the next thread that reaches the point `name`. A help for tests; it works in any build.
#[must_use = "the point is held only while the hold lives"]
pub fn hold(name: &'static str) -> Hold {
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    let id = NEXT.fetch_add(1, Ordering::Relaxed);
    lock().push(Entry {
        id,
        name,
        stage: Stage::Armed,
    });
    HOLDS.fetch_add(1, Ordering::AcqRel);
    Hold { id }
}

/// A held point; dropping it lets the thread go on, as [`release`](Hold::release) does.
pub struct Hold {
    id: usize,
}

impl Hold {
    /// Waits up to `timeout` until a thread waits at the point; `false` if none came.
    pub fn reached(&self, timeout: Duration) -> bool {
        let until = Instant::now() + timeout;
        let mut entries = lock();
        loop {
            let reached = entries
                .iter()
                .any(|entry| entry.id == self.id && entry.stage == Stage::Reached);
            if reached {
                return true;
            }
            let left = until.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            entries = CHANGED
                .wait_timeout(entries, left)
                .unwrap_or_else(PoisonError::into_inner)
                .0;
        }
    }

    /// Lets the thread at the point go on; a thread that comes later passes.
    pub fn release(self) {}
}

impl Drop for Hold {
    fn drop(&mut self) {
        let mut entries = lock();
        if let Some(entry) = entries.iter_mut().find(|entry| entry.id == self.id) {
            entry.stage = Stage::Released;
        }
        entries.retain(|entry| entry.id != self.id);
        HOLDS.fetch_sub(1, Ordering::AcqRel);
        drop(entries);
        CHANGED.notify_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc;

    use super::*;

    #[test]
    fn held_point_waits_until_released() {
        let hold = hold("pause-test-held");
        let (sent, received) = mpsc::channel();
        let thread = std::thread::spawn(move || {
            point("pause-test-held");
            let _ = sent.send(());
        });
        assert!(hold.reached(Duration::from_secs(10)));
        assert!(received.recv_timeout(Duration::from_millis(50)).is_err());
        hold.release();
        assert!(received.recv_timeout(Duration::from_secs(10)).is_ok());
        assert!(thread.join().is_ok());
    }

    #[test]
    fn point_without_hold_passes() {
        point("pause-test-free");
        let hold = hold("pause-test-other");
        point("pause-test-free");
        assert!(!hold.reached(Duration::from_millis(10)));
    }
}
