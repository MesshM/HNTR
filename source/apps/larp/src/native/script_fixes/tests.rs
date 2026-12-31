//! From EngineHook (GPL-3.0-or-later), `crates/enginehook-adapter/src/script_fixes/tests.rs` and `tests_time.rs`,
//! adapted.

use std::sync::atomic::{Ordering, Ordering::Relaxed};
use std::sync::{Mutex, PoisonError};

use super::clock::{Clock, Rule, Slot};
use super::time::{self, NEXT_OF_3, NEXT_OF_6, fill, load_of_3, load_of_6, used};
use super::*;
use crate::guards::title_code::image::Image;

/// The slots and the ways on are the process's: one test at a time.
static ONE: Mutex<()> = Mutex::new(());

fn one() -> std::sync::MutexGuard<'static, ()> {
    ONE.lock().unwrap_or_else(PoisonError::into_inner)
}

const SCRIPT: u32 = 0x1234_5678;

/// Code of a program, no two places alike within 256 bytes.
fn code(len: usize) -> Vec<u8> {
    (0..len).map(|i| (i * 7 + i / 256) as u8).collect()
}

/// A row for `code` whose function is `at - 32 .. at + 32`: `to` at `at`.
fn row(group: Group, script: u32, code: &[u8], at: usize, to: &'static [u8]) -> Row {
    Row {
        group,
        script,
        code_len: code.len(),
        function: at - 32,
        function_len: 64,
        digest: *blake3::hash(&code[at - 32..at + 32]).as_bytes(),
        edits: Box::leak(Box::new([Edit { at, to, slot: None }])),
    }
}

/// What `apply` told of each row.
fn run(rows: &[Row], groups: Groups, code: &mut [u8]) -> Vec<(usize, bool)> {
    let mut told = Vec::new();
    apply(rows, groups, code, |i, fits| told.push((i, fits)));
    told
}

#[test]
fn the_rows_that_ship() {
    let count = |group| ROWS.iter().filter(|row| row.group == group).count();
    assert_eq!(Group::ALL.map(count), [31, 18, 18, 39, 2, 2, 1]);
    assert_eq!(ROWS.len(), 111);
    assert!(
        ROWS.windows(2).all(|w| w[0].script <= w[1].script),
        "sorted by script"
    );

    let mut spans: Vec<_> = Vec::new();
    for row in ROWS {
        assert!(!row.edits.is_empty() && row.function + row.function_len <= row.code_len);
        for edit in row.edits {
            assert!(
                edit.at >= row.function
                    && edit.at + edit.to.len() <= row.function + row.function_len
            );
            spans.push((row.script, edit.at, edit.at + edit.to.len()));
            // Ours, and only ours, read a slot; the title's code goes on with 3 or 6 bytes.
            let load = [(3, [0xE8, 0x5E]), (6, [0xEF, 0x4D])]
                .iter()
                .any(|(len, start)| edit.to.len() == *len && edit.to.starts_with(start));
            assert_eq!(
                edit.slot.is_some(),
                load,
                "script {:#010x} at {:#x}",
                row.script,
                edit.at
            );
            assert!(edit.slot.is_none() || row.group == Group::ScriptTime);
        }
    }
    spans.sort_unstable();
    assert!(
        spans
            .windows(2)
            .all(|w| w[0].0 != w[1].0 || w[0].2 <= w[1].1),
        "no two changes meet"
    );

    // Every slot is read, every read slot exists, and one slot has one operand byte: the title scrambles it by its
    // place alone.
    assert!(SLOTS.windows(2).all(|w| w[0].number < w[1].number));
    assert!(SLOTS.iter().all(|slot| slot.rule.admits(slot.constant)));
    let mut pairs: Vec<_> = ROWS
        .iter()
        .flat_map(|row| row.edits)
        .filter_map(|edit| Some((edit.slot?, edit.to[2])))
        .collect();
    pairs.sort_unstable();
    pairs.dedup();
    assert!(
        pairs
            .iter()
            .map(|p| p.0)
            .eq(SLOTS.iter().map(|slot| slot.number))
    );
    let mut bytes: Vec<_> = pairs.iter().map(|p| p.1).collect();
    bytes.sort_unstable();
    bytes.dedup();
    assert_eq!(bytes.len(), pairs.len());
}

#[test]
fn a_digest_is_read_from_its_hex() {
    let hex = blake3::hash(b"x").to_hex();
    assert_eq!(digest(&hex), *blake3::hash(b"x").as_bytes());
}

#[test]
fn a_row_changes_its_bytes_only() {
    for at in [32, 4094, 0x4000 - 2, 0x1_0000 - 1, 0x1_1000 - 32] {
        let original = code(0x1_1000);
        let mut patched = original.clone();
        let rows = [row(
            Group::LostLines,
            SCRIPT,
            &original,
            at,
            &[0xA1, 0xA2, 0xA3, 0xA4],
        )];
        assert_eq!(run(&rows, Groups::all(), &mut patched), [(0, true)]);
        let mut expected = original;
        expected[at..at + 4].copy_from_slice(&[0xA1, 0xA2, 0xA3, 0xA4]);
        assert!(patched == expected, "at {at:#x}");
    }
}

#[test]
fn another_version_of_the_script_is_left_alone() {
    let original = code(0x2000);
    let rows = [row(
        Group::LostLines,
        SCRIPT,
        &original,
        0x1000,
        &[0xA1, 0xA2],
    )];
    let mut in_function = original.clone();
    in_function[0x1000 + 31] ^= 1;
    for other in [in_function, code(0x2001), code(0x10), Vec::new()] {
        let mut kept = other.clone();
        assert_eq!(run(&rows, Groups::all(), &mut kept), [(0, false)]);
        assert!(kept == other);
    }
    // Loaded again over its own result: never twice.
    let mut patched = original;
    run(&rows, Groups::all(), &mut patched);
    let once = patched.clone();
    assert_eq!(run(&rows, Groups::all(), &mut patched), [(0, false)]);
    assert!(patched == once);
}

#[test]
fn two_rows_of_one_function_do_not_depend_on_each_other_and_a_group_off_writes_nothing() {
    let original = code(0x2000);
    let rows = [
        row(Group::LostLines, SCRIPT, &original, 0x1000, &[0xA1, 0xA2]),
        row(Group::FullPicks, SCRIPT, &original, 0x1002, &[0xB1, 0xB2]),
    ];
    let mut both = original.clone();
    assert_eq!(run(&rows, Groups::all(), &mut both), [(0, true), (1, true)]);
    assert_eq!(both[0x1000..0x1004], [0xA1, 0xA2, 0xB1, 0xB2]);
    let mut second = original.clone();
    assert_eq!(
        run(&rows, Groups::default().with(Group::FullPicks), &mut second),
        [(1, true)]
    );
    assert_eq!(second[0x1000..0x1002], original[0x1000..0x1002]);
    assert_eq!(second[0x1002..0x1004], [0xB1, 0xB2]);
}

#[test]
fn a_script_gets_all_of_its_changes_or_none() {
    let original = code(0x2000);
    let rows = [
        row(Group::LostLines, SCRIPT, &original, 0x800, &[0xA1, 0xA2]),
        row(Group::FullPicks, SCRIPT, &original, 0x1000, &[0xB1, 0xB2]),
    ];
    // The second row's function is another: the first, which fits, is not written either.
    let mut kept = original.clone();
    kept[0x1000 + 31] ^= 1;
    let other = kept.clone();
    assert_eq!(run(&rows, Groups::all(), &mut kept), [(1, false)]);
    assert!(kept == other);
    // With that row's group off, only the groups that are on have to fit.
    assert_eq!(
        run(&rows, Groups::default().with(Group::LostLines), &mut kept),
        [(0, true)]
    );
    assert_eq!(kept[0x800..0x802], [0xA1, 0xA2]);
}

/// A program object whose code is `code`.
fn program(name: u32, code: &mut [u8]) -> [u64; 0x28] {
    let mut object = [0u64; 0x28];
    object[NAME / 8] = u64::from(name);
    object[CODE / 8] = code.as_mut_ptr() as u64;
    object[CODE_LEN / 8] = 0xFFFF_FFFF_0000_0000 | code.len() as u64;
    object
}

#[test]
fn the_program_object_names_its_script_and_code() {
    let original = code(0x2000);
    let rows = [
        row(Group::LostLines, SCRIPT - 1, &original, 0x800, &[0xC1]),
        row(Group::LostLines, SCRIPT, &original, 0x1000, &[0xA1, 0xA2]),
    ];
    let mut told = Vec::new();
    let mut other = original.clone();
    // SAFETY: a program object of this test, as the one below.
    unsafe {
        correct(
            program(SCRIPT + 1, &mut other).as_mut_ptr().cast(),
            &rows,
            Groups::all(),
            |_, _| panic!(),
        )
    };
    assert!(other == original);
    let mut patched = original;
    // SAFETY: as above.
    unsafe {
        correct(
            program(SCRIPT, &mut patched).as_mut_ptr().cast(),
            &rows,
            Groups::all(),
            |i, fits| told.push((i, fits)),
        )
    };
    assert_eq!(patched[0x1000..0x1002], [0xA1, 0xA2]);
    assert_eq!(told, [(1, true)]);
}

#[test]
fn the_two_variables_say_which_groups() {
    let all = Groups::all();
    let none = Groups::default();
    for (switch, only, groups) in [
        (None, None, none),
        (Some(""), Some(""), none),
        (Some("maybe"), None, none),
        (Some(" 1 "), None, all),
        (Some("on"), Some(" "), all),
        (Some("0"), Some("lost_lines"), none),
        (None, Some("lost_lines"), none.with(Group::LostLines)),
        (
            Some("1"),
            Some("script_time, Full_Picks,"),
            none.with(Group::ScriptTime).with(Group::FullPicks),
        ),
    ] {
        assert_eq!(
            asked(switch, only),
            (groups, Vec::new()),
            "{switch:?} {only:?}"
        );
    }
    assert_eq!(
        asked(Some("1"), Some("lines")),
        (none, vec!["lines".to_owned()])
    );
    for group in Group::ALL {
        assert_eq!(
            asked(None, Some(group.name())),
            (none.with(group), Vec::new())
        );
    }
}

#[test]
fn the_calls_name_their_targets() {
    let target = |site: &Site| {
        let distance = i32::from_le_bytes(site.bytes[site.bytes.len() - 4..].try_into().unwrap());
        (site.at + site.bytes.len()).wrapping_add_signed(distance as isize)
    };
    assert_eq!(target(&CONSTRUCT), CONSTRUCTOR);
    assert_eq!(target(&time::UPDATE), time::UPDATE_TARGET);
    assert_eq!(target(&time::TABLE_LOAD), time::TABLE);
    assert_eq!(target(&time::STEP_LOAD), time::STEP);
}

fn after(rate: f64, frames: usize) -> Clock {
    let mut clock = Clock::new();
    (0..frames).for_each(|_| clock.add((1.0 / rate) as f32));
    clock
}

fn float(rule: Rule, constant: f32, clock: &Clock) -> f32 {
    f32::from_bits(rule.bits(constant, clock))
}

#[test]
fn at_30_frames_a_second_every_shipped_slot_is_the_scripts_own_constant() {
    // As the title's limiter keeps it: a little more than the exact step.
    for rate in [30.0, 29.95] {
        for frames in [0, 1, 7, 600, 20_000] {
            let clock = after(rate, frames);
            for Slot {
                number,
                rule,
                constant,
            } in SLOTS
            {
                let plain = rule.plain(*constant);
                assert_eq!(
                    rule.bits(*constant, &clock),
                    plain,
                    "slot {number} at {rate} after {frames}"
                );
            }
        }
    }
}

#[test]
fn a_count_lasts_as_long_at_every_rate() {
    for (rate, ten, hundred) in [
        (15.0, 5, 50),
        (30.0, 10, 100),
        (60.0, 20, 200),
        (120.0, 40, 400),
        (240.0, 80, 800),
    ] {
        let clock = after(rate, 9000);
        assert_eq!(
            (
                Rule::Count.bits(10.0, &clock),
                Rule::Count.bits(100.0, &clock)
            ),
            (ten, hundred),
            "{rate}"
        );
    }
}

#[test]
fn one_long_frame_is_one_long_frame_of_the_wait() {
    // At 120 a second, a frame of 1/15 s in the last third of a second: the wait has 33 frames, not five.
    let mut clock = after(120.0, 1000);
    clock.add(1.0 / 15.0);
    (0..10).for_each(|_| clock.add(1.0 / 120.0));
    assert_eq!(Rule::Count.bits(10.0, &clock), 33);
    (0..40).for_each(|_| clock.add(1.0 / 120.0));
    assert_eq!(Rule::Count.bits(10.0, &clock), 40);
}

#[test]
fn steps_shares_and_factors_add_up_to_the_same_in_a_second() {
    for rate in [20.0f64, 60.0, 120.0, 240.0] {
        let clock = after(rate, 10);
        let (mut sum, mut left, mut speed) = (0.0f64, 1.0f64, 1.0f64);
        for _ in 0..rate as usize {
            sum += f64::from(float(Rule::Step, 0.03, &clock));
            left *= 1.0 - f64::from(float(Rule::Share, 0.125, &clock));
            speed *= f64::from(float(Rule::Power, 0.8, &clock));
        }
        assert!((sum - 0.9).abs() < 1e-4, "{rate}: {sum}");
        assert!(
            (left / 0.875f64.powi(30) - 1.0).abs() < 1e-3,
            "{rate}: {left}"
        );
        assert!(
            (speed / 0.8f64.powi(30) - 1.0).abs() < 1e-3,
            "{rate}: {speed}"
        );
    }
}

#[test]
fn what_is_no_step_is_left_out() {
    let mut clock = after(120.0, 1000);
    for step in [0.0, -1.0, f32::NAN, f32::INFINITY, 1.0] {
        clock.add(step);
    }
    assert_eq!(Rule::Count.bits(10.0, &clock), 40);
}

#[test]
fn only_the_slots_of_loaded_scripts_are_worked_out() {
    let _one = one();
    let slots = [
        Slot {
            number: 200,
            rule: Rule::Count,
            constant: 10.0,
        },
        Slot {
            number: 201,
            rule: Rule::Count,
            constant: 10.0,
        },
    ];
    slots
        .iter()
        .for_each(|slot| time::SLOTS[usize::from(slot.number)].store(10, Relaxed));
    used(201);
    fill(&slots, &after(120.0, 1000));
    assert_eq!(
        (
            time::SLOTS[200].load(Relaxed),
            time::SLOTS[201].load(Relaxed)
        ),
        (10, 40)
    );
}

/// Runs one of our instructions as the interpreter does: a jump, the operand at `[rsp+30h]`, `r13` on the pointer to
/// the stack's end. The way on comes back here.
#[unsafe(naked)]
extern "system" fn interpret(_code: usize, _operand: u64, _end: *mut *mut u64) {
    core::arch::naked_asm!(
        "push r13",
        "sub rsp, 0x40",
        "mov qword ptr [rsp + 0x30], rdx",
        "mov r13, r8",
        "lea rax, [rip + 2f]",
        "mov qword ptr [rip + {three}], rax",
        "mov qword ptr [rip + {six}], rax",
        "jmp rcx",
        "2:",
        "add rsp, 0x40",
        "pop r13",
        "ret",
        three = sym NEXT_OF_3,
        six = sym NEXT_OF_6,
    )
}

#[test]
fn the_two_instructions_put_their_slot_on_the_stack() {
    let _one = one();
    const FULL: u64 = 0xAAAA_AAAA_AAAA_AAAA;
    time::SLOTS[250].store(0x8123_4567, Relaxed);
    let was = (
        NEXT_OF_3.load(Ordering::SeqCst),
        NEXT_OF_6.load(Ordering::SeqCst),
    );
    let run = |code: extern "system" fn()| {
        let mut stack = [FULL; 4];
        let start = &raw mut stack[1];
        let mut end = start;
        // The bytes after the operand are those of the next instructions.
        interpret(
            code as *const () as usize,
            0xFFFF_FFFF_FFFF_FF00 | 250,
            &mut end,
        );
        // SAFETY: both point into `stack`.
        (stack, unsafe { end.offset_from(start) })
    };
    assert_eq!(
        run(load_of_3),
        ([FULL, 0x8123_4567, FULL, FULL], 1),
        "64 bits, and the stack grows"
    );
    assert_eq!(
        run(load_of_6),
        ([FULL, 0xAAAA_AAAA_8123_4567, FULL, FULL], 0),
        "32 bits; the title's code moves the end"
    );
    NEXT_OF_3.store(was.0, Ordering::SeqCst);
    NEXT_OF_6.store(was.1, Ordering::SeqCst);
}

/// An image with every place as the build has it.
fn image() -> Image {
    let time = [
        &time::UPDATE,
        &time::TABLE_LOAD,
        &time::STEP_LOAD,
        &time::NEXT_3,
        &time::NEXT_6,
        &time::SPARE_3.1,
        &time::SPARE_6.1,
    ];
    let image = Image::new(&time);
    image.write(CONSTRUCT.at, CONSTRUCT.bytes);
    for (code, site) in [&time::SPARE_3, &time::SPARE_6] {
        image.write(
            time::TABLE + code * 8,
            &(image.base + site.at).to_le_bytes(),
        );
    }
    image
}

fn places() -> [(usize, usize); 10] {
    let site = |s: &Site| (s.at, s.bytes.len());
    [
        site(&CONSTRUCT),
        site(&time::UPDATE),
        site(&time::TABLE_LOAD),
        site(&time::STEP_LOAD),
        site(&time::NEXT_3),
        site(&time::NEXT_6),
        site(&time::SPARE_3.1),
        site(&time::SPARE_6.1),
        (time::TABLE + time::SPARE_3.0 * 8, 8),
        (time::TABLE + time::SPARE_6.0 * 8, 8),
    ]
}

/// The one test that places the hooks: they go in once in a process.
#[test]
fn everything_goes_in_whole_or_not_at_all() {
    let _one = one();
    let image = image();
    let all = || places().map(|(at, len)| image.read(at, len));
    let shipped = all();
    // Any one byte of any place changed: refused, and nothing written.
    for (at, len) in places() {
        for n in 0..len {
            let was = image.read(at + n, 1)[0];
            image.write(at + n, &[was ^ 1]);
            let before = all();
            // SAFETY: the test's own image, which nothing runs now.
            unsafe { place(image.base, Groups::all()) }.expect_err("another build's code");
            assert_eq!(all(), before, "title+{:#x}", at + n);
            image.write(at + n, &[was]);
        }
    }
    assert_eq!(all(), shipped);

    // The constructor the store calls answers the program it was given; a script of the rows with other code.
    let constructor = [0x48, 0x89, 0xC8, 0xC3]; // mov rax, rcx; ret
    image.write(CONSTRUCTOR, &constructor);
    // sub rsp, 28h; the store's call; add rsp, 28h; ret
    image.write(CONSTRUCT.at - 4, &[0x48, 0x83, 0xEC, 0x28]);
    image.write(CONSTRUCT.at + 5, &[0x48, 0x83, 0xC4, 0x28, 0xC3]);

    // SAFETY: as above.
    assert_eq!(unsafe { place(image.base, Groups::all()) }, Ok(111));
    let after_placing = all();
    assert_ne!(after_placing[0], shipped[0], "the store calls ours");
    assert_ne!(after_placing[1], shipped[1], "the frame calls ours");
    assert_eq!(
        after_placing[8],
        (load_of_3 as *const () as usize).to_le_bytes()
    );
    assert_eq!(
        after_placing[9],
        (load_of_6 as *const () as usize).to_le_bytes()
    );
    assert_eq!(after_placing[2..8], shipped[2..8], "compared places stay");
    for slot in SLOTS {
        assert_eq!(
            time::SLOTS[usize::from(slot.number)].load(Relaxed),
            slot.rule.plain(slot.constant)
        );
    }

    let mut other = code(ROWS[0].code_len);
    let mut object = program(ROWS[0].script, &mut other);
    // SAFETY: the code written above, given what the title gives its constructor.
    let made = unsafe {
        std::mem::transmute::<usize, Construct>(image.base + CONSTRUCT.at - 4)(
            object.as_mut_ptr().cast(),
            0,
        )
    };
    assert_eq!(made, object.as_mut_ptr().cast::<u8>());
    assert_eq!(
        other,
        code(ROWS[0].code_len),
        "another version stays as it is"
    );
    assert_eq!(TOLD[0].load(Relaxed), 2);

    // SAFETY: the test's own image.
    assert!(
        unsafe { place(image.base, Groups::all()) }.is_err(),
        "placed once"
    );
}
