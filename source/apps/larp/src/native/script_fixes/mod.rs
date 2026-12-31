//! Faults of the title's own scripts, corrected in memory each time the title loads one: lines that never played,
//! orders sent to the wrong person, random picks that left out their last entry, mission times that depend on the frame
//! rate. No file and no saved game is touched.
//!
//! The title reads, unpacks and links a script itself; the hook is the one call that builds the program, before
//! anything can run it. A change is data ([`rows`]): a few new bytes in place of as many old ones, made only if the
//! whole function around them is the one it was written for. A script gets all of its changes or, if it is another
//! version, none. A constant that counts updates can follow the frame time ([`time`]).
//!
//! Off unless `LARP_SCRIPT_FIXES=1`; `LARP_SCRIPT_FIXES_ONLY=group,group` puts in those groups alone.
//!
//! From EngineHook (GPL-3.0-or-later), `crates/enginehook-adapter/src/script_fixes` and `sites/script-fixes.toml`.
//! The changes EngineHook leaves off as doubtful are not here.

mod clock;
mod rows;
#[cfg(all(test, windows))]
mod tests;
mod time;

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicUsize, Ordering::Relaxed};

use crate::guards::title_code::{self, Site};
use rows::{ROWS, SLOTS};

const SWITCH: &str = "LARP_SCRIPT_FIXES";
const ONLY: &str = "LARP_SCRIPT_FIXES_ONLY";

/// The store's one call of the program's constructor, and the constructor.
const CONSTRUCT_CALL: [u8; 5] = [0xE8, 0xEC, 0x46, 0x47, 0x01];
const CONSTRUCT: Site = Site {
    at: 0x299_4ACF,
    bytes: &CONSTRUCT_CALL,
};
const CONSTRUCTOR: usize = 0x3E0_91C0;

/// The program object: its name's hash (`u32`), its code and the code's bytes (`u32`). The code is one run of bytes.
const NAME: usize = 0x10;
const CODE: usize = 0xE8;
const CODE_LEN: usize = 0xF8;

/// What a change is about: one value of `LARP_SCRIPT_FIXES_ONLY` each.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Group {
    FullPicks,
    LostLines,
    MissionMixups,
    ScriptTime,
    StuckMoments,
    MinigameControls,
    StuntJumps,
}

impl Group {
    const ALL: [Group; 7] = [
        Group::FullPicks,
        Group::LostLines,
        Group::MissionMixups,
        Group::ScriptTime,
        Group::StuckMoments,
        Group::MinigameControls,
        Group::StuntJumps,
    ];

    fn name(self) -> &'static str {
        match self {
            Group::FullPicks => "full_picks",
            Group::LostLines => "lost_lines",
            Group::MissionMixups => "mission_mixups",
            Group::ScriptTime => "script_time",
            Group::StuckMoments => "stuck_moments",
            Group::MinigameControls => "minigame_controls",
            Group::StuntJumps => "stunt_jumps",
        }
    }
}

/// The groups that are on, a bit each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Groups(u8);

impl Groups {
    fn all() -> Self {
        Group::ALL.into_iter().fold(Self::default(), Self::with)
    }

    fn with(self, group: Group) -> Self {
        Groups(self.0 | 1 << group as u8)
    }

    fn has(self, group: Group) -> bool {
        self.0 >> group as u8 & 1 == 1
    }

    fn names(self) -> String {
        Group::ALL
            .into_iter()
            .filter(|g| self.has(*g))
            .map(Group::name)
            .collect::<Vec<_>>()
            .join(", ")
    }
}

/// New bytes at a place of the script's code.
struct Edit {
    at: usize,
    to: &'static [u8],
    /// The slot of [`time`] that the new instruction reads.
    slot: Option<u8>,
}

/// What is changed in one function of one script.
struct Row {
    group: Group,
    /// The program's name hash.
    script: u32,
    code_len: usize,
    function: usize,
    function_len: usize,
    /// BLAKE3 of the function as the title ships it.
    digest: [u8; 32],
    edits: &'static [Edit],
}

/// The 32 bytes of 64 hex digits, when the program is built.
const fn digest(hex: &str) -> [u8; 32] {
    const fn nibble(c: u8) -> u8 {
        match c {
            b'0'..=b'9' => c - b'0',
            b'a'..=b'f' => c - b'a' + 10,
            _ => panic!("not a hex digit"),
        }
    }
    let hex = hex.as_bytes();
    assert!(hex.len() == 64);
    let mut out = [0; 32];
    let mut i = 0;
    while i < 32 {
        out[i] = nibble(hex[2 * i]) << 4 | nibble(hex[2 * i + 1]);
        i += 1;
    }
    out
}

impl Row {
    /// Whether `code` is the script this row was written for: its length, and the whole function the edits are in.
    fn fits(&self, code: &[u8]) -> bool {
        code.len() == self.code_len
            && code
                .get(self.function..self.function + self.function_len)
                .is_some_and(|function| blake3::hash(function).as_bytes() == &self.digest)
    }
}

/// Writes the rows of the groups that are on, all of one script, into its `code`: all of them or none. Each is first
/// compared with the code as the title loaded it; if one does not fit, the script is another version and nothing of it
/// is written. `told` then hears that one row's place in `rows` and `false`, else each written row's and `true`.
fn apply(rows: &[Row], groups: Groups, code: &mut [u8], mut told: impl FnMut(usize, bool)) {
    if let Some(other) = rows
        .iter()
        .position(|row| groups.has(row.group) && !row.fits(code))
    {
        told(other, false);
        return;
    }
    for (i, row) in rows
        .iter()
        .enumerate()
        .filter(|(_, row)| groups.has(row.group))
    {
        for edit in row.edits {
            code[edit.at..edit.at + edit.to.len()].copy_from_slice(edit.to);
            if let Some(slot) = edit.slot {
                time::used(slot);
            }
        }
        told(i, true);
    }
}

/// Applies the changes of `all` (sorted by script) to the program at `program`. `told` hears as in [`apply`], with the
/// rows' places in `all`.
///
/// # Safety
/// `program` is a constructed program object that nothing else uses yet.
unsafe fn correct(
    program: *mut u8,
    all: &[Row],
    groups: Groups,
    mut told: impl FnMut(usize, bool),
) {
    // SAFETY: by this function's contract, as the reads below.
    let script = unsafe { program.add(NAME).cast::<u32>().read_unaligned() };
    let start = all.partition_point(|row| row.script < script);
    let rows = &all[start..all.partition_point(|row| row.script <= script)];
    if !rows.iter().any(|row| groups.has(row.group)) {
        return;
    }
    // SAFETY: as above.
    let (at, len) = unsafe {
        (
            program.add(CODE).cast::<*mut u8>().read_unaligned(),
            program.add(CODE_LEN).cast::<u32>().read_unaligned(),
        )
    };
    if at.is_null() {
        return;
    }
    // SAFETY: the code is one run of `len` bytes: the interpreter goes from one instruction to the next, and jumps, by
    // adding to its address.
    let code = unsafe { std::slice::from_raw_parts_mut(at, len as usize) };
    apply(rows, groups, code, |i, fits| told(start + i, fits));
}

/// The groups in, set before the hook goes in.
static ON: AtomicU8 = AtomicU8::new(0);
/// The address of the title's constructor, set before the hook goes in.
static OWN: AtomicUsize = AtomicUsize::new(0);
/// What the log has said of each row (a script is loaded many times): 1 written, 2 left alone.
static TOLD: [AtomicU8; ROWS.len()] = [const { AtomicU8::new(0) }; ROWS.len()];

/// Says in the log, once each, what became of the row.
fn say(i: usize, fits: bool) {
    let bit = if fits { 1 } else { 2 };
    if TOLD[i].fetch_or(bit, Relaxed) & bit != 0 {
        return;
    }
    let row = &ROWS[i];
    let (group, script, function) = (row.group.name(), row.script, row.function);
    if fits {
        tracing::info!(
            "script fixes: {group} applied to script {script:#010x} (function at {function:#x})"
        );
    } else {
        tracing::warn!(
            "script fixes: script {script:#010x} stays as it is, none of its changes is made: its function at \
             {function:#x} ({group}) is another version"
        );
    }
}

type Construct = unsafe extern "system" fn(*mut u8, usize) -> *mut u8;

/// In place of the store's call of the program's constructor.
unsafe extern "system" fn construct(program: *mut u8, context: usize) -> *mut u8 {
    static SAID: AtomicBool = AtomicBool::new(false);
    if !SAID.swap(true, Relaxed) {
        tracing::info!("script fixes: the game loads its scripts through them");
    }
    // SAFETY: the function the compared call went to, with what the title gave it.
    let made =
        unsafe { std::mem::transmute::<usize, Construct>(OWN.load(Relaxed))(program, context) };
    // SAFETY: the program its constructor just finished; the store hands it out only after this call.
    unsafe { correct(program, ROWS, Groups(ON.load(Relaxed)), say) };
    made
}

/// Compares every place the groups need, then puts the hooks in. Returns how many rows are on.
///
/// # Safety
/// `base` is the mapped image of the build, before any title thread runs.
unsafe fn place(base: usize, groups: Groups) -> Result<usize, String> {
    let timed = groups.has(Group::ScriptTime);
    // SAFETY: by the contract.
    unsafe { title_code::compare(base, &[&CONSTRUCT]) }?;
    if timed {
        // SAFETY: by the contract.
        unsafe { time::check(base) }?;
    }
    OWN.store(base + CONSTRUCTOR, Relaxed);
    ON.store(groups.0, Relaxed);
    if timed {
        // SAFETY: just compared, and by the contract.
        unsafe { time::install(base, SLOTS) }?;
    }
    // Last: from here on scripts are changed, and everything they then need is in.
    // SAFETY: a direct call of the title's constructor, compared above; ours takes and answers the same.
    unsafe {
        larp_loader::call_site(
            base + CONSTRUCT.at,
            &CONSTRUCT_CALL,
            construct as *const () as usize,
        )
    }
    .map_err(|e| e.to_string())?;
    Ok(ROWS.iter().filter(|row| groups.has(row.group)).count())
}

/// The groups the two variables ask for, and the names in `only` that are none.
fn asked(switch: Option<&str>, only: Option<&str>) -> (Groups, Vec<String>) {
    let switch = switch.map(str::trim).map(str::to_ascii_lowercase);
    let none = Groups::default();
    if matches!(switch.as_deref(), Some("0" | "off" | "false" | "no")) {
        return (none, Vec::new());
    }
    let names: Vec<_> = only
        .unwrap_or_default()
        .split(',')
        .map(|name| name.trim().to_ascii_lowercase())
        .filter(|name| !name.is_empty())
        .collect();
    if names.is_empty() {
        let all = matches!(switch.as_deref(), Some("1" | "on" | "true" | "yes"));
        return (if all { Groups::all() } else { none }, Vec::new());
    }
    let mut groups = none;
    let mut unknown = Vec::new();
    for name in names {
        match Group::ALL.into_iter().find(|group| group.name() == name) {
            Some(group) => groups = groups.with(group),
            None => unknown.push(name),
        }
    }
    (groups, unknown)
}

/// Puts the fixes asked for into the image at `base`, if it is the build they were written for, and says in the log what
/// came of it. Returns whether the mission times now follow the frame time (`LARP_SCRIPT_RATE` must then stay out).
///
/// # Safety
/// `base` is the mapped title image, and no title code runs yet.
pub(crate) unsafe fn install(blake3_hex: &str, base: usize) -> bool {
    let var = |name: &str| std::env::var(name).ok();
    let (groups, unknown) = asked(var(SWITCH).as_deref(), var(ONLY).as_deref());
    for name in unknown {
        let known = Groups::all().names();
        tracing::warn!("script fixes: {ONLY} names no group \"{name}\"; the groups are {known}");
    }
    if groups == Groups::default() {
        tracing::info!("script fixes: off ({SWITCH}=1 turns them on)");
        return false;
    }
    // The performance test is compared across versions: its scripts run as the title ships them.
    if var("LARP_BENCH_AUTOSTART").as_deref() == Some("1") {
        tracing::info!("script fixes: left out of the performance test");
        return false;
    }
    if !blake3_hex.eq_ignore_ascii_case(title_code::BUILD) {
        tracing::warn!("script fixes: left out, the game is of another build");
        return false;
    }
    // SAFETY: the mapped image of the build, before any title thread runs.
    match unsafe { place(base, groups) } {
        Ok(rows) => {
            let names = groups.names();
            tracing::info!(
                "script fixes: on, {rows} changes ready for {names} ({SWITCH}=0 turns them off)"
            );
            groups.has(Group::ScriptTime)
        }
        Err(why) => {
            tracing::warn!("script fixes: not placed: {why}; the scripts stay as they are");
            false
        }
    }
}
