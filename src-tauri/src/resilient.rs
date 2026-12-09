//! Background workers that restart instead of dying.
//!
//! A panic on a worker thread used to end that thread for good while Zima kept running: the dock stayed on
//! screen but stopped taking clicks, hiding over games or updating its stats until the next restart. Workers
//! started with [`spawn_supervised`] are restarted after a short pause instead (longer each time it keeps
//! failing, at most a minute), and the panic is logged.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::time::{Duration, Instant};

thread_local! {
    static SUPERVISED: Cell<bool> = const { Cell::new(false) };
}

/// The current thread is a supervised worker: a panic here is recovered, so the crash hooks must not tear
/// down the session (restore the taskbar, end the process).
pub fn recoverable() -> bool {
    SUPERVISED.with(Cell::get)
}

const FIRST_PAUSE: Duration = Duration::from_secs(1);
const MAX_PAUSE: Duration = Duration::from_secs(60);
/// A run this long counts as healthy: the next failure starts the pauses over.
const HEALTHY_RUN: Duration = Duration::from_secs(300);

/// Pause before restart number `failures` (1-based): 1, 2, 4 ... seconds, at most [`MAX_PAUSE`].
pub fn pause_after(failures: u32) -> Duration {
    FIRST_PAUSE
        .saturating_mul(1u32 << failures.saturating_sub(1).min(6))
        .min(MAX_PAUSE)
}

/// Start `work` on a named thread; restart it whenever it panics. A `work` that returns ends the thread.
pub fn spawn_supervised<F>(name: &str, work: F) -> std::io::Result<std::thread::JoinHandle<()>>
where
    F: Fn() + Send + 'static,
{
    let label = name.to_string();
    std::thread::Builder::new()
        .name(label.clone())
        .spawn(move || {
            SUPERVISED.with(|s| s.set(true));
            let mut failures = 0u32;
            loop {
                let started = Instant::now();
                if catch_unwind(AssertUnwindSafe(&work)).is_ok() {
                    return;
                }
                if started.elapsed() >= HEALTHY_RUN {
                    failures = 0;
                }
                failures += 1;
                let pause = pause_after(failures);
                eprintln!(
                    "[zima] {label} stopped unexpectedly; restarting in {} s",
                    pause.as_secs()
                );
                crate::diagnostics::note(
                    "worker",
                    "warn",
                    &format!("{label} panicked (#{failures}); restarted"),
                );
                std::thread::sleep(pause);
            }
        })
}

#[cfg(test)]
mod tests {
    use super::{pause_after, recoverable, spawn_supervised};
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::time::Duration;

    #[test]
    fn pauses_grow_and_stop_at_a_minute() {
        assert_eq!(pause_after(1), Duration::from_secs(1));
        assert_eq!(pause_after(2), Duration::from_secs(2));
        assert_eq!(pause_after(3), Duration::from_secs(4));
        assert_eq!(pause_after(7), Duration::from_secs(60));
        assert_eq!(pause_after(500), Duration::from_secs(60));
    }

    #[test]
    fn a_worker_that_panics_is_started_again() {
        let runs = Arc::new(AtomicU32::new(0));
        let seen = runs.clone();
        let handle = spawn_supervised("zima-test-worker", move || {
            assert!(recoverable());
            if seen.fetch_add(1, Ordering::SeqCst) == 0 {
                panic!("first run fails");
            }
        })
        .unwrap();
        handle.join().unwrap();
        assert_eq!(runs.load(Ordering::SeqCst), 2);
        assert!(!recoverable(), "only the worker thread is supervised");
    }
}
