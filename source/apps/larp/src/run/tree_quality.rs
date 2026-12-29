use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

#[path = "tree_keys.rs"]
mod tree_keys;

const BUILD: &str = "b99f876b74d4a77f03af5f878223b27bd647b5c35a79d5decd9f716504239e93";
const CURRENT: usize = 0x068b_d138;
const LOOKUP: usize = 0x0529_0f80;
const COUNT: usize = 0x0767_65a4;
const ROWS: usize = 0x0767_65a8;
const GROUPS: usize = 0x0767_65b0;
const MAP: usize = 0x0767_65b8;
const ONE: usize = 0x05fc_6ed8;
const SCALAR: usize = 0x000b_0760;
const BOUNDS: usize = 0x0006_dfe0;
const DRAW: usize = 0x0557_9ce0;
const DRAW_ALT: usize = 0x04ed_f2b0;
const HANDOFF: usize = 0x00dc_576f;
const STOCK: [u8; 8] = [0xc5, 0xfa, 0x59, 0x05, 0xc1, 0x79, 0xaf, 0x05];
const FIXED: [u8; 8] = [0xc5, 0xfa, 0x59, 0x05, 0x61, 0x17, 0x20, 0x05];
const UNIT_ARG: [u8; 8] = [0xc7, 0x44, 0x24, 0x48, 0, 0, 0x80, 0x3f];

static BASE: AtomicUsize = AtomicUsize::new(0);
/// The scale `graphics.tree_distance` asks for, as bits; 0: the title's own, from its tree quality.
///
/// Raising the title's tree quality also delays the far stand-ins ([`HANDOFF`]) while each mesh
/// still ends where it did, which leaves a gap: those are the trees that vanish above Medium. This
/// scale moves only the changes between meshes, and never the end of the last one.
static OWN: AtomicU32 = AtomicU32::new(0);

unsafe fn requested(base: usize) -> f32 {
    match OWN.load(Ordering::Relaxed) {
        0 => unsafe { ((base + CURRENT) as *const f32).read_volatile() },
        own => f32::from_bits(own),
    }
}
type Ptr = *const u8;
type Lookup = unsafe extern "win64" fn(u32) -> u32;
type Scalar = unsafe extern "win64" fn(*mut u32, *mut i32, Ptr, u32, u32, u32, f32, u32, u8, f32);
type Bounds = unsafe extern "win64" fn(Ptr, Ptr, Ptr, f32, *mut u16);
type Draw = unsafe extern "win64" fn(Ptr, *mut f32, *mut f32) -> u32;

#[inline]
unsafe fn field<T: Copy>(p: Ptr, offset: usize) -> T {
    unsafe { p.add(offset).cast::<T>().read_unaligned() }
}

#[inline]
fn best_fit(d: &[f32; 4], last: usize, requested: f32) -> f32 {
    if !(1..=3).contains(&last) || (requested != 1.5 && requested != 2.0) {
        return 1.0;
    }
    let mut prev = 0.0;
    for &at in &d[..=last] {
        if !at.is_finite() || at <= prev {
            return 1.0;
        }
        prev = at;
    }
    if requested == 2.0 && d[last - 1] * 2.0 < d[last] {
        2.0
    } else if d[last - 1] * 1.5 < d[last] {
        1.5
    } else {
        1.0
    }
}

/// The ends of a tree's meshes with every one but the last `k` times farther. `k` is the scale the
/// meshes were marked with, and is kept even where rounding brings an end up to the last one: a
/// smaller one here would draw a mesh that was not marked.
#[inline]
fn stretched(d: [f32; 4], last: usize, k: f32) -> [f32; 4] {
    let rising = d[0] > 0.0 && d[..=last].windows(2).all(|pair| pair[0] < pair[1]) && d[last].is_finite();
    let mut out = d;
    if rising {
        for end in &mut out[..last] {
            *end = (*end * k).min(d[last]);
        }
    }
    out
}

#[inline]
unsafe fn factor(base: usize, obj: Ptr, mesh: Ptr, last: u32) -> f32 {
    if last == 0 || last > 3 || mesh.is_null() || obj.is_null() {
        return 1.0;
    }
    unsafe {
        let k = requested(base);
        if (k != 1.5 && k != 2.0) || field::<Ptr>(obj, 8) != mesh || u32::from(field::<u8>(obj, 0x127) & 3) != last
        {
            return 1.0;
        }
        let handle = field::<u32>(obj, 0x100);
        if handle & 0x3f_ffff == 0x3f_ffff {
            return 1.0;
        }
        let count = ((base + COUNT) as *const u32).read_volatile();
        let rows = ((base + ROWS) as *const Ptr).read_volatile();
        let groups = ((base + GROUPS) as *const u32).read_volatile();
        if rows.is_null()
            || count == 0
            || count > 65535
            || !groups.is_power_of_two()
            || ((base + MAP) as *const Ptr).read_volatile().is_null()
        {
            return 1.0;
        }
        let lookup: Lookup = std::mem::transmute(base + LOOKUP);
        let id = lookup(handle);
        if id >= count {
            return 1.0;
        }
        let row = rows.add(id as usize * 0xe0);
        if field::<u32>(row, 0) != handle
            || field::<u8>(row, 0x24) == 0
            || field::<u16>(row, 0x2a) != id as u16
            || tree_keys::TREES.binary_search(&field::<u64>(row, 0x10)).is_err()
        {
            return 1.0;
        }
        for i in 0..4 {
            let present = field::<usize>(mesh, 0x50 + i * 8) != 0;
            if present != (i <= last as usize) {
                return 1.0;
            }
        }
        let d = field::<[f32; 4]>(mesh, 0x70);
        best_fit(&d, last as usize, k)
    }
}

#[unsafe(naked)]
unsafe extern "win64" fn ordinary() {
    core::arch::naked_asm!("mov [rsp + 0x50], rbx", "jmp {}", sym scalar)
}

#[unsafe(naked)]
unsafe extern "win64" fn shared() {
    core::arch::naked_asm!("mov [rsp + 0x50], rdi", "jmp {}", sym scalar)
}

#[unsafe(naked)]
unsafe extern "win64" fn reselect() {
    core::arch::naked_asm!("mov [rsp + 0x50], r14", "jmp {}", sym scalar)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "win64" fn scalar(
    index: *mut u32,
    fade: *mut i32,
    mesh: Ptr,
    flags: u32,
    shift: u32,
    last: u32,
    distance: f32,
    forced: u32,
    lock: u8,
    obj: Ptr,
) {
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let original: Scalar = std::mem::transmute(base + SCALAR);
        let k = factor(base, obj, mesh, last);
        original(index, fade, mesh, flags, shift, last, distance, forced, lock, k);
    }
}

unsafe extern "win64" fn bounds(obj: Ptr, entity: Ptr, pass: Ptr, scale: f32, mask: *mut u16) {
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let original: Bounds = std::mem::transmute(base + BOUNDS);
        let last = u32::from(field::<u8>(obj, 0x127) & 3);
        if last != 0 && scale.is_finite() && scale > 0.0 {
            let k = factor(base, obj, field(obj, 8), last);
            if k == 2.0 && (scale * 2.0).is_finite() {
                original(obj, entity, pass, scale * 2.0, mask);
                if mask.read_unaligned() & 31 != 0 {
                    return;
                }
            }
            if k >= 1.5 && (scale * 1.5).is_finite() {
                original(obj, entity, pass, scale * 1.5, mask);
                if mask.read_unaligned() & 31 != 0 {
                    return;
                }
            }
        }
        original(obj, entity, pass, scale, mask);
    }
}

unsafe extern "win64" fn distances<const RVA: usize>(obj: Ptr, out: *mut f32, fades: *mut f32) -> u32 {
    let base = BASE.load(Ordering::Acquire);
    unsafe {
        let original: Draw = std::mem::transmute(base + RVA);
        let last = original(obj, out, fades);
        if (1..=3).contains(&last) {
            let k = factor(base, obj, field(obj, 8), last);
            if k > 1.0 {
                let ends = out.cast::<[f32; 4]>();
                ends.write_unaligned(stretched(ends.read_unaligned(), last as usize, k));
            }
        }
        last
    }
}

unsafe fn matches(at: usize, expected: &[u8]) -> bool {
    unsafe { std::slice::from_raw_parts(at as Ptr, expected.len()) == expected }
}

unsafe fn restore(at: usize, old: &[u8]) -> anyhow::Result<()> {
    unsafe {
        if !matches(at, old) {
            let now = std::slice::from_raw_parts(at as Ptr, old.len()).to_vec();
            let _ = larp_loader::patch(at, &now, old);
            anyhow::ensure!(matches(at, old), "tree v10 could not restore {at:#x}");
        }
    }
    Ok(())
}

fn supported(hash: &str) -> bool {
    hash.eq_ignore_ascii_case(BUILD)
}

#[allow(dead_code, reason = "the engine HNTR ships uses `install_distance`")]
pub(super) unsafe fn install(hash: &str, image: &larp_loader::LoadedImage) -> anyhow::Result<bool> {
    if !supported(hash) {
        tracing::warn!("tree v10 skipped, unsupported title build");
        return Ok(false);
    }
    unsafe { install_at(image.base()) }
}

const WORLD: [(usize, &[u8]); 5] = [
    (HANDOFF, &STOCK),
    (ONE, &[0, 0, 128, 63]),
    (0x0620_34b8, &[0, 0, 128, 63, 0, 0, 128, 63, 0, 0, 192, 63, 0, 0, 0, 64]),
    (0x0556_43be, &[0x48, 0x8b, 0x15, 0xb3, 0x22, 0x11, 2]),
    (0x054e_4ae3, &[0xc5, 0xfa, 0xc2, 5, 0x34, 0x25, 0xae, 0, 1]),
];

const GUARDS: [(usize, &[u8]); 11] = [
    (LOOKUP, &[0x41, 0x56, 0x56, 0x57, 0x55, 0x53, 0x8b, 0x05, 0x24, 0x56, 0x3e, 0x02]),
    (SCALAR, &[0x41, 0x57, 0x41, 0x56, 0x41, 0x54, 0x56, 0x57, 0x55, 0x53]),
    (BOUNDS, &[0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x55, 0x53]),
    (DRAW, &[0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x20, 0xc5]),
    (DRAW_ALT, &[0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x83, 0xec, 0x28]),
    (0x0005_1be1, &[0x48, 0x89, 0xcb]),
    (0x0008_fe5e, &[0x48, 0x89, 0xcf]),
    (0x0509_3273, &[0x49, 0x89, 0xce]),
    (0x0005_1c76, &UNIT_ARG),
    (0x0008_ff16, &UNIT_ARG),
    (0x0509_3f36, &UNIT_ARG),
];

/// The slots beside the replaced ones: each table's own scale of its distances.
const TABLES: [(usize, usize); 3] =
    [(0x0646_d1e0, 0x04e6_56e0), (0x0646_d850, 0x04e6_56e0), (0x0646_deb0, 0x04ed_f480)];

fn calls() -> [(usize, [u8; 5], usize); 5] {
    [
        (0x0005_1c8c, [0xe8, 0xcf, 0xea, 0x05, 0x00], ordinary as *const () as usize),
        (0x0008_ff2c, [0xe8, 0x2f, 0x08, 0x02, 0x00], shared as *const () as usize),
        (0x0509_3f4a, [0xe8, 0x11, 0xc8, 0x01, 0xfb], reselect as *const () as usize),
        (0x04ec_70d1, [0xe8, 0x0a, 0x6f, 0x1a, 0xfb], bounds as *const () as usize),
        (0x0557_9b17, [0xe8, 0xc4, 0x44, 0xaf, 0xfa], bounds as *const () as usize),
    ]
}

fn slots(base: usize) -> [(usize, [u8; 8], usize); 3] {
    [
        (0x0646_d1e8, (base + DRAW).to_le_bytes(), distances::<DRAW> as *const () as usize),
        (0x0646_d858, (base + DRAW).to_le_bytes(), distances::<DRAW> as *const () as usize),
        (0x0646_deb8, (base + DRAW_ALT).to_le_bytes(), distances::<DRAW_ALT> as *const () as usize),
    ]
}

/// The first of `sites` whose bytes are not the ones expected.
unsafe fn other_code(base: usize, sites: &[(usize, &[u8])]) -> Option<usize> {
    sites.iter().find(|(at, want)| unsafe { !matches(base + at, want) }).map(|&(at, _)| at)
}

unsafe fn other_mesh_code(base: usize) -> Option<usize> {
    unsafe {
        other_code(base, &GUARDS)
            .or_else(|| TABLES.iter().find(|(at, to)| !matches(base + at, &(base + to).to_le_bytes())).map(|t| t.0))
            .or_else(|| calls().iter().find(|(at, want, _)| !matches(base + at, want)).map(|c| c.0))
            .or_else(|| slots(base).iter().find(|(at, want, _)| !matches(base + at, want)).map(|s| s.0))
    }
}

fn distance_asked(value: Option<&str>) -> Option<f32> {
    match value?.trim().trim_end_matches(['x', 'X']) {
        "1.5" => Some(1.5),
        "2" => Some(2.0),
        _ => None,
    }
}

/// `graphics.tree_distance` (`LARP_TREE_DISTANCE`), for the engine HNTR ships. Unless it is asked
/// for, nothing is read or written; if any byte is not the one expected, nothing is written. The
/// title's tree quality keeps its limit.
#[allow(dead_code, reason = "the command-line engine follows the title's tree quality instead")]
pub(super) unsafe fn install_distance(hash: &str, base: usize) -> anyhow::Result<()> {
    let Some(scale) = distance_asked(std::env::var("LARP_TREE_DISTANCE").ok().as_deref()) else { return Ok(()) };
    if !supported(hash) {
        tracing::warn!("tree_distance: unknown title build; trees left as they are");
        return Ok(());
    }
    if unsafe { install_own(base, scale) }? {
        tracing::info!("tree_distance: detailed tree meshes reach x{scale} farther, up to where each tree's last mesh ends");
    }
    Ok(())
}

unsafe fn install_own(base: usize, scale: f32) -> anyhow::Result<bool> {
    if let Some(at) = unsafe { other_code(base, &WORLD).or_else(|| other_mesh_code(base)) } {
        tracing::warn!("tree_distance: title+{at:#x} is not what was expected; trees left as they are");
        return Ok(false);
    }
    OWN.store(scale.to_bits(), Ordering::Relaxed);
    let placed = unsafe { install_at(base) };
    if !matches!(placed, Ok(true)) {
        OWN.store(0, Ordering::Relaxed);
        unsafe { restore(base + HANDOFF, &STOCK)? };
    }
    placed
}

unsafe fn install_at(base: usize) -> anyhow::Result<bool> {
    let check = |rva, expected: &[u8]| unsafe { matches(base + rva, expected) };

    if let Some(at) = unsafe { other_code(base, &WORLD) } {
        tracing::warn!("tree v10 skipped, unexpected tree settings at {at:#x}");
        return Ok(false);
    }
    unsafe {
        if larp_loader::patch(base + HANDOFF, &STOCK, &FIXED).is_err() || !check(HANDOFF, &FIXED) {
            restore(base + HANDOFF, &STOCK)?;
            tracing::warn!("tree v10 skipped, could not install 1x handoff");
            return Ok(false);
        }
    }
    if unsafe { other_mesh_code(base) }.is_some() {
        tracing::warn!("tree v10 kept 1x requests and handoff only, conflicting mesh code");
        return Ok(false);
    }
    let (calls, slots) = (calls(), slots(base));

    let mut undo: Vec<(usize, &[u8])> = Vec::with_capacity(calls.len() + slots.len());
    unsafe {
        let result = (|| -> anyhow::Result<()> {
            for (at, old, target) in &calls {
                undo.push((base + at, old));
                larp_loader::call_site(base + at, old, *target)?;
                anyhow::ensure!(!check(*at, old), "unchanged tree call at {at:#x}");
            }
            for (at, old, target) in &slots {
                undo.push((base + at, old));
                let new = target.to_le_bytes();
                larp_loader::patch(base + at, old, &new)?;
                anyhow::ensure!(check(*at, &new), "tree slot write failed at {at:#x}");
            }
            Ok(())
        })();
        if let Err(error) = result {
            for (at, old) in undo.into_iter().rev() {
                restore(at, old)?;
            }
            tracing::warn!("tree v10 kept 1x requests and handoff only ({error})");
            return Ok(false);
        }
    }
    BASE.store(base, Ordering::Release);
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::{Mutex, PoisonError};
    use windows_sys::Win32::System::Memory::{MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc, VirtualFree};

    /// `BASE` and `OWN` are the process's.
    static ONE_TITLE: Mutex<()> = Mutex::new(());
    const PALM: [f32; 4] = [18.0, 30.0, 45.0, 9998.0];
    const HANDLE: u32 = 0x40_0007;

    struct Title {
        base: usize,
        rows: Vec<u8>,
        object: Vec<u8>,
        mesh: Vec<u8>,
    }

    fn put(bytes: &mut [u8], at: usize, value: &[u8]) {
        bytes[at..at + value.len()].copy_from_slice(value);
    }

    impl Title {
        fn new() -> Self {
            const BYTES: usize = 0x0768_0000;
            let base = unsafe { VirtualAlloc(std::ptr::null(), BYTES, MEM_RESERVE | MEM_COMMIT, PAGE_EXECUTE_READWRITE) };
            assert!(!base.is_null());
            let title = Title { base: base as usize, rows: vec![0; 4 * 0xe0], object: vec![0; 0x200], mesh: vec![0; 0x100] };
            for (at, code) in WORLD.iter().chain(&GUARDS) {
                title.write(*at, code);
            }
            for (at, to) in TABLES {
                title.write(at, &(title.base + to).to_le_bytes());
            }
            for (at, code, _) in calls() {
                title.write(at, &code);
            }
            for (at, code, _) in slots(title.base) {
                title.write(at, &code);
            }
            title
        }

        fn write(&self, at: usize, bytes: &[u8]) {
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), (self.base + at) as *mut u8, bytes.len()) };
        }

        fn read(&self, at: usize, len: usize) -> Vec<u8> {
            unsafe { std::slice::from_raw_parts((self.base + at) as Ptr, len) }.to_vec()
        }

        /// Every site the hook reads or writes.
        fn sites(&self) -> Vec<(usize, usize)> {
            WORLD
                .iter()
                .chain(&GUARDS)
                .map(|(at, code)| (*at, code.len()))
                .chain(TABLES.map(|(at, _)| (at, 8)))
                .chain(calls().map(|(at, ..)| (at, 5)))
                .chain(slots(self.base).map(|(at, ..)| (at, 8)))
                .collect()
        }

        fn code(&self) -> Vec<Vec<u8>> {
            self.sites().into_iter().map(|(at, len)| self.read(at, len)).collect()
        }

        /// One of the known trees, with the meshes and ends given; the title's own scale is 1.
        fn plant(&mut self, ends: [f32; 4], last: u8) {
            self.write(CURRENT, &1f32.to_le_bytes());
            self.write(COUNT, &4u32.to_le_bytes());
            let rows = self.rows.as_ptr() as usize;
            self.write(ROWS, &rows.to_le_bytes());
            self.write(GROUPS, &8u32.to_le_bytes());
            self.write(MAP, &rows.to_le_bytes());
            // mov eax, 2; ret
            self.write(LOOKUP, &[0xb8, 2, 0, 0, 0, 0xc3]);
            let row = 2 * 0xe0;
            put(&mut self.rows, row, &HANDLE.to_le_bytes());
            put(&mut self.rows, row + 0x10, &tree_keys::TREES[12].to_le_bytes());
            put(&mut self.rows, row + 0x24, &[1]);
            put(&mut self.rows, row + 0x2a, &2u16.to_le_bytes());
            let mesh = self.mesh.as_ptr() as usize;
            put(&mut self.object, 8, &mesh.to_le_bytes());
            put(&mut self.object, 0x100, &HANDLE.to_le_bytes());
            put(&mut self.object, 0x127, &[0xf8 | last]);
            for level in 0..=usize::from(last) {
                put(&mut self.mesh, 0x50 + 8 * level, &1usize.to_le_bytes());
            }
            for (i, end) in ends.iter().enumerate() {
                put(&mut self.mesh, 0x70 + 4 * i, &end.to_le_bytes());
            }
        }

        fn factor(&self, last: u32) -> f32 {
            unsafe { factor(self.base, self.object.as_ptr(), self.mesh.as_ptr(), last) }
        }
    }

    impl Drop for Title {
        fn drop(&mut self) {
            BASE.store(0, Ordering::Release);
            OWN.store(0, Ordering::Relaxed);
            unsafe { VirtualFree(self.base as *mut _, 0, MEM_RELEASE) };
        }
    }

    #[test]
    fn only_the_two_distances_offered_are_asked_for() {
        assert_eq!([Some("1.5x"), Some("1.5"), Some(" 2x "), Some("2")].map(distance_asked), [Some(1.5), Some(1.5), Some(2.0), Some(2.0)]);
        assert_eq!([None, Some(""), Some("1x"), Some("1"), Some("3x"), Some("nan")].map(distance_asked), [None; 6]);
    }

    #[test]
    fn the_distance_is_placed_whole_or_not_at_all() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let title = Title::new();
        let before = title.code();
        for (at, len) in title.sites() {
            let was = title.read(at + len - 1, 1)[0];
            title.write(at + len - 1, &[was ^ 0x10]);
            let changed = title.code();
            assert!(!unsafe { install_own(title.base, 2.0) }.unwrap(), "{at:#x}");
            assert!(title.code() == changed, "{at:#x}");
            assert_eq!((BASE.load(Ordering::Acquire), OWN.load(Ordering::Relaxed)), (0, 0));
            title.write(at + len - 1, &[was]);
        }
        assert!(title.code() == before);
        assert!(unsafe { install_own(title.base, 2.0) }.unwrap());
        assert_eq!(title.read(HANDOFF, 8), FIXED);
        for (at, _, hook) in slots(title.base) {
            assert_eq!(title.read(at, 8), hook.to_le_bytes());
        }
        for (at, was, _) in calls() {
            assert_ne!(title.read(at, 5), was, "{at:#x}");
        }
        for (at, code) in WORLD[1..].iter().chain(&GUARDS) {
            assert_eq!(title.read(*at, code.len()), *code, "{at:#x}");
        }
    }

    #[test]
    fn the_distance_reaches_known_trees_with_the_title_s_quality_untouched() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let mut title = Title::new();
        title.plant(PALM, 3);
        assert_eq!(title.factor(3), 1.0, "not asked: the title's own scale");
        for scale in [1.5f32, 2.0] {
            OWN.store(scale.to_bits(), Ordering::Relaxed);
            assert_eq!(title.factor(3), scale);
            assert_eq!(title.factor(2), 1.0);
        }
        assert_eq!(title.read(CURRENT, 4), 1f32.to_le_bytes());
        put(&mut title.rows, 2 * 0xe0 + 0x10, &1u64.to_le_bytes());
        assert_eq!(title.factor(3), 1.0, "not a tree");
    }

    /// The mesh drawn at each distance, up to the end of the last one, is one of the meshes marked
    /// there; and that end, where the far stand-in takes over, does not move.
    #[test]
    fn no_distance_is_left_without_a_marked_mesh_and_the_last_end_never_moves() {
        let level = |ends: &[f32], at: f32| ends.iter().position(|&end| at < end);
        for ends in [PALM, [18.0, 30.0, 45.0, 91.0], [18.0, 30.0, 45.0, 90.0], [7.3, 21.7, 33.3, 66.700005], [5.0, 9.0, 40.0, 40.5]] {
            for size in [0.37f32, 0.9, 1.0, 1.13, 2.71] {
                for asked in [1.5, 2.0] {
                    let k = best_fit(&ends, 3, asked);
                    let drawn = stretched(ends.map(|end| end * size), 3, k);
                    assert_eq!(drawn[3], ends[3] * size);
                    assert!(drawn.windows(2).all(|pair| pair[0] <= pair[1]), "{drawn:?}");
                    let marked = ends.map(|end| end * size * k);
                    for step in 0..4000 {
                        let at = drawn[3].min(300.0) * step as f32 / 4000.0;
                        assert_eq!(level(&drawn, at), level(&marked, at), "{ends:?} x{k} size {size} at {at}");
                    }
                }
            }
        }
    }

    #[test]
    fn ends_that_do_not_rise_are_left_as_they_are() {
        for ends in [[0.0, 1.0, 2.0, 3.0], [18.0, 30.0, 25.0, 90.0], [18.0, 30.0, 45.0, f32::INFINITY]] {
            assert_eq!(stretched(ends, 3, 2.0), ends);
        }
        assert_eq!(stretched([10.0, 30.0, 0.0, 0.0], 1, 2.0), [20.0, 30.0, 0.0, 0.0]);
    }

    #[test]
    fn primary_tree_keys_only() {
        let keys = &tree_keys::TREES;
        assert_eq!(keys.len(), 403);
        assert!(keys.windows(2).all(|a| a[0] < a[1]));
        for key in [0xd54aaff52fb779d4, 0x180d045c67d3186b, 0x864a2d1a6219793f] {
            assert!(keys.binary_search(&key).is_ok());
        }
        for proxy in [0xa8d4a1bce1a05953, 0x2d44c0310b64cae6, 0x654053d6ee2187c9] {
            assert!(keys.binary_search(&proxy).is_err());
        }
    }

    #[test]
    fn finite_ends_preserve_high_when_doubling_would_fail() {
        for (end, high, ultra) in [
            (9998.0, 1.5, 2.0),
            (91.0, 1.5, 2.0),
            (90.0, 1.5, 1.5),
            (80.0, 1.5, 1.5),
            (67.5, 1.0, 1.0),
            (40.0, 1.0, 1.0),
            (f32::NAN, 1.0, 1.0),
            (f32::INFINITY, 1.0, 1.0),
        ] {
            let d = [18.0, 30.0, 45.0, end];
            assert_eq!(best_fit(&d, 3, 1.0), 1.0);
            assert_eq!(best_fit(&d, 3, 1.5), high);
            assert_eq!(best_fit(&d, 3, 2.0), ultra);
        }
        assert_eq!(best_fit(&[10.0, 17.0, 0.0, 0.0], 1, 2.0), 1.5);
        assert_eq!(best_fit(&[10.0, 20.0, 30.0, 0.0], 2, 2.0), 1.0);
    }

    #[test]
    fn invalid_inputs_keep_stock() {
        let royal = [18.0, 30.0, 45.0, 9998.0];
        assert_eq!(best_fit(&royal, 0, 2.0), 1.0);
        assert_eq!(best_fit(&royal, 4, 2.0), 1.0);
        assert_eq!(best_fit(&royal, 3, f32::NAN), 1.0);
        assert_eq!(best_fit(&[0.0, 15.0, 30.0, 9998.0], 3, 2.0), 1.0);
        assert_eq!(best_fit(&royal, 3, 1.0), 1.0);
        assert_eq!(best_fit(&royal, 3, 3.0), 1.0);
        assert_eq!(best_fit(&[18.0, 18.0, 45.0, 9998.0], 3, 2.0), 1.0);
        assert_eq!(best_fit(&[18.0, 30.0, 25.0, 9998.0], 3, 2.0), 1.0);
    }

    #[test]
    fn a_lookup_without_a_selector_slot_or_object_keeps_stock() {
        let mesh = [0u8; 0x100];
        let obj = [0u8; 0x200];
        for last in [0, 4, 9] {
            assert_eq!(unsafe { factor(0, obj.as_ptr(), mesh.as_ptr(), last) }, 1.0);
        }
        assert_eq!(unsafe { factor(0, std::ptr::null(), mesh.as_ptr(), 2) }, 1.0);
        assert_eq!(unsafe { factor(0, obj.as_ptr(), std::ptr::null(), 2) }, 1.0);
    }

    #[test]
    fn the_fixed_handoff_reads_the_games_own_constant_one() {
        assert_eq!(STOCK[..4], FIXED[..4]);
        assert_ne!(STOCK[4..], FIXED[4..]);
        let fixed = u32::from_le_bytes(FIXED[4..].try_into().unwrap());
        assert_eq!(HANDOFF + 8 + fixed as usize, ONE);
        assert_ne!(HANDOFF + 8 + u32::from_le_bytes(STOCK[4..].try_into().unwrap()) as usize, ONE);
    }

    #[test]
    fn only_the_retail_build_is_supported() {
        assert!(supported(BUILD));
        assert!(supported(&BUILD.to_ascii_uppercase()));
        assert!(!supported(&"0".repeat(64)));
        assert!(!supported(""));
        assert!(!supported(&BUILD[1..]));
    }

    #[test]
    fn an_image_that_is_not_the_retail_one_is_left_untouched_and_the_hook_stays_inactive() {
        let _one = ONE_TITLE.lock().unwrap_or_else(PoisonError::into_inner);
        let image = vec![0u8; 0x0770_0000];
        assert!(!unsafe { install_at(image.as_ptr() as usize) }.unwrap());
        assert_eq!(BASE.load(Ordering::Acquire), 0);
        assert!(image.iter().all(|&b| b == 0));
    }
}
