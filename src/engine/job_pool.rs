//! Unified prioritized background job pool for NoteTypeSys.
//!
//! Replaces ad-hoc `std::thread::spawn` calls with a small, bounded pool of persistent worker
//! threads that drain `Interactive` tasks (Quick Look, page hydration, thumbnails) ahead of
//! `Background` tasks (manifest patches, duplication, indexing, exports).
//!
//! Zero external dependencies — built purely on `std::sync` + `std::thread`.

use std::collections::VecDeque;
use std::sync::{
    Arc, Condvar, Mutex, OnceLock,
    atomic::{AtomicBool, Ordering},
};

/// Scheduling lane for background work.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Priority {
    /// User-visible, latency-sensitive work (Quick Look, progressive open, thumbnails).
    Interactive,
    /// Non-blocking housekeeping (manifest patching, duplication, exports, cache cleanup).
    Background,
}

/// Cooperative cancellation token shared between the UI caller and a queued/running job.
#[derive(Clone, Default)]
pub struct CancelToken {
    flag: Arc<AtomicBool>,
}

impl CancelToken {
    pub fn new() -> Self {
        Self {
            flag: Arc::new(AtomicBool::new(false)),
        }
    }

    pub fn from_arc(flag: Arc<AtomicBool>) -> Self {
        Self { flag }
    }

    #[inline]
    pub fn cancel(&self) {
        self.flag.store(true, Ordering::Relaxed);
    }

    #[inline]
    pub fn is_cancelled(&self) -> bool {
        self.flag.load(Ordering::Relaxed)
    }

    #[allow(dead_code)]
    pub fn as_arc(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.flag)
    }
}

type Task = Box<dyn FnOnce() + Send + 'static>;

struct Queue {
    interactive: VecDeque<(CancelToken, Task)>,
    background: VecDeque<(CancelToken, Task)>,
    shutdown: bool,
}

/// Bounded multi-priority worker pool.
pub struct JobPool {
    state: Arc<(Mutex<Queue>, Condvar)>,
}

impl JobPool {
    /// Process-wide NoteTypeSys background job pool, lazily initialized with `(cores / 2).clamp(2, 6)` workers.
    pub fn global() -> &'static Self {
        static GLOBAL: OnceLock<JobPool> = OnceLock::new();
        GLOBAL.get_or_init(|| {
            let cores = std::thread::available_parallelism()
                .map(|n| n.get())
                .unwrap_or(4);
            let workers = (cores / 3).clamp(2, 3);
            Self::with_workers("notesys-job", workers)
        })
    }

    /// Create an isolated pool with `workers` persistent threads (used by [`Self::global`] and tests).
    pub fn with_workers(prefix: &str, workers: usize) -> Self {
        let state = Arc::new((
            Mutex::new(Queue {
                interactive: VecDeque::new(),
                background: VecDeque::new(),
                shutdown: false,
            }),
            Condvar::new(),
        ));
        let count = workers.max(1);
        for idx in 0..count {
            let st = Arc::clone(&state);
            let name = format!("{prefix}-{idx}");
            let _ = std::thread::Builder::new()
                .name(name)
                .stack_size(4 * 1024 * 1024)
                .spawn(move || worker_loop(st));
        }
        Self { state }
    }

    /// Enqueue a task on the specified priority lane with an optional cooperative [`CancelToken`].
    pub fn submit(
        &self,
        priority: Priority,
        cancel: CancelToken,
        task: impl FnOnce() + Send + 'static,
    ) {
        let (lock, cv) = &*self.state;
        if let Ok(mut q) = lock.lock() {
            if q.shutdown {
                return;
            }
            let entry = (cancel, Box::new(task) as Task);
            match priority {
                Priority::Interactive => q.interactive.push_back(entry),
                Priority::Background => q.background.push_back(entry),
            }
            cv.notify_one();
        }
    }

    /// Convenience wrapper for latency-sensitive interactive work.
    pub fn spawn_interactive(&self, cancel: CancelToken, task: impl FnOnce() + Send + 'static) {
        self.submit(Priority::Interactive, cancel, task);
    }

    /// Convenience wrapper for fire-and-forget background work.
    pub fn spawn_background(&self, task: impl FnOnce() + Send + 'static) {
        self.submit(Priority::Background, CancelToken::new(), task);
    }
}

fn worker_loop(state: Arc<(Mutex<Queue>, Condvar)>) {
    let (lock, cv) = &*state;
    loop {
        let next = {
            let Ok(mut q) = lock.lock() else {
                return;
            };
            loop {
                if let Some(item) = q.interactive.pop_front() {
                    break Some(item);
                }
                if let Some(item) = q.background.pop_front() {
                    break Some(item);
                }
                if q.shutdown {
                    break None;
                }
                q = match cv.wait(q) {
                    Ok(g) => g,
                    Err(e) => e.into_inner(),
                };
            }
        };
        let Some((cancel, task)) = next else {
            return;
        };
        if cancel.is_cancelled() {
            continue;
        }
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(task));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;
    use std::time::Duration;

    #[test]
    fn interactive_priority_runs_ahead_of_queued_background_jobs() {
        let pool = JobPool::with_workers("test-prio", 1);
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let (order_tx, order_rx) = mpsc::channel::<&'static str>();

        pool.spawn_background(move || {
            let _ = gate_rx.recv_timeout(Duration::from_secs(2));
        });
        std::thread::sleep(Duration::from_millis(15));

        let tx_bg = order_tx.clone();
        pool.spawn_background(move || {
            let _ = tx_bg.send("bg");
        });
        let tx_int = order_tx.clone();
        pool.spawn_interactive(CancelToken::new(), move || {
            let _ = tx_int.send("interactive");
        });

        let _ = gate_tx.send(());
        let first = order_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("first");
        let second = order_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("second");
        assert_eq!((first, second), ("interactive", "bg"));
    }

    #[test]
    fn cancel_token_skips_queued_job_without_executing() {
        let pool = JobPool::with_workers("test-cancel", 1);
        let (gate_tx, gate_rx) = mpsc::channel::<()>();
        let ran = Arc::new(AtomicBool::new(false));
        let ran_bg = Arc::clone(&ran);
        let (done_tx, done_rx) = mpsc::channel::<()>();

        pool.spawn_background(move || {
            let _ = gate_rx.recv_timeout(Duration::from_secs(2));
        });
        std::thread::sleep(Duration::from_millis(15));

        let token = CancelToken::new();
        pool.submit(Priority::Background, token.clone(), move || {
            ran_bg.store(true, Ordering::Relaxed);
        });
        token.cancel();
        pool.spawn_background(move || {
            let _ = done_tx.send(());
        });

        let _ = gate_tx.send(());
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("sentinel");
        assert!(
            !ran.load(Ordering::Relaxed),
            "cancelled job must not execute"
        );
    }
}
