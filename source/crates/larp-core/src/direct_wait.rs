//! Waiting on an address with the two system calls under `WaitOnAddress` (`LARP_DIRECT_WAITS=1`, off).
//!
//! `WaitOnAddress` keeps a table of its own of who sleeps where, spins before it sleeps and takes its time in whole
//! milliseconds. Here the table is ours: a sleeper stands in it under its address and sleeps on a flag of its own
//! thread, and a wake alerts just the threads it takes out. A wake nobody waits for takes no lock, and a wait ends
//! within 100 ns of what was asked, not at the next millisecond.
//!
//! Both sides of an address must come through here or neither: `WakeByAddress*` does not find these sleepers. So
//! [`wait`] and [`wake`] say `None`/`false` when this is off or the calls are missing, for the whole run, and the
//! caller goes on with Windows' own pair.
//!
//! From WingVIn 0.1.22 (`crates/pengvin-linux/src/futex_windows.rs`), by maxwell_wingvin and the PengVIn contributors,
//! GPL-3.0-or-later; reduced to one address of 1 to 8 bytes for each wait.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU8, AtomicU16, AtomicU32, AtomicU64, Ordering, fence};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

const BUCKETS: usize = 1024;

struct Sleeper {
    at: usize,
    /// The sleeping thread's flag. Alive while the entry stands: its thread takes the entry out before it goes on.
    flag: *const AtomicU32,
    thread: u32,
}

// SAFETY: the flag is an atomic of a thread that cannot leave its wait while the entry is in the table.
unsafe impl Send for Sleeper {}

#[repr(align(64))]
struct Bucket {
    /// Sleepers here or about to be: a wake that sees none takes no lock.
    count: AtomicU32,
    sleepers: Mutex<Vec<Sleeper>>,
}

static TABLE: [Bucket; BUCKETS] =
    [const { Bucket { count: AtomicU32::new(0), sleepers: Mutex::new(Vec::new()) } }; BUCKETS];

impl Bucket {
    fn of(at: usize) -> &'static Self {
        &TABLE[(at >> 2).wrapping_mul(0x9e37_79b9_7f4a_7c15) >> (usize::BITS - BUCKETS.trailing_zeros())]
    }

    fn lock(&self) -> MutexGuard<'_, Vec<Sleeper>> {
        self.sleepers.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Puts this thread to the sleepers at `at`, unless `same` says the value has changed.
    fn enter(at: usize, same: impl Fn() -> bool, flag: &AtomicU32, thread: u32) -> bool {
        let bucket = Self::of(at);
        bucket.count.fetch_add(1, Ordering::SeqCst);
        // With the fence in `wake`: either the waker sees this count, or this look sees its value.
        fence(Ordering::SeqCst);
        let mut sleepers = bucket.lock();
        if !same() {
            drop(sleepers);
            bucket.count.fetch_sub(1, Ordering::Relaxed);
            return false;
        }
        sleepers.push(Sleeper { at, flag, thread });
        true
    }

    /// Takes this thread out again, if no wake has.
    fn leave(at: usize, flag: &AtomicU32) {
        let bucket = Self::of(at);
        let mut sleepers = bucket.lock();
        if let Some(i) = sleepers.iter().position(|s| s.at == at && std::ptr::eq(s.flag, flag)) {
            sleepers.remove(i);
            drop(sleepers);
            bucket.count.fetch_sub(1, Ordering::Relaxed);
        }
    }
}

/// A thread's flag: it runs, a wake has come, it asks the system for sleep.
const RUNS: u32 = 0;
const WOKEN: u32 = 1;
const SLEEPS: u32 = 2;

/// `STATUS_ALERTED`.
const ALERTED: i32 = 0x101;

#[derive(Clone, Copy)]
struct Calls {
    wait: unsafe extern "system" fn(*const c_void, *const i64) -> i32,
    alert: unsafe extern "system" fn(usize) -> i32,
}

fn find() -> Option<Calls> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let ntdll: Vec<u16> = "ntdll.dll\0".encode_utf16().collect();
    // SAFETY: names that end in a zero, and the shapes ntdll has given both calls since Windows 8.
    unsafe {
        let ntdll = GetModuleHandleW(ntdll.as_ptr());
        if ntdll.is_null() {
            return None;
        }
        type Procedure = unsafe extern "system" fn() -> isize;
        let wait = GetProcAddress(ntdll, c"NtWaitForAlertByThreadId".as_ptr().cast())?;
        let alert = GetProcAddress(ntdll, c"NtAlertThreadByThreadId".as_ptr().cast())?;
        Some(Calls {
            wait: std::mem::transmute::<Procedure, unsafe extern "system" fn(*const c_void, *const i64) -> i32>(wait),
            alert: std::mem::transmute::<Procedure, unsafe extern "system" fn(usize) -> i32>(alert),
        })
    }
}

/// Decided once: the two sides of an address may never disagree.
fn calls() -> Option<Calls> {
    static CALLS: OnceLock<Option<Calls>> = OnceLock::new();
    *CALLS.get_or_init(|| {
        if std::env::var("LARP_DIRECT_WAITS").ok().is_none_or(|v| v.trim() != "1") {
            return None;
        }
        let found = find();
        match found {
            Some(_) => tracing::info!("direct waits: on (LARP_DIRECT_WAITS)"),
            None => tracing::warn!("direct waits: this Windows does not give the calls; its own waits are used"),
        }
        found
    })
}

/// Whether [`wait`] and [`wake`] do the work in this run.
pub fn on() -> bool {
    calls().is_some()
}

fn ticks_left(end: Option<Instant>) -> Option<i64> {
    // Units of 100 ns, rounded up: a wait must not end before its time.
    end.map(|end| end.saturating_duration_since(Instant::now()).as_nanos().div_ceil(100).min(i64::MAX as u128) as i64)
}

/// Sleeps until a waker sets `flag` or `end`; whether it was set.
fn sleep(calls: Calls, flag: &AtomicU32, end: Option<Instant>) -> bool {
    if flag.compare_exchange(RUNS, SLEEPS, Ordering::AcqRel, Ordering::Acquire).is_err() {
        return true;
    }
    loop {
        let left = ticks_left(end);
        // Awake again, unless the wake came just now.
        if left == Some(0) && flag.compare_exchange(SLEEPS, RUNS, Ordering::AcqRel, Ordering::Acquire).is_ok() {
            return false;
        }
        // Who wakes a sleeper also alerts it, once. The alert must be taken here even when the flag tells of the wake
        // first: left over, it would end the next wait of this thread inside Windows' own locks.
        let coming = flag.load(Ordering::Acquire) == WOKEN;
        // Below zero: from now on.
        let time = left.map(|left| -left);
        let time = time.as_ref().filter(|_| !coming).map_or(std::ptr::null(), std::ptr::from_ref);
        // SAFETY: the address is only a mark for debuggers; the time is read before the call returns.
        let status = unsafe { (calls.wait)(flag.as_ptr().cast(), time) };
        if status == ALERTED && flag.load(Ordering::Acquire) == WOKEN {
            return true;
        }
    }
}

/// Whether the value at `address` is still the one at `compare`. Another size never is.
///
/// # Safety
/// Both are readable and aligned for `size` bytes.
unsafe fn same(address: *const c_void, compare: *const c_void, size: usize) -> bool {
    // SAFETY: by contract; the atomics are read only.
    unsafe {
        match size {
            1 => AtomicU8::from_ptr(address.cast_mut().cast()).load(Ordering::SeqCst) == compare.cast::<u8>().read(),
            2 => AtomicU16::from_ptr(address.cast_mut().cast()).load(Ordering::SeqCst) == compare.cast::<u16>().read(),
            4 => AtomicU32::from_ptr(address.cast_mut().cast()).load(Ordering::SeqCst) == compare.cast::<u32>().read(),
            8 => AtomicU64::from_ptr(address.cast_mut().cast()).load(Ordering::SeqCst) == compare.cast::<u64>().read(),
            _ => false,
        }
    }
}

fn wait_with(calls: Calls, at: usize, same: impl Fn() -> bool, timeout_ms: u32) -> bool {
    thread_local! {
        static FLAG: AtomicU32 = const { AtomicU32::new(RUNS) };
    }
    let end = (timeout_ms != u32::MAX).then(|| Instant::now() + Duration::from_millis(u64::from(timeout_ms)));
    FLAG.with(|flag| {
        flag.store(RUNS, Ordering::Relaxed);
        // SAFETY: no arguments; this thread's own number.
        let thread = unsafe { windows_sys::Win32::System::Threading::GetCurrentThreadId() };
        if !Bucket::enter(at, same, flag, thread) {
            return true;
        }
        sleep(calls, flag, end);
        Bucket::leave(at, flag);
        // A wake taken while the entry went counts: the waker was told so.
        flag.load(Ordering::Acquire) == WOKEN
    })
}

/// `WaitOnAddress`: sleeps while `address` holds the value at `compare`, until a [`wake`] or `timeout_ms`
/// (`u32::MAX`: without end). `Some(false)` when the time ran out, `None` when this is off and nothing was done.
///
/// # Safety
/// `address` and `compare` are readable and aligned for `size` bytes (1, 2, 4 or 8) for the whole call.
pub unsafe fn wait(address: *const c_void, compare: *const c_void, size: usize, timeout_ms: u32) -> Option<bool> {
    let calls = calls()?;
    // SAFETY: by contract.
    Some(wait_with(calls, address as usize, || unsafe { same(address, compare, size) }, timeout_ms))
}

fn wake_with(calls: Calls, at: usize, most: u32) -> u32 {
    let bucket = Bucket::of(at);
    fence(Ordering::SeqCst);
    let mut woken = 0;
    while woken < most && bucket.count.load(Ordering::SeqCst) != 0 {
        let mut sleepers = bucket.lock();
        let Some(i) = sleepers.iter().position(|s| s.at == at) else { break };
        let Sleeper { flag, thread, .. } = sleepers.remove(i);
        // SAFETY: the sleeper cannot leave its wait before it has had this lock.
        let was = unsafe { (*flag).swap(WOKEN, Ordering::AcqRel) };
        drop(sleepers);
        bucket.count.fetch_sub(1, Ordering::Relaxed);
        woken += 1;
        if was == SLEEPS {
            // SAFETY: a number; a thread that has ended since is not found.
            unsafe { (calls.alert)(thread as usize) };
        }
    }
    woken
}

/// `WakeByAddressSingle` (`most` 1) or `WakeByAddressAll` (`u32::MAX`). `false` when this is off and nothing was done.
pub fn wake(address: *const c_void, most: u32) -> bool {
    let Some(calls) = calls() else { return false };
    wake_with(calls, address as usize, most);
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    fn wait_word(calls: Calls, word: &AtomicU32, held: u32, ms: u32) -> bool {
        wait_with(calls, word.as_ptr() as usize, || word.load(Ordering::SeqCst) == held, ms)
    }

    #[test]
    fn a_changed_value_is_not_waited_for() {
        let word = AtomicU32::new(1);
        assert!(wait_word(find().unwrap(), &word, 0, u32::MAX));
    }

    #[test]
    fn a_wait_ends_with_its_time_and_not_before() {
        let word = AtomicU32::new(0);
        let start = Instant::now();
        assert!(!wait_word(find().unwrap(), &word, 0, 5));
        assert!(start.elapsed() >= Duration::from_millis(5));
    }

    #[test]
    fn every_change_reaches_the_other_thread() {
        const TURNS: u32 = 20_000;
        let calls = find().unwrap();
        let word = AtomicU32::new(0);
        let turns = |mine: u32| {
            for turn in (mine..TURNS).step_by(2) {
                loop {
                    let now = word.load(Ordering::SeqCst);
                    if now == turn {
                        break;
                    }
                    wait_word(calls, &word, now, u32::MAX);
                }
                word.store(turn + 1, Ordering::SeqCst);
                wake_with(calls, word.as_ptr() as usize, u32::MAX);
            }
        };
        std::thread::scope(|s| {
            s.spawn(|| turns(0));
            s.spawn(|| turns(1));
        });
        assert_eq!(word.load(Ordering::SeqCst), TURNS);
    }

    #[test]
    fn values_of_every_size_are_compared_and_others_refused() {
        let (value, other) = (0x0102_0304_0506_0708_u64, 0x1102_0304_0506_0709_u64);
        let at = |v: &u64| std::ptr::from_ref(v).cast();
        for size in [1, 2, 4, 8] {
            // SAFETY: both hold eight aligned bytes.
            unsafe {
                assert!(same(at(&value), at(&value), size));
                assert!(!same(at(&value), at(&other), size));
            }
        }
        // SAFETY: nothing is read for a size that is not one.
        assert!(!unsafe { same(at(&value), at(&value), 3) });
    }
}
