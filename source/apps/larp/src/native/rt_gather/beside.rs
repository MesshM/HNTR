//! `LARP_RT_GATHER=check`: the title's walk as always, with our look before it and every call it makes compared with what
//! ours would have asked for. The look runs on the same thread over the same input and only reads; the hooks on the title's
//! calls hand the arguments to the check and run the title's function unchanged. Nothing the title reads is changed.
//!
//! Other threads of the title change a few entities between our look and the title's own turn at them. Our walk looks at
//! those again at their turn; the check cannot. So one walk in 16 is looked at twice before the title runs, and one with
//! differences is looked at once more after it: the log says how many records had changed by themselves.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/rt_gather/measure`), Copyright (C) 2026 the EngineHook project,
//! GPL-3.0-or-later.

use std::cell::{Cell, RefCell};
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, MutexGuard};

use larp_rt_gather::again::{Again, again};
use larp_rt_gather::compare::{
    ARMS, Check, Difference, SeenCall, SeenGeometry, SeenInstance, SeenNear, Tally,
};
use larp_rt_gather::entry::Unported;
use larp_rt_gather::mem::{Memory, Process};
use larp_rt_gather::pieces::Geometry;
use larp_rt_gather::title::Title;
use larp_rt_gather::walk::{Looks, look_all};
use larp_rt_gather::world::World;

use super::asked::Asked;
use super::places::Places;
use super::{
    BLOCK, GEOMETRY, GIVEN, GeometryFn, GivenFn, HERE, INSTANCE, InstanceFn, Mode, NEAR, NearFn,
    PART, TAGGED, TAIL, TaggedFn, TailFn, calls_a_walk, kept,
};

const WALKS_BETWEEN_REPORTS: u64 = 1800;
/// One walk in so many is looked at twice before the title's.
const TWICE_ONE_IN: u64 = 16;
/// The most differences written to the log with their values.
const SAID: u64 = 64;

/// The sums of every walk's check.
#[derive(Debug, Default)]
struct Sums {
    walks: u64,
    records: u64,
    /// Calls with every argument equal: geometries, instances, whole records, "near", others.
    same: [u64; 5],
    different: u64,
    walks_with_differences: u64,
    /// Calls a full table of heights cut, and arguments the check leaves out.
    cut: u64,
    unchecked: u64,
    /// Second looks: before the title's walk, and after one with differences.
    before: Second,
    after: Second,
}

/// Second looks of some walks: their records and the ones no longer the same.
#[derive(Debug, Default)]
struct Second {
    walks: u64,
    records: u64,
    changed: u64,
    lists_changed: u64,
}

impl Second {
    fn add(&mut self, found: &Again) {
        self.walks += 1;
        self.records += u64::from(found.records);
        self.changed += u64::from(found.records - found.equal);
        self.lists_changed += u64::from(found.lists_changed);
    }
}

impl Sums {
    const fn new() -> Self {
        const NONE: Second = Second {
            walks: 0,
            records: 0,
            changed: 0,
            lists_changed: 0,
        };
        Self {
            walks: 0,
            records: 0,
            same: [0; 5],
            different: 0,
            walks_with_differences: 0,
            cut: 0,
            unchecked: 0,
            before: NONE,
            after: NONE,
        }
    }

    fn add(&mut self, records: usize, t: &Tally) {
        self.walks += 1;
        self.records += records as u64;
        let all = |counts: &[u32]| counts.iter().map(|&n| u64::from(n)).sum::<u64>();
        for (sum, same) in self.same.iter_mut().zip([
            u64::from(t.same_geometry),
            all(&[t.same_instance, t.same_spot, t.same_strand, t.same_scene]) + all(&t.same_body),
            all(&t.same_given) + u64::from(t.same_part),
            all(&t.same_near),
            u64::from(t.same_tail) + u64::from(t.tagged[1]),
        ]) {
            *sum += same;
        }
        self.different += u64::from(t.total_different);
        self.walks_with_differences += u64::from(t.total_different != 0);
        self.cut += u64::from(t.cut);
        self.unchecked += u64::from(t.unchecked_v530);
    }

    fn say(&self, when: &str) {
        let [geometries, instances, whole_records, near, others] = self.same;
        tracing::info!(
            when,
            walks = self.walks,
            records_a_walk = calls_a_walk(self.records, self.walks),
            differences = self.different,
            walks_with_differences = self.walks_with_differences,
            geometries,
            instances,
            whole_records,
            near,
            others,
            cut = self.cut,
            unchecked = self.unchecked,
            fades_same = FADES[0].load(Relaxed),
            fades_different = FADES[1].load(Relaxed),
            fades_not_ours = FADES[2].load(Relaxed),
            "RT gather check"
        );
        tracing::info!(when, before = ?self.before, after_differences = ?self.after, "RT gather check: second looks");
    }
}

static SUMS: Mutex<Sums> = Mutex::new(Sums::new());
/// Differences said so far.
static DIFFERENCES: AtomicU64 = AtomicU64::new(0);
/// The strands' fades worked out beside the title's answers, one in sixteen of each thread: with the same bits, with other
/// bits, of a getter that is not written again. The helper relies on them.
static FADES: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

fn sums() -> MutexGuard<'static, Sums> {
    SUMS.lock().unwrap_or_else(|e| e.into_inner())
}

pub(super) fn report_exit() {
    sums().say("exit");
}

thread_local! {
    /// The look of this thread's walks and the second one, kept between them.
    static LOOKS: RefCell<[Looks; 2]> = RefCell::new(Default::default());
    /// The check of the walk the title is in on this thread; 0: none.
    static CHECK: Cell<usize> = const { Cell::new(0) };
}

fn say(difference: &Difference) {
    if DIFFERENCES.fetch_add(1, Relaxed) < SAID {
        let Difference {
            what,
            kind,
            entity,
            piece,
            which,
            ours,
            theirs,
        } = *difference;
        tracing::warn!(
            what,
            kind,
            entity = format_args!("{entity:#x}"),
            piece = format_args!("{piece:#x}"),
            which,
            ours = format_args!("{ours:#x}"),
            title = format_args!("{theirs:#x}"),
            "RT gather check: difference"
        );
    }
}

/// The title's walk of the scene at `scene`, with our look before it and the check around it.
pub(super) fn walk(places: &'static Places, scene: usize, title: impl FnOnce()) {
    // SAFETY: the look reads what the title's walk is about to read, on the thread that is about to run it.
    let m = unsafe { Process::new() };
    let s = scene as u64;
    let look = |world: &World, looks: &mut Looks| {
        look_all(&m, &Asked(places), world, s, BLOCK, looks, |_, _, _| {});
    };
    LOOKS.with_borrow_mut(|[first, second]| {
        let world = places.world(&m);
        look(&world, first);
        let twice = sums().walks % TWICE_ONE_IN == TWICE_ONE_IN / 2;
        let before = twice.then(|| {
            look(&places.world(&m), second);
            again(first, second)
        });
        let mut check = Check::new(first, s, &world);
        check.begin(&m);
        let outer = CHECK.replace(&raw mut check as usize);
        title();
        CHECK.set(outer);
        let tally = check.finish(&m);
        let after = (tally.total_different != 0).then(|| {
            look(&places.world(&m), second);
            again(first, second)
        });
        tally.first.iter().for_each(say);
        let mut sums = sums();
        sums.add(first.entities.len(), &tally);
        before.iter().for_each(|found| sums.before.add(found));
        after.iter().for_each(|found| sums.after.add(found));
        if sums.walks.is_multiple_of(WALKS_BETWEEN_REPORTS) {
            sums.say("running");
        }
    });
}

/// The title answered `answer` for the fade of the strands of `entity`: ours for the same thread, beside it.
pub(super) fn fade(asked: &Asked, entity: u64, answer: [f32; 4]) {
    thread_local!(static NEXT: Cell<u32> = const { Cell::new(0) });
    if Mode::now() != Mode::Check || !NEXT.replace(NEXT.get().wrapping_add(1)).is_multiple_of(16) {
        return;
    }
    let Some(kind) = asked.0.thread_kind() else {
        return;
    };
    let which = match asked.fade_of(entity, kind) {
        None => 2,
        Some(ours) => usize::from(ours.map(f32::to_bits) != answer.map(f32::to_bits)),
    };
    FADES[which].fetch_add(1, Relaxed);
}

/// What the call of the function of an arm, by its place in [`ARMS`], is sent to.
pub(super) fn given_hook(arm: usize) -> usize {
    GIVEN_HOOKS[arm].1 as *const () as usize
}

/// The check of the walk this thread is in.
fn with_check(f: impl FnOnce(&mut Check<'_>, &Process)) {
    let at = CHECK.get();
    if at != 0 {
        // SAFETY: the address of the check on [`walk`]'s frame, which is
        // below this call on this thread's stack; the title's walk does not
        // re-enter, so no other reference to it is live.
        let check = unsafe { &mut *(at as *mut Check<'_>) };
        // SAFETY: as in [`walk`].
        f(check, &unsafe { Process::new() });
    }
}

/// The title asks for a geometry (the closure's call).
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn geometry(
    scene: usize,
    entity: usize,
    piece: usize,
    level: usize,
    a5: usize,
    v528: usize,
    v530: usize,
    flags: usize,
    a9: usize,
    which: usize,
    v318: usize,
    v5a8: usize,
    a13: usize,
    a14: usize,
    a15: usize,
    attached: usize,
    counted: usize,
    a18: usize,
    bit56: usize,
    a20: usize,
    a21: usize,
) -> usize {
    with_check(|check, m| {
        let args = Geometry {
            level: level as u32,
            v528: v528 as u64,
            v530: v530 as u64,
            flags: flags as u32,
            a9: a9 as u32,
            which: which as u32,
            v318: v318 as u32,
            v5a8: v5a8 as u32,
            attached: attached as u64,
            counted: counted as u32,
            a18: a18 as u8,
            bit56: bit56 as u8,
            a20: a20 as u8,
            a21: a21 as u32,
        };
        check.geometry(
            m,
            &SeenGeometry {
                entity: entity as u64,
                piece: piece as u64,
                args,
            },
        );
    });
    // SAFETY: set by `place` before the call was redirected.
    let title: GeometryFn = unsafe { kept(&GEOMETRY) };
    let answer = title(
        scene, entity, piece, level, a5, v528, v530, flags, a9, which, v318, v5a8, a13, a14, a15,
        attached, counted, a18, bit56, a20, a21,
    );
    with_check(|check, m| check.geometry_answer(m, answer as u64));
    answer
}

/// The title adds an instance (the closure's call).
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn instance(
    scene: usize,
    record: usize,
    geometry: usize,
    rows: usize,
    a5: usize,
    a6: usize,
    mask: usize,
    a8: usize,
    a9: usize,
    a10: usize,
    a11: usize,
    a12: usize,
    a13: usize,
) -> usize {
    with_check(|check, m| {
        check.instance(
            m,
            &seen_instance(
                m,
                record,
                geometry,
                rows,
                a5,
                a6,
                mask,
                a8,
                a9,
                [a10, a11, a12, a13],
            ),
        )
    });
    title_instance()(
        scene, record, geometry, rows, a5, a6, mask, a8, a9, a10, a11, a12, a13,
    )
}

/// The title adds the instance of one place of a kind 9 entity.
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn spot(
    scene: usize,
    record: usize,
    geometry: usize,
    rows: usize,
    a5: usize,
    a6: usize,
    mask: usize,
    a8: usize,
    a9: usize,
    a10: usize,
    a11: usize,
    a12: usize,
    a13: usize,
) -> usize {
    with_check(|check, m| {
        check.spot(
            m,
            &seen_instance(
                m,
                record,
                geometry,
                rows,
                a5,
                a6,
                mask,
                a8,
                a9,
                [a10, a11, a12, a13],
            ),
        )
    });
    title_instance()(
        scene, record, geometry, rows, a5, a6, mask, a8, a9, a10, a11, a12, a13,
    )
}

/// The title adds the instance of one strand of an entity with pieces of
/// its own.
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn strand(
    scene: usize,
    record: usize,
    geometry: usize,
    rows: usize,
    a5: usize,
    a6: usize,
    mask: usize,
    a8: usize,
    a9: usize,
    a10: usize,
    a11: usize,
    a12: usize,
    a13: usize,
) -> usize {
    with_check(|check, m| {
        check.strand(
            m,
            &seen_instance(
                m,
                record,
                geometry,
                rows,
                a5,
                a6,
                mask,
                a8,
                a9,
                [a10, a11, a12, a13],
            ),
        )
    });
    title_instance()(
        scene, record, geometry, rows, a5, a6, mask, a8, a9, a10, a11, a12, a13,
    )
}

/// The title adds the instance of one strand of a merged body.
macro_rules! body {
    ($($name:ident = $within:literal;)*) => {$(
        #[allow(clippy::too_many_arguments)]
        pub(super) extern "system" fn $name(
            scene: usize, record: usize, geometry: usize, rows: usize, a5: usize, a6: usize, mask: usize, a8: usize, a9: usize,
            a10: usize, a11: usize, a12: usize, a13: usize,
        ) -> usize {
            if let Some(places) = HERE.get() {
                let title = Asked(places);
                with_check(|check, m| {
                    let theirs = seen_instance(m, record, geometry, rows, a5, a6, mask, a8, a9, [a10, a11, a12, a13]);
                    check.body(m, &title, $within, title.strand_room(), &theirs);
                });
            }
            title_instance()(scene, record, geometry, rows, a5, a6, mask, a8, a9, a10, a11, a12, a13)
        }
    )*};
}

body! {
    body_within = true;
    body_apart = false;
}

/// The title adds the scene's own instance, after the loop.
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn scene_instance(
    scene: usize,
    record: usize,
    geometry: usize,
    rows: usize,
    a5: usize,
    a6: usize,
    mask: usize,
    a8: usize,
    a9: usize,
    a10: usize,
    a11: usize,
    a12: usize,
    a13: usize,
) -> usize {
    with_check(|check, m| {
        check.scene_instance(
            m,
            &seen_instance(
                m,
                record,
                geometry,
                rows,
                a5,
                a6,
                mask,
                a8,
                a9,
                [a10, a11, a12, a13],
            ),
        )
    });
    title_instance()(
        scene, record, geometry, rows, a5, a6, mask, a8, a9, a10, a11, a12, a13,
    )
}

/// The walk calls one of the title's functions for a record: the
/// arguments are checked and the function runs as it is. None takes more than eight arguments, and none a float.
macro_rules! given {
    ($($name:ident = $which:literal, $arm:expr;)*) => {
        $(
            #[allow(clippy::too_many_arguments)]
            extern "system" fn $name(scene: usize, record: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize, a8: usize) -> usize {
                with_check(|check, m| check.given(m, $arm, &SeenCall { record: record as u64, a3: a3 as u32, a4: a4 as u32, a5: a5 as u32, a6: a6 as u8, a7: a7 as u8, a8: a8 as u8 }));
                // SAFETY: set by `place` before the call was redirected.
                let title: GivenFn = unsafe { kept(&GIVEN[$which]) };
                title(scene, record, a3, a4, a5, a6, a7, a8)
            }
        )*
        /// The arms one of the title's functions does, in the order of
        /// [`ARMS`], with the hook of its call.
        const GIVEN_HOOKS: [(Unported, GivenFn); ARMS.len()] = [$(($arm, $name)),*];
    };
}

given! {
    given_0 = 0, Unported::Kind0Or21;
    given_1 = 1, Unported::Composite;
    given_2 = 2, Unported::Kind25;
    given_3 = 3, Unported::Kind8;
    given_4 = 4, Unported::SimpleModel;
    given_5 = 5, Unported::Kind2;
    given_6 = 6, Unported::Kind23;
}

/// The simple-model function as the walk calls it for one strand of an entity with parts of its own.
#[allow(clippy::too_many_arguments)]
pub(super) extern "system" fn part(
    scene: usize,
    record: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
) -> usize {
    with_check(|check, m| {
        check.part(
            m,
            &SeenCall {
                record: record as u64,
                a3: a3 as u32,
                a4: a4 as u32,
                a5: a5 as u32,
                a6: a6 as u8,
                a7: a7 as u8,
                a8: a8 as u8,
            },
        )
    });
    // SAFETY: set by `place` before the call was redirected.
    let title: GivenFn = unsafe { kept(&PART) };
    title(scene, record, a3, a4, a5, a6, a7, a8)
}

/// The walk asks the title's row for a kind 12h or 13h entity of a
/// tagging scene: the function runs as it is, and the check gets the
/// call and its answer (a byte).
pub(super) extern "system" fn tagged(entity: usize, pointer: usize, count: usize) -> usize {
    with_check(|check, m| check.tagged(m, entity as u64, pointer as u64, count as u32));
    // SAFETY: set by `place` before the call was redirected.
    let title: TaggedFn = unsafe { kept(&TAGGED) };
    let answer = title(entity, pointer, count);
    with_check(|check, _| check.tagged_answer(answer as u8 != 0));
    answer
}

#[allow(clippy::too_many_arguments)]
fn seen_near(
    m: &impl Memory,
    record: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
) -> SeenNear {
    SeenNear {
        record: record as u64,
        a3: a3 as u32,
        a4: a4 as u32,
        a5: a5 as u16,
        a6: a6 as u32,
        out: (a7 != 0).then(|| m.u32(a7 as u64)),
        a8: a8 as u8,
    }
}

/// The walk asks the "near" function for a whole entity, or for one
/// strand: the arguments are checked, the function runs as it is, and
/// the check gets its answer (a byte).
macro_rules! near {
    ($($name:ident = $check:ident;)*) => {$(
        #[allow(clippy::too_many_arguments)]
        pub(super) extern "system" fn $name(scene: usize, record: usize, a3: usize, a4: usize, a5: usize, a6: usize, a7: usize, a8: usize) -> usize {
            with_check(|check, m| check.$check(m, &seen_near(m, record, a3, a4, a5, a6, a7, a8)));
            // SAFETY: set by `place` before the call was redirected.
            let title: NearFn = unsafe { kept(&NEAR) };
            let answer = title(scene, record, a3, a4, a5, a6, a7, a8);
            with_check(|check, m| check.near_answer(m, answer as u8 != 0));
            answer
        }
    )*};
}

near! {
    near_entity = near_entity;
    near_strand = near_strand;
}

/// The walk calls its last function for the scene.
pub(super) extern "system" fn tail(scene: usize) -> usize {
    with_check(|check, m| check.tail(m));
    // SAFETY: set by `place` before the call was redirected.
    let title: TailFn = unsafe { kept(&TAIL) };
    title(scene)
}
fn title_instance() -> InstanceFn {
    // SAFETY: set by `place` before any of its calls was redirected.
    unsafe { kept(&INSTANCE) }
}

/// The arguments of "add an instance" as the check takes them.
#[allow(clippy::too_many_arguments)]
fn seen_instance(
    m: &Process,
    record: usize,
    geometry: usize,
    rows: usize,
    a5: usize,
    a6: usize,
    mask: usize,
    a8: usize,
    a9: usize,
    last: [usize; 4],
) -> SeenInstance {
    let at = rows as u64;
    SeenInstance {
        record: record as u64,
        geometry: geometry as u64,
        rows: [
            m.bytes(at),
            m.bytes(at + 0x10),
            m.bytes(at + 0x20),
            m.bytes(at + 0x30),
        ],
        a5: a5 as u32,
        a6: a6 as u8,
        mask: mask as u8,
        a8: a8 as u32,
        a9: a9 as u64,
        a10: last[0] as u8,
        a11: last[1] as u8,
        a12: last[2] as u8,
        a13: last[3] as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hooks_of_the_arms_stand_in_the_arms_own_order() {
        assert!(
            GIVEN_HOOKS
                .iter()
                .zip(ARMS)
                .all(|((hook, _), (arm, _))| *hook == arm)
        );
    }

    #[test]
    fn the_sums_have_every_call_and_the_records_that_changed() {
        let mut sums = Sums::new();
        let equal = Tally {
            same_geometry: 3,
            same_instance: 2,
            same_body: [1, 4],
            same_near: [5, 6],
            same_tail: 1,
            ..Default::default()
        };
        sums.add(100, &equal);
        sums.add(
            50,
            &Tally {
                total_different: 2,
                cut: 1,
                same_part: 7,
                tagged: [9, 1, 0],
                ..Default::default()
            },
        );
        assert_eq!(
            (
                sums.walks,
                sums.records,
                sums.different,
                sums.walks_with_differences,
                sums.cut
            ),
            (2, 150, 2, 1, 1)
        );
        assert_eq!(sums.same, [3, 7, 7, 11, 2]);
        sums.after.add(&Again {
            records: 50,
            equal: 48,
            ..Default::default()
        });
        assert_eq!(
            (sums.after.walks, sums.after.records, sums.after.changed),
            (1, 50, 2)
        );
    }

    #[test]
    fn a_call_outside_a_checked_walk_only_goes_to_the_title() {
        with_check(|_, _| panic!("no walk is checked"));
    }
}
