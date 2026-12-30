//! Ends the story introduction of a fresh world, which would take the player over two minutes later.
//!
//! What to end and when comes from VIrage 1.0.0 (`crates/asi/src/startup.rs`, GPL-3.0-or-later). Its threads are ended with
//! the title's own TERMINATE_THREAD, never the one that is running.
use super::{GET_ID_OF_THIS_THREAD, IS_SCREEN_FADED_IN, Native, PLAYER_PED_ID, RENDER_SCRIPT_CAMS, call_native};

const TERMINATE_THREAD: Native = Native { rva: 0x4468B10, cells: 1 };

// The list of script threads and the fields read of one; `direct::READ_ONLY` proves them.
const THREADS: usize = 0x9DF_7858;
const THREAD_COUNT: usize = 0x9DF_7860;
const MAX_THREADS: u16 = 1024;
const NAME: usize = 0x2B8;
const STATE: usize = 0x344;
const ID: usize = 0x348;
const ENDED: u8 = 5;

/// `story000` and the script that runs beside it.
const SCRIPTS: [u32; 2] = [0x5B5E_EFFE, 0x72E7_3A29];
/// Ticks in a row without them before the world is the route's.
const CLEAN: u32 = 25;
const MOST_ENDED: u32 = 16;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Thread {
    id: u32,
    state: u8,
    name: u32,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Step {
    Wait,
    End(Vec<u32>),
    Clean,
    GiveUp,
}

#[derive(Default)]
pub(super) struct Intro {
    ended: u32,
    clean: u32,
}

impl Intro {
    fn next(&mut self, threads: &[Thread], this: u32) -> Step {
        let running = || threads.iter().filter(|t| t.id != 0 && t.state < ENDED && SCRIPTS.contains(&t.name));
        if running().next().is_none() {
            self.clean += 1;
            return if self.clean >= CLEAN { Step::Clean } else { Step::Wait };
        }
        self.clean = 0;
        if self.ended >= MOST_ENDED {
            return Step::GiveUp;
        }
        // Another script calls soon if this one is of the introduction.
        let ids: Vec<u32> = running().map(|t| t.id).filter(|&id| id != this).collect();
        self.ended += ids.len() as u32;
        if ids.is_empty() { Step::Wait } else { Step::End(ids) }
    }

    /// One call of a script. `true` once the world is the route's; an error if the introduction cannot be ended.
    ///
    /// # Safety
    /// On a script thread of the title 1.0.2.1 mapped at `base`, after `direct::install`.
    pub(super) unsafe fn step(&mut self, base: usize) -> Result<bool, &'static str> {
        // SAFETY: by the contract; the calls below are the title's own for scripts.
        unsafe {
            let ped = call_native(base, PLAYER_PED_ID, &[]).map_or([0, 0], |r| [r[0], r[1]]);
            let shown = call_native(base, IS_SCREEN_FADED_IN, &[]).is_some_and(|r| r[0] & 0xFF != 0);
            let this = call_native(base, GET_ID_OF_THIS_THREAD, &[]).map_or(0, |r| r[0] as u32);
            if ped == [0, 0] || !shown || this == 0 {
                return Ok(false);
            }
            let Some(threads) = read(base) else { return Ok(false) };
            match self.next(&threads, this) {
                Step::Wait => Ok(false),
                Step::Clean => {
                    tracing::info!("bench_route: the introduction is over, {} threads ended", self.ended);
                    Ok(true)
                }
                Step::GiveUp => Err("La introducción del juego no se pudo terminar"),
                Step::End(ids) => {
                    for id in ids {
                        let _ = call_native(base, TERMINATE_THREAD, &[id.into()]);
                    }
                    // A camera of theirs would stay on.
                    let _ = call_native(base, RENDER_SCRIPT_CAMS, &[0, 0, 0, 1, 0, 0]);
                    Ok(false)
                }
            }
        }
    }
}

/// # Safety
/// As [`Intro::step`]: the list only changes on the thread that runs the scripts, this one.
unsafe fn read(base: usize) -> Option<Vec<Thread>> {
    // SAFETY: by the contract.
    unsafe {
        let count = ((base + THREAD_COUNT) as *const u16).read_volatile();
        let list = ((base + THREADS) as *const *const *const u8).read_volatile();
        if count == 0 || count > MAX_THREADS || list.is_null() || !list.is_aligned() {
            return None;
        }
        (0..usize::from(count))
            .map(|i| {
                let thread = list.add(i).read();
                (!thread.is_null() && thread.addr().is_multiple_of(8)).then(|| Thread {
                    id: thread.add(ID).cast::<u32>().read(),
                    state: thread.add(STATE).read(),
                    name: thread.add(NAME).cast::<u32>().read(),
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const OTHER: Thread = Thread { id: 9, state: 1, name: 0x1111 };

    fn story(id: u32, state: u8) -> Thread {
        Thread { id, state, name: SCRIPTS[0] }
    }

    #[test]
    fn it_ends_the_introduction_and_waits_for_a_clean_world() {
        let mut intro = Intro::default();
        let beside = Thread { id: 25, state: 2, name: SCRIPTS[1] };
        assert_eq!(intro.next(&[OTHER, story(6, 1), beside], 9), Step::End(vec![6, 25]));
        for _ in 1..CLEAN {
            assert_eq!(intro.next(&[OTHER, story(6, ENDED), Thread { id: 0, ..beside }], 9), Step::Wait);
        }
        assert_eq!(intro.next(&[OTHER], 9), Step::Clean);
    }

    #[test]
    fn it_never_ends_the_thread_that_is_running() {
        let mut intro = Intro::default();
        assert_eq!(intro.next(&[story(6, 1)], 6), Step::Wait);
        assert_eq!(intro.ended, 0);
        assert_eq!(intro.next(&[story(6, 1)], 9), Step::End(vec![6]));
    }

    #[test]
    fn it_does_not_fight_for_ever() {
        let mut intro = Intro::default();
        for id in 1..=MOST_ENDED {
            assert_eq!(intro.next(&[story(id, 1)], 99), Step::End(vec![id]));
        }
        assert_eq!(intro.next(&[story(40, 1)], 99), Step::GiveUp);
    }
}
