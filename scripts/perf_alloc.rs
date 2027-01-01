//! Benchmark-only counts of successful allocation/reallocation requests on the calling thread.
use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub requests: u64,
    pub requested_bytes: u64,
}

thread_local! {
    static ACTIVE: Cell<Option<Stats>> = const { Cell::new(None) };
}

fn record(bytes: usize) {
    let _ = ACTIVE.try_with(|active| {
        if let Some(mut stats) = active.get() {
            stats.requests = stats.requests.saturating_add(1);
            stats.requested_bytes = stats.requested_bytes.saturating_add(bytes as u64);
            active.set(Some(stats));
        }
    });
}

pub struct Counter;

// SAFETY: operations forward the caller's exact layout to System. Counters never allocate.
unsafe impl GlobalAlloc for Counter {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc(layout) };
        if !ptr.is_null() {
            record(layout.size());
        }
        ptr
    }
    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {
        let ptr = unsafe { System.alloc_zeroed(layout) };
        if !ptr.is_null() {
            record(layout.size());
        }
        ptr
    }
    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, size: usize) -> *mut u8 {
        let ptr = unsafe { System.realloc(ptr, layout, size) };
        if !ptr.is_null() {
            record(size);
        }
        ptr
    }
    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        unsafe { System.dealloc(ptr, layout) };
    }
}

pub fn measure<T>(work: impl FnOnce() -> T) -> (T, Stats) {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            ACTIVE.with(|active| active.set(None));
        }
    }
    ACTIVE.with(|active| {
        assert!(active.get().is_none(), "nested allocation measurement");
        active.set(Some(Stats::default()));
    });
    let reset = Reset;
    let result = work();
    let stats = ACTIVE.with(|active| active.get().unwrap());
    drop(reset);
    (result, stats)
}
