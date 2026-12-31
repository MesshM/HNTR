//! The walk's helper: a thread of ours that looks at blocks of a walk while the walk's thread commits them in order
//! (`larp-rt-gather`, `handover`). Parked between walks; woken at a walk's begin; inside a walk only between the board's
//! open and its close. A helper never asks the title what answers by the thread's kind: the strands' fade is worked out for
//! the walk thread's kind, which comes with the job; what is left makes the record's look void, and the walk's thread makes
//! it again at the record's turn. Nothing of a helper's own thread storage is written.
//!
//! It runs at the ordinary priority, below every thread of the title's frame: where no processor is free it does not run,
//! and the walk is the walk alone. Only while the walk's thread sleeps for it at the walk's end does it stand above them,
//! for a few records.
//!
//! What cannot be done with a helper is done without: no thread, no storage of the title on the walk's thread, more blocks
//! than the board has.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/rt_gather/helpers.rs`), Copyright (C) 2026 the EngineHook project,
//! GPL-3.0-or-later. EngineHook ends the process where this goes on without the helper.

use std::cell::UnsafeCell;
use std::os::windows::io::AsRawHandle;
use std::sync::OnceLock;
use std::sync::atomic::{
    AtomicBool, AtomicU64,
    Ordering::{Relaxed, SeqCst},
};
use std::thread::JoinHandle;
use std::time::Duration;

use larp_rt_gather::handover::{Board, From};
use larp_rt_gather::head::Head;
use larp_rt_gather::mem::Process;
use larp_rt_gather::title::{Elsewhere, unanswered};
use larp_rt_gather::walk::{Looks, look_block_while};
use larp_rt_gather::world::World;
use windows_sys::Win32::System::Threading::{
    SetThreadPriority, THREAD_PRIORITY_NORMAL, THREAD_PRIORITY_TIME_CRITICAL,
};

use super::asked::Asked;
use super::places::Places;
use super::{BLOCK, calls_a_walk};

/// Walks that can have the helper at the same time: the title walks its scenes on more than one thread.
const DESKS: usize = 2;
/// The blocks a board holds: scenes of up to this many blocks of records take the helper.
const ROOM: usize = 256;

/// Our walks; those with the helper; their blocks, the ones the walk's thread looked at itself and, of these, the ones a
/// helper held too long; the records looked at again by the question a helper could not ask.
pub(super) static WALKS: AtomicU64 = AtomicU64::new(0);
static HELPED: AtomicU64 = AtomicU64::new(0);
static BLOCKS: AtomicU64 = AtomicU64::new(0);
static OWN: AtomicU64 = AtomicU64::new(0);
static DROPPED: AtomicU64 = AtomicU64::new(0);
static LATE: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// What a helper needs of the walk it is inside.
#[derive(Clone, Copy)]
struct Job {
    scene: u64,
    world: World,
    head: Head,
    /// The walk's end: no record from here on is read.
    end: u32,
    /// The walk thread's MXCSR.
    mxcsr: u32,
    /// The walk thread's kind in the title's storage.
    kind: u32,
}

/// One walk's board, held by one walk at a time.
struct Desk {
    held: AtomicBool,
    board: Board<Looks>,
    job: UnsafeCell<Option<Job>>,
}

// SAFETY: the job is written by the walk that holds the desk, while its board is closed and no helper is inside; the helper
// reads it only inside.
unsafe impl Sync for Desk {}

fn mxcsr() -> u32 {
    let mut value = 0u32;
    // SAFETY: stores the register in the local.
    unsafe {
        std::arch::asm!("stmxcsr [{}]", in(reg) &raw mut value, options(nostack, preserves_flags))
    };
    value
}

fn set_mxcsr(value: u32) {
    // SAFETY: loads the register from the local; the value was read from the same register on the walk's thread.
    unsafe {
        std::arch::asm!("ldmxcsr [{}]", in(reg) &raw const value, options(nostack, preserves_flags, readonly))
    };
}

fn desks() -> &'static [Desk; DESKS] {
    static DESK: OnceLock<[Desk; DESKS]> = OnceLock::new();
    DESK.get_or_init(|| {
        std::array::from_fn(|_| Desk {
            held: AtomicBool::new(false),
            board: Board::new(ROOM, 1, Looks::default),
            job: UnsafeCell::new(None),
        })
    })
}

/// The helper, made at the first walk that takes it: before it nothing of a scene exists. It lives as long as the process.
/// One: EngineHook measured two and three, and the second took 2 % more off the walk. `None`: the system gave no thread, or
/// it has ended.
fn helper(places: &'static Places) -> Option<&'static JoinHandle<()>> {
    static HELPER: OnceLock<Option<JoinHandle<()>>> = OnceLock::new();
    let made = HELPER.get_or_init(|| {
        let desks = desks();
        std::thread::Builder::new()
            .name("rt-gather-helper".into())
            .spawn(move || run(desks, places))
            .inspect_err(|error| tracing::warn!(%error, "RT gather: no thread for the helper; the walks go without"))
            .ok()
    });
    made.as_ref().filter(|helper| !helper.is_finished())
}

/// A helper inside a desk's walk. It goes out however its look ends: the walk's thread waits for it at the walk's end.
struct Inside(&'static Desk);

impl Drop for Inside {
    fn drop(&mut self) {
        self.0.board.leave(0);
    }
}

/// The helper's life.
fn run(desks: &'static [Desk; DESKS], places: &'static Places) {
    // SAFETY: the helper reads the title's memory only inside a walk, where the walk's thread reads the same.
    let m = unsafe { Process::new() };
    let asked = Asked(places);
    loop {
        let mut looked = 0;
        for desk in desks {
            if !desk.board.enter(0) {
                continue;
            }
            let _inside = Inside(desk);
            // SAFETY: inside the walk: the job is the walk's and is not written again until this helper has left.
            let Some(job) = (unsafe { *desk.job.get() }) else {
                continue;
            };
            set_mxcsr(job.mxcsr);
            let title = Elsewhere::new(&asked, job.kind);
            looked += desk.board.help(|k, rows, hold| {
                rows.clear();
                rows.afar = true;
                let from = k as u32 * BLOCK;
                let to = job.end.min(from + BLOCK);
                look_block_while(
                    &m,
                    &title,
                    &job.world,
                    &job.head,
                    job.scene,
                    from,
                    to,
                    rows,
                    || hold.on(),
                );
            });
        }
        if looked == 0 {
            std::thread::park();
        }
    }
}

/// A walk with the helper, from the board's open to its close.
pub(super) struct Helped {
    helper: &'static JoinHandle<()>,
    desk: &'static Desk,
    blocks: usize,
    /// Looks the walk's thread made itself, and those of them made again because the helper held the block too long.
    own: u64,
    dropped: u64,
}

/// Whether a walk of so many blocks has a board and work for a helper.
fn fits(blocks: usize) -> bool {
    (2..=ROOM).contains(&blocks)
}

/// The walk's thread, before its first block: the helper for a walk of `end` records, `None` when it runs without.
pub(super) fn open(
    places: &'static Places,
    scene: u64,
    world: World,
    head: Head,
    end: u32,
) -> Option<Helped> {
    let blocks = end.div_ceil(BLOCK) as usize;
    if !fits(blocks) {
        return None;
    }
    let kind = places.thread_kind()?;
    let helper = helper(places)?;
    let free = |desk: &&Desk| {
        desk.held
            .compare_exchange(false, true, SeqCst, SeqCst)
            .is_ok()
    };
    let desk = desks().iter().find(free)?;
    // SAFETY: the desk is this walk's and its board is closed: no helper is inside.
    unsafe {
        *desk.job.get() = Some(Job {
            scene,
            world,
            head,
            end,
            mxcsr: mxcsr(),
            kind,
        })
    };
    desk.board.open(blocks);
    helper.thread().unpark();
    Some(Helped {
        helper,
        desk,
        blocks,
        own: 0,
        dropped: 0,
    })
}

/// The walk's thread sleeps for the helper (`up`), or has it out again. The title's threads wait for a processor by the
/// dozen, many at the priority of the walk's own thread: behind them the helper would wait for turns of a time slice. So
/// for the few records it still looks at it stands above them all, and then goes back.
fn lift(helper: &JoinHandle<()>, up: bool) {
    let to = if up {
        THREAD_PRIORITY_TIME_CRITICAL
    } else {
        THREAD_PRIORITY_NORMAL
    };
    // SAFETY: the live handle of a thread of ours.
    unsafe { SetThreadPriority(helper.as_raw_handle(), to) };
}

impl Helped {
    /// The rows of block `k` for the commit, the blocks before it fetched. `own`: the walk thread's rows, for a block the
    /// helper holds too long.
    pub(super) fn fetch<'a>(
        &mut self,
        k: usize,
        own: &'a mut Looks,
        mut look: impl FnMut(usize, &mut Looks),
    ) -> &'a Looks {
        let mut looked = 0;
        let desk: &'static Desk = self.desk;
        let (rows, from) = desk.board.fetch(k, own, |k, rows| {
            looked += 1;
            look(k, rows);
        });
        self.own += looked;
        self.dropped += u64::from(from == From::Own);
        rows
    }

    /// The walk's end: no helper is inside when this returns, however long that takes. The title frees and changes what the
    /// helper reads once the walk is over. `late`: the records whose look the walk's thread made again, by the question a
    /// helper could not ask.
    pub(super) fn close(self, late: [u32; 4]) {
        // Never `Err`: the patience has no end.
        let _ = self
            .desk
            .board
            .close_within(Duration::MAX, |_, up| lift(self.helper, up));
        self.desk.held.store(false, SeqCst);
        HELPED.fetch_add(1, Relaxed);
        BLOCKS.fetch_add(self.blocks as u64, Relaxed);
        OWN.fetch_add(self.own, Relaxed);
        DROPPED.fetch_add(self.dropped, Relaxed);
        for (sum, late) in LATE.iter().zip(late) {
            sum.fetch_add(late.into(), Relaxed);
        }
    }
}

pub(super) fn report_exit() {
    let n = |count: &AtomicU64| count.load(Relaxed);
    let (walks, helped) = (n(&WALKS), n(&HELPED));
    tracing::info!(walks, helped, "RT gather: our walks");
    if helped != 0 {
        let again: Vec<_> = unanswered::NAMES
            .iter()
            .zip(&LATE)
            .map(|(name, late)| (*name, n(late)))
            .collect();
        tracing::info!(
            blocks_a_walk = calls_a_walk(n(&BLOCKS), helped),
            own_blocks_a_walk = calls_a_walk(n(&OWN), helped),
            dropped_blocks = n(&DROPPED),
            looked_again = ?again,
            "RT gather: the helper"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_walk_of_one_block_or_of_more_than_the_board_has_goes_without() {
        assert_eq!(
            [0, 1, 2, ROOM, ROOM + 1].map(fits),
            [false, false, true, true, false]
        );
    }

    #[test]
    fn the_float_state_of_the_walks_thread_can_be_given_to_another() {
        let mine = mxcsr();
        // Flush to zero, as a title's thread may have it.
        let other = mine | 0x8000;
        let seen = std::thread::spawn(move || {
            set_mxcsr(other);
            mxcsr()
        });
        assert_eq!(seen.join().unwrap(), other);
        assert_eq!(mxcsr(), mine);
    }

    #[test]
    fn a_helper_stands_above_the_title_only_while_it_is_slept_for() {
        use windows_sys::Win32::System::Threading::GetThreadPriority;
        let (send, wait) = std::sync::mpsc::channel::<()>();
        let helper = std::thread::spawn(move || wait.recv().unwrap_or(()));
        // SAFETY: the live handle of the thread just made.
        let of = |helper: &JoinHandle<()>| unsafe { GetThreadPriority(helper.as_raw_handle()) };
        lift(&helper, true);
        assert_eq!(of(&helper), THREAD_PRIORITY_TIME_CRITICAL);
        lift(&helper, false);
        assert_eq!(of(&helper), THREAD_PRIORITY_NORMAL);
        drop(send);
        helper.join().unwrap();
    }

    #[test]
    fn a_helper_whose_look_ends_badly_still_goes_out() {
        let desk: &'static Desk = &desks()[DESKS - 1];
        desk.board.open(2);
        let failed = std::thread::spawn(move || {
            assert!(desk.board.enter(0));
            let _inside = Inside(desk);
            panic!("a look that ends badly (on purpose)");
        });
        assert!(failed.join().is_err());
        assert!(
            desk.board
                .close_within(Duration::from_secs(5), |_, _| ())
                .is_ok(),
            "nobody is inside"
        );
    }
}
