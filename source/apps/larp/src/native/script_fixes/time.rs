//! Constants of a script that follow the frame time (the group `script_time`).
//!
//! The interpreter has a code for each instruction and jumps through a table of pointers; some codes no script uses.
//! Two of them lead here: they put a value of [`SLOTS`] on the stack, which the title's own instruction of the same
//! length would put there as a constant. A change of `rows.rs` turns that instruction into ours and names the slot.
//! Once a frame, before the scripts run, the slots of the scripts loaded so far get their value ([`super::clock`]).
//!
//! From EngineHook (GPL-3.0-or-later), `crates/enginehook-adapter/src/script_fixes/time.rs` and
//! `sites/script-time.toml`.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock, PoisonError};

use super::clock::{Clock, Slot};
use crate::guards::title_code::{self, Site};

/// The title's one call that runs all scripts for a frame, and the function it goes to.
pub(super) const UPDATE_CALL: [u8; 5] = [0xE8, 0x74, 0xF0, 0x3F, 0x01];
pub(super) const UPDATE: Site = Site {
    at: 0x29E_D097,
    bytes: &UPDATE_CALL,
};
pub(super) const UPDATE_TARGET: usize = 0x3DE_C110;
/// `lea r12, [rip + the interpreter's table]`: compared only, it names the table.
pub(super) const TABLE_LOAD: Site = Site {
    at: 0x3DE_25D7,
    bytes: &[0x4C, 0x8D, 0x25, 0x22, 0x13, 0x77, 0x02],
};
pub(super) const TABLE: usize = 0x655_3900;
/// `mov ebp, [rip + the frame's step]`: compared only, it names the game's step, seconds as `f32`.
pub(super) const STEP_LOAD: Site = Site {
    at: 0x14_12F0,
    bytes: &[0x8B, 0x2D, 0x7E, 0x24, 0x80, 0x0A],
};
pub(super) const STEP: usize = 0xA94_3774;
/// Where the interpreter goes on after our instruction of 3 bytes, and of 6.
pub(super) const NEXT_3: Site = Site {
    at: 0x3DE_263C,
    bytes: &[0xC5, 0xFB, 0x10, 0x46, 0x03, 0x49, 0x89, 0xF7],
};
pub(super) const NEXT_6: Site = Site {
    at: 0x3DE_6FB7,
    bytes: &[0x49, 0x83, 0x45, 0x00, 0x08, 0xE9, 0xDE, 0x22, 0x00, 0x00],
};
/// The instruction codes no script uses, and what the table leads to for them as shipped.
pub(super) const SPARE_3: (usize, Site) = (
    264,
    Site {
        at: 0x3DE_365D,
        bytes: &[0x48, 0x8B, 0x45, 0x48, 0x49, 0x89, 0xF7],
    },
);
pub(super) const SPARE_6: (usize, Site) = (
    411,
    Site {
        at: 0x3DE_3EC1,
        bytes: &[0x0F, 0xB7, 0x44, 0x24, 0x30, 0x49, 0x8B, 0x4D, 0x00],
    },
);

/// The value of each slot in this frame. An operand is one byte, so a read is always inside.
pub(super) static SLOTS: [AtomicU32; 256] = [const { AtomicU32::new(0) }; 256];
/// The slots of the scripts loaded so far.
static USED: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];
/// Where the interpreter goes on.
pub(super) static NEXT_OF_3: AtomicUsize = AtomicUsize::new(0);
pub(super) static NEXT_OF_6: AtomicUsize = AtomicUsize::new(0);

/// An instruction of 3 bytes: puts slot `[rsp+30h]` on the stack as 64 bits. The interpreter jumps here: `r13` leads
/// to the stack's end, `rax`, `rcx` and the flags are free, the rest is the interpreter's own.
#[unsafe(naked)]
pub(super) extern "system" fn load_of_3() {
    core::arch::naked_asm!(
        "movzx eax, byte ptr [rsp + 0x30]",
        "lea rcx, [rip + {slots}]",
        "mov eax, dword ptr [rcx + rax*4]",
        "mov rcx, qword ptr [r13]",
        "mov qword ptr [rcx], rax",
        "add qword ptr [r13], 8",
        "jmp qword ptr [rip + {next}]",
        slots = sym SLOTS,
        next = sym NEXT_OF_3,
    )
}

/// An instruction of 6 bytes: the same as 32 bits; the title's code it goes on with moves the stack's end.
#[unsafe(naked)]
pub(super) extern "system" fn load_of_6() {
    core::arch::naked_asm!(
        "movzx eax, byte ptr [rsp + 0x30]",
        "lea rcx, [rip + {slots}]",
        "mov eax, dword ptr [rcx + rax*4]",
        "mov rcx, qword ptr [r13]",
        "mov dword ptr [rcx], eax",
        "jmp qword ptr [rip + {next}]",
        slots = sym SLOTS,
        next = sym NEXT_OF_6,
    )
}

type Update = unsafe extern "system" fn(u64) -> u64;

struct Running {
    update: usize,
    /// Address of the game's step.
    step: usize,
    slots: &'static [Slot],
    clock: Mutex<Clock>,
}

static RUNNING: OnceLock<Running> = OnceLock::new();

/// In place of the title's one call that runs all scripts for a frame.
unsafe extern "system" fn update(flag: u64) -> u64 {
    // Set before the call is redirected here.
    let running = RUNNING.wait();
    // SAFETY: a `f32` of the loaded image, by the compared instruction that reads it. The title's timer wrote it before
    // it raised the frame number that starts this work.
    let step = unsafe { (running.step as *const f32).read_volatile() };
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Ordering::Relaxed) {
        tracing::info!(
            "script fixes: mission times follow the frame time, the first frame took {step:.4} s"
        );
    }
    let mut clock = running.clock.lock().unwrap_or_else(PoisonError::into_inner);
    clock.add(step);
    fill(running.slots, &clock);
    drop(clock);
    // SAFETY: the function the compared call went to: one flag, a number back.
    unsafe { std::mem::transmute::<usize, Update>(running.update)(flag) }
}

/// The value of every slot in use.
pub(super) fn fill(slots: &[Slot], clock: &Clock) {
    for slot in slots {
        if USED[usize::from(slot.number / 64)].load(Ordering::Relaxed) >> (slot.number % 64) & 1
            == 1
        {
            let place = &SLOTS[usize::from(slot.number)];
            place.store(
                slot.rule
                    .bits(slot.constant, place.load(Ordering::Relaxed), clock),
                Ordering::Relaxed,
            );
        }
    }
}

/// A script that reads slot `number` is loaded. Until the next frame it reads its own constant.
pub(super) fn used(number: u8) {
    USED[usize::from(number / 64)].fetch_or(1 << (number % 64), Ordering::Relaxed);
}

/// Compares all of the clock's places and the two pointers of the table. Writes nothing.
///
/// # Safety
/// `base` is a mapped image that reaches past every place.
pub(super) unsafe fn check(base: usize) -> Result<(), String> {
    let sites = [
        &UPDATE,
        &TABLE_LOAD,
        &STEP_LOAD,
        &NEXT_3,
        &NEXT_6,
        &SPARE_3.1,
        &SPARE_6.1,
    ];
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &sites) }?;
    for (code, site) in [&SPARE_3, &SPARE_6] {
        // SAFETY: inside the table, which the compared instruction names.
        if unsafe { ((base + TABLE + code * 8) as *const usize).read() } != base + site.at {
            return Err(format!("instruction {code} of the interpreter is taken"));
        }
    }
    Ok(())
}

/// Puts the clock and the two instructions in.
///
/// # Safety
/// [`check`] passed for this `base`, and no title code runs yet.
pub(super) unsafe fn install(base: usize, slots: &'static [Slot]) -> Result<(), String> {
    for slot in slots {
        SLOTS[usize::from(slot.number)].store(slot.rule.plain(slot.constant), Ordering::Relaxed);
    }
    NEXT_OF_3.store(base + NEXT_3.at, Ordering::Release);
    NEXT_OF_6.store(base + NEXT_6.at, Ordering::Release);
    let running = Running {
        update: base + UPDATE_TARGET,
        step: base + STEP,
        slots,
        clock: Mutex::new(Clock::new()),
    };
    RUNNING
        .set(running)
        .map_err(|_| "the scripts' clock is placed once".to_owned())?;
    let ours = [
        load_of_3 as *const () as usize,
        load_of_6 as *const () as usize,
    ];
    for ((code, site), ours) in [&SPARE_3, &SPARE_6].into_iter().zip(ours) {
        let at = base + TABLE + code * 8;
        // SAFETY: a pointer of the table, just compared; no script runs before the title starts.
        unsafe { larp_loader::patch(at, &(base + site.at).to_le_bytes(), &ours.to_le_bytes()) }
            .map_err(|e| e.to_string())?;
    }
    // SAFETY: the bytes just compared, a whole call; the title has not started and the hook has the signature of what
    // it stands for.
    unsafe { larp_loader::call_site(base + UPDATE.at, &UPDATE_CALL, update as *const () as usize) }
        .map_err(|e| e.to_string())
}
