//! What the presenting thread does for the counter allocates nothing.

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;

use larp_overlay::meter::{FrameRing, History};

struct Counting;

thread_local! {
    static MADE: Cell<u64> = const { Cell::new(0) };
}

// SAFETY: every call goes to the system's allocator as it came.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        MADE.set(MADE.get() + 1);
        // SAFETY: the caller's contract.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, at: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract.
        unsafe { System.dealloc(at, layout) }
    }
}

#[global_allocator]
static ALLOCATOR: Counting = Counting;

#[test]
fn noting_a_frame_allocates_nothing_while_the_worker_reads() {
    static RING: FrameRing = FrameRing::new();
    let mut history = History::new(&RING);
    let before = MADE.get();
    for i in 0..10_000u64 {
        RING.note(i * 1_000_000, i);
    }
    assert_eq!(MADE.get(), before);
    assert!(history.read(&RING));
    assert!(MADE.get() > before, "the counter counts");
}
