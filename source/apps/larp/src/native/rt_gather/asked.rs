//! The questions the look still asks the title: its pure functions, called where the title's walk calls them.
//!
//! From EngineHook 3.3.0 (`enginehook-adapter/src/rt_gather/mod.rs`), Copyright (C) 2026 the EngineHook project,
//! GPL-3.0-or-later.

use larp_rt_gather::fade::fade;
use larp_rt_gather::head::Tangent;
use larp_rt_gather::mem::Process;
use larp_rt_gather::title::Title;

use super::places::Places;

/// Room the title's getters write whole rows into with aligned stores.
#[repr(C, align(16))]
struct Rows([[f32; 4]; 4]);

/// The title's pure functions, asked on the thread that runs its walk.
pub(super) struct Asked(pub(super) &'static Places);

impl Asked {
    /// The function at `slot` of the class of `entity`.
    ///
    /// # Safety
    /// `entity` is a live entity of the title.
    unsafe fn slot(entity: u64, slot: usize) -> usize {
        // SAFETY: by contract; an entity begins with its class's table.
        unsafe { (((entity as *const usize).read() + slot) as *const usize).read() }
    }

    fn rows(&self, entity: u64, slot: usize) -> Rows {
        let mut out = Rows([[0.0; 4]; 4]);
        // SAFETY: the look asks for live entities only; the getter of every class
        // writes its answer into the room given and nothing else.
        unsafe {
            let f: unsafe extern "system" fn(u64, *mut Rows) =
                std::mem::transmute(Self::slot(entity, slot));
            f(entity, &mut out);
        }
        out
    }

    fn word(&self, entity: u64, slot: usize) -> u64 {
        // SAFETY: as `rows`; these getters only answer.
        unsafe {
            let f: unsafe extern "system" fn(u64) -> u64 =
                std::mem::transmute(Self::slot(entity, slot));
            f(entity)
        }
    }
}

impl Tangent for Asked {
    fn tan(&self, radians: f32) -> f32 {
        // SAFETY: the title's `tanf`, set from the verified row.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "C" fn(f32) -> f32>(self.0.tan)(radians)
        }
    }
}

impl Title for Asked {
    fn centre(&self, entity: u64) -> [f32; 4] {
        self.rows(entity, self.0.slot_centre).0[0]
    }
    fn matrix(&self, entity: u64) -> [[f32; 4]; 4] {
        self.rows(entity, self.0.slot_matrix).0
    }
    fn bounds(&self, entity: u64) -> [[f32; 4]; 4] {
        self.rows(entity, self.0.slot_bounds).0
    }
    fn body_picture(&self, id: u32) -> u64 {
        let mut out = [0u64; 3];
        // SAFETY: a search of the title's tables that fills the room given and writes
        // nothing else.
        unsafe {
            let f = std::mem::transmute::<
                usize,
                unsafe extern "system" fn(*mut [u64; 3], u32) -> usize,
            >(self.0.body_picture);
            f(&mut out, id);
        }
        out[0]
    }
    fn body_frame(
        &self,
        rows: &[[f32; 4]; 4],
        axis: [f32; 4],
        place: [f32; 4],
        n: [f32; 5],
        turn: u32,
        number: u32,
    ) -> [[f32; 4]; 4] {
        type Frame = unsafe extern "system" fn(
            *mut Rows,
            *const Rows,
            *const Rows,
            *const Rows,
            f32,
            f32,
            f32,
            u32,
            u32,
            f32,
            f32,
        );
        let one = |v: [f32; 4]| Rows([v, [0.0; 4], [0.0; 4], [0.0; 4]]);
        let (mut out, rows, axis, place) =
            (Rows([[0.0; 4]; 4]), Rows(*rows), one(axis), one(place));
        // SAFETY: the function and its callees only read what they are
        // given and the title's constants and fill the answer (contract);
        // the rows and the axis are aligned as it reads them.
        unsafe {
            std::mem::transmute::<usize, Frame>(self.0.body_frame)(
                &mut out, &rows, &axis, &place, n[0], n[1], n[2], turn, number, n[3], n[4],
            )
        };
        out.0
    }
    fn strand_room(&self) -> u32 {
        // SAFETY: a constant of the process, read through the title's own
        // function.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn() -> u32>(self.0.strand_room)()
        }
    }
    fn fade(&self, entity: u64) -> [f32; 4] {
        let answer = self.rows(entity, self.0.slot_fade).0[0];
        super::beside::fade(self, entity, answer);
        answer
    }
    fn fade_of(&self, entity: u64, kind: u32) -> Option<[f32; 4]> {
        // SAFETY: what the title's getter of the same entity reads.
        let m = unsafe { Process::new() };
        fade(&m, &self.0.fades(), kind, entity)
    }
    fn shape_switch(&self, entity: u64) -> bool {
        self.word(entity, self.0.slot_shape_switch) as u8 != 0
    }
    fn shape_other(&self, entity: u64) -> u64 {
        self.word(entity, self.0.slot_shape_other)
    }
    fn shape(&self, entity: u64) -> u64 {
        self.word(entity, self.0.slot_shape)
    }
    fn kind9_record(&self, id: u32) -> u64 {
        // SAFETY: two pure functions of the title, set from the verified
        // row; the walk asks them the same way for the same entity.
        unsafe {
            let record = std::mem::transmute::<usize, unsafe extern "system" fn(u32) -> usize>(
                self.0.kind9_pool,
            )(id);
            if record == 0 {
                return 0;
            }
            let key = ((record + self.0.kind9_key_at) as *const u32).read_unaligned();
            let flags = ((record + self.0.kind9_flags_at) as *const u8).read();
            std::mem::transmute::<usize, unsafe extern "system" fn(u32, u8) -> u64>(
                self.0.kind9_second,
            )(key, flags)
        }
    }
    fn model_test_a(&self, model: u64, flag: u8) -> bool {
        // SAFETY: a pure function of the title, set from the verified row.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn(u64, u8) -> u8>(
                self.0.model_test_a,
            )(model, flag)
                != 0
        }
    }
    fn model_test_b(&self, model: u64, flag: u8) -> u8 {
        // SAFETY: as above.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn(u64, u8) -> u8>(
                self.0.model_test_b,
            )(model, flag)
        }
    }
    fn handle_flag(&self, handle: u32) -> u32 {
        // SAFETY: as above.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn(u32) -> u32>(self.0.handle_flag)(
                handle,
            )
        }
    }
    fn part_drawn(&self, part: u64) -> bool {
        self.word(part, self.0.slot_part_drawn) as u8 != 0
    }
    fn part_type(&self, part: u64) -> u32 {
        self.word(part, self.0.slot_part_type) as u32
    }
    fn part_model(&self, part: u64, far: bool) -> u64 {
        let at = if far {
            self.0.part_far
        } else {
            self.0.part_near
        };
        // SAFETY: a pure function of the title, set from the verified row,
        // for a part of a live composite; the composite function asks it
        // the same way.
        unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(u64) -> u64>(at)(part) }
    }
    fn level_for(&self, mask: u32, levels: u64) -> u32 {
        // SAFETY: as above.
        unsafe {
            std::mem::transmute::<usize, unsafe extern "system" fn(u32, u64) -> u32>(
                self.0.level_for,
            )(mask, levels)
        }
    }
}
