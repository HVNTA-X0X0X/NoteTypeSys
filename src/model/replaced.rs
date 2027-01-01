//! A notebook's file has two writers: the saver and a cloud sync. This keeps them apart, and
//! remembers that a sync has put another file in the place of the one an open notebook came from,
//! so that the open notebook takes those changes in before it is saved over them.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, LazyLock, Mutex, MutexGuard};

use uuid::Uuid;

#[derive(Default)]
struct Entry {
    lock: Arc<Mutex<()>>,
    turn: u64,
    /// Set until the open notebook has taken the new file in: a copy of the file as it was before,
    /// if one could be kept.
    waiting: Option<Option<PathBuf>>,
}

static FILES: LazyLock<Mutex<HashMap<Uuid, Entry>>> = LazyLock::new(Default::default);

fn entry<T>(id: Uuid, with: impl FnOnce(&mut Entry) -> T) -> T {
    let mut files: MutexGuard<_> = FILES.lock().unwrap_or_else(|e| e.into_inner());
    with(files.entry(id).or_default())
}

/// Hold this while writing the file of a notebook. Never during a transfer: a save waits for it.
pub fn lock(id: Uuid) -> Arc<Mutex<()>> {
    entry(id, |e| e.lock.clone())
}

/// How often a sync has replaced the file. A snapshot from an earlier turn must not be written.
pub fn turn(id: Uuid) -> u64 {
    entry(id, |e| e.turn)
}

/// A sync has just replaced the file; `before` is a copy of the old one. Call with the lock held.
pub fn replaced(id: Uuid, before: Option<PathBuf>) {
    entry(id, |e| {
        e.turn += 1;
        // The open notebook still comes from the oldest one it has not taken in.
        e.waiting.get_or_insert(before);
    });
}

pub fn is_waiting(id: Uuid) -> bool {
    entry(id, |e| e.waiting.is_some())
}

/// The file before the first replacement that was not taken in yet. Clears the mark.
pub fn take(id: Uuid) -> Option<Option<PathBuf>> {
    entry(id, |e| e.waiting.take())
}
