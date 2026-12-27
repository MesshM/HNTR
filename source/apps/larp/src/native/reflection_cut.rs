//! The title's G-buffer and reflection targets: views, extents and the edges that make,
//! place and drop them. Patch only verified direct edges before entry.
//! Register alongside the native mode table with reflection_cut::install(base).
use anyhow::{Result, ensure};
use larp_gpu::rrdecode::frontdoor as rr;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Acquire, Release},
};

static BASE: AtomicUsize = AtomicUsize::new(0);

fn base() -> usize {
    BASE.load(Acquire)
}

// All addresses below belong to the installed image, current title TLS,
// or views pinned by the phase. No title callbacks from host recorder scope.
pub(super) unsafe fn read<T: Copy>(at: usize) -> T {
    unsafe { (at as *const T).read_unaligned() }
}

pub(super) unsafe fn global(rva: usize) -> usize {
    unsafe { read(base() + rva) }
}

pub(super) unsafe fn call(rva: usize) {
    let f: unsafe extern "system" fn() = unsafe { std::mem::transmute(base() + rva) };
    unsafe { f() };
}

unsafe fn context_call(rva: usize, arg: usize) {
    let f: unsafe extern "system" fn(usize) = unsafe { std::mem::transmute(base() + rva) };
    unsafe { f(arg) };
}

pub(super) unsafe fn backing(view: usize) -> usize {
    if view == 0 {
        return 0;
    }
    unsafe { read(view + 8) }
}

pub(super) unsafe fn resource(view: usize) -> usize {
    let texture = unsafe { backing(view) };
    if texture == 0 {
        return 0;
    }
    unsafe { read(texture + 0x20) }
}

const WHOLE_TEXTURE_FROM: u16 = 0xf000;

pub(super) unsafe fn target_extent(target: usize) -> Option<[u32; 2]> {
    if target == 0 {
        return None;
    }
    unsafe { mip_extent(backing(target), read::<u8>(target + 0x12) >> 1 & 15) }
}

pub(super) unsafe fn view_extent(view: usize) -> Option<[u32; 2]> {
    if view == 0 {
        return None;
    }
    unsafe {
        let whole = read::<u16>(view + 0x16) >= WHOLE_TEXTURE_FROM;
        let mip = if whole { 0 } else { read::<u8>(view + 0x12) & 15 };
        mip_extent(backing(view), mip)
    }
}

unsafe fn mip_extent(tex: usize, mip: u8) -> Option<[u32; 2]> {
    if tex == 0 {
        return None;
    }
    let size = [0x38, 0x3a].map(|off| u32::from(unsafe { read::<u16>(tex + off) }) >> mip);
    (!size.contains(&0)).then_some(size)
}

unsafe fn refresh() -> bool {
    let ids = [0x9188b40, 0x9188b48, 0x9188b50].map(|rva| unsafe {
        let view = global(rva);
        if view == 0 || read::<u8>(view + 0x13) != (if rva == 0x9188b40 { 29 } else { 28 }) {
            return 0;
        }
        resource(view)
    });
    rr::register_front_door_guides(ids[0], ids[1], ids[2])
}

unsafe extern "system" fn create(arg: usize) {
    unsafe {
        context_call(0x5706610, arg);
        refresh();
        super::pt_frontdoor::create_targets();
    }
}

unsafe extern "system" fn destroy() {
    rr::clear_front_door_guides();
    rr::clear_captures();
    unsafe { super::pt_frontdoor::destroy_targets(); call(0x355cbe0) };
}

const LAYERS: usize = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct LayerAddresses {
    raw: usize,
    distance: usize,
    owners: usize,
    spatial: usize,
    mirror: usize,
    parity: usize,
    uavs: [usize; 2],
    srvs: [usize; 2],
}

impl LayerAddresses {
    const fn indexed(layer: usize) -> Self {
        let slot = 8 * layer;
        let pair = 16 * layer;
        Self {
            raw: 0x876e210 + slot,
            distance: 0x876e2d0 + slot,
            owners: 0x876e3a0 + slot,
            spatial: 0x876e330 + slot,
            mirror: 0x876e8a0 + slot,
            parity: 0x876e190 + 4 * layer,
            uavs: [0x876e8f0 + pair, 0x876e8f8 + pair],
            srvs: [0x876e920 + pair, 0x876e928 + pair],
        }
    }

    const fn written(self) -> [usize; 4] {
        [self.spatial, self.mirror, self.uavs[0], self.uavs[1]]
    }

    fn output(self, index: usize, glass_temporal: bool, parity: usize) -> Option<(usize, usize)> {
        if index == 1 && !glass_temporal {
            Some((self.spatial, 0x876e318))
        } else {
            Some((*self.uavs.get(parity)?, *self.srvs.get(parity)?))
        }
    }
}

fn reflection_pool_views() -> impl Iterator<Item = usize> {
    (0..LAYERS).flat_map(|layer| {
        let a = LayerAddresses::indexed(layer);
        [a.raw, a.distance, a.owners, a.spatial, a.mirror, a.uavs[0], a.uavs[1]]
    }).chain([0x876e290])
}

unsafe extern "system" fn place_reflection_texture(texture: usize, placement: usize) {
    let place: unsafe extern "system" fn(usize, usize) =
        unsafe { std::mem::transmute(base() + 0x131a270) };
    if texture != 0 && reflection_pool_views().any(|rva| unsafe { backing(global(rva)) == texture }) {
        rr::reflection_allocation(|| unsafe { place(texture, placement) });
    } else {
        unsafe { place(texture, placement) };
    }
}

// As in 0x4d5ac0: use the view's six-byte range, including its plane.
// A resource without a tracked state slot needs no SGA transition.
pub(super) unsafe fn transition(ctx: usize, view: usize, usage: u16) {
    let tex = unsafe { backing(view) };
    if tex == 0 {
        return;
    }
    unsafe {
        if read::<u16>(tex + 0x12).wrapping_sub(1) >= read::<u16>(base() + 0xa943ab8) {
            return;
        }
        let mut range = [0u32; 2];
        std::ptr::copy_nonoverlapping((view + 0x12) as *const u8, range.as_mut_ptr().cast(), 6);
        ((ctx + 0x121a4) as *mut u8).write(1);
        let change: unsafe extern "system" fn(usize, usize, usize, *const u32, u16) =
            std::mem::transmute(base() + 0x4dbce00);
        change(ctx, 0, tex, range.as_ptr(), usage);
    }
}

pub(super) unsafe fn open(ctx: usize) -> usize {
    unsafe {
        context_call(0x4e34020, ctx + 0x12780);
        if read::<usize>(ctx + 0x127c8) == 0 {
            context_call(0x188430, ctx + 0x12780);
        }
        read(ctx + 0x127c8)
    }
}

pub(super) fn slot() -> Option<usize> {
    let tls = larp_loader::title_tls_block()?;
    unsafe {
        let flags = read::<u32>(tls + 0x12d8);
        let i = read::<u32>(
            base()
                + if flags & 0x26 != 0 {
                    0xa210d14
                } else {
                    0xa210d10
                },
        );
        (i < 2).then_some(i as usize)
    }
}

pub(super) fn context() -> Option<usize> {
    let tls = larp_loader::title_tls_block()?;
    unsafe {
        let ctx = read::<usize>(tls + 0x12a8);
        (ctx != 0 && read::<u8>(ctx + 0x1220c) == 1).then_some(ctx)
    }
}

pub(super) unsafe fn srv(target: usize) -> Option<usize> {
    let texture = unsafe { backing(target) };
    if texture == 0 {
        return None;
    }
    let v = unsafe { read::<usize>(texture + 0x28) };
    (v != 0).then_some(v)
}

unsafe fn scene_geometry(command: usize) -> Option<rr::SceneGeometry> {
    unsafe {
        let (ctx, s) = (context()?, slot()?);
        let views = [srv(global(0x7665bc0))?, srv(global(0x9188b48))?];
        let count = read::<u16>(base() + 0xa943ab8);
        if views.iter().any(|&view| {
            backing(view) == 0 || read::<u16>(backing(view) + 0x12).wrapping_sub(1) >= count
        }) || open(ctx) != command
        {
            return None;
        }
        for view in views {
            transition(ctx, view, 0x103);
        }
        if open(ctx) != command {
            return None;
        }
        let [depth, normal] = views.map(|view| resource(view));
        let viewport = base() + 0xa94bbb0 + 0x730 * s;
        let [near, far, fov_degrees, aspect] = read::<[f32; 4]>(viewport + 0x6d0);
        Some(rr::SceneGeometry {
            depth,
            normal,
            stencil: resource(global(0x8d41f78)),
            camera: larp_gpu::framegen::Camera {
                matrix: read(viewport + 0xc0),
                near,
                far,
                fov_degrees,
                aspect,
            },
        })
    }
}

/// # Safety
/// Invoke once on the verified mapped build before any title thread starts.
/// A failed installation aborts startup.
pub(super) unsafe fn install(image: usize) -> Result<()> {
    let sites = [
        (
            0x3563140usize,
            0x5706610usize,
            true,
            create as *const () as usize,
        ),
        (0x56fef0c, 0x5706610, false, create as *const () as usize),
        (0x355cb6e, 0x355cbe0, false, destroy as *const () as usize),
        (0x24740d0, 0x131a270, false, place_reflection_texture as *const () as usize),
    ];
    let entries = sites.map(|(rva, dst, tail, hook)| {
        let mut bytes = [if tail { 0xe9 } else { 0xe8 }; 5];
        bytes[1..].copy_from_slice(&((dst as i32) - (rva as i32) - 5).to_le_bytes());
        (image + rva, bytes, tail, hook)
    });
    for (at, expected, _, _) in entries {
        ensure!(
            unsafe { read::<[u8; 5]>(at) } == expected,
            "unexpected reflection edge at {:#x}",
            at - image
        );
    }
    ensure!(
        BASE.compare_exchange(0, image, Release, Acquire).is_ok(),
        "reflection producer already installed"
    );
    for (at, bytes, tail, hook) in entries {
        unsafe {
            if tail {
                larp_loader::jmp_site(at, &bytes, hook)
            } else {
                larp_loader::call_site(at, &bytes, hook)
            }
        }
        .map_err(|e| anyhow::anyhow!("reflection edge {:#x} failed: {e:?}", at - image))?;
    }
    unsafe {
        rr::install_refresh(refresh);
        rr::install_target_publisher(super::pt_frontdoor::publish_pool_exempt_targets);
        rr::install_scene_geometry(scene_geometry);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn layer_addresses_follow_the_title_array_layout() {
        let expected = [
            [0x876e210, 0x876e2d0, 0x876e3a0, 0x876e330, 0x876e8a0, 0x876e190, 0x876e8f0, 0x876e8f8, 0x876e920, 0x876e928],
            [0x876e218, 0x876e2d8, 0x876e3a8, 0x876e338, 0x876e8a8, 0x876e194, 0x876e900, 0x876e908, 0x876e930, 0x876e938],
            [0x876e220, 0x876e2e0, 0x876e3b0, 0x876e340, 0x876e8b0, 0x876e198, 0x876e910, 0x876e918, 0x876e940, 0x876e948],
        ];
        let image: std::collections::BTreeMap<_, _> = expected.into_iter().flatten().enumerate()
            .map(|(value, rva)| (rva, value + 1)).collect();
        for (index, expected) in expected.into_iter().enumerate() {
            let a = LayerAddresses::indexed(index);
            let slots = [
                a.raw, a.distance, a.owners, a.spatial, a.mirror, a.parity,
                a.uavs[0], a.uavs[1], a.srvs[0], a.srvs[1],
            ];
            assert_eq!(slots.map(|rva| image[&rva]), expected.map(|rva| image[&rva]));
        }
    }

    #[test]
    fn first_placement_protects_all_reflection_writes_and_native_reads() {
        let views = reflection_pool_views().collect::<Vec<_>>();
        assert_eq!(views.len(), 22);
        for layer in 0..LAYERS {
            let a = LayerAddresses::indexed(layer);
            for rva in a.written().into_iter().chain([a.raw, a.distance, a.owners]) {
                assert!(views.contains(&rva));
            }
        }
        assert!(views.contains(&0x876e290));
    }

    const TEXTURE_SIZE: [u16; 2] = [3840, 2160];
    static COUNTING_CLEARS: std::sync::Mutex<()> = std::sync::Mutex::new(());

    struct Views {
        texture: Box<[u16; 0x20]>,
        view: Box<[u16; 0x10]>,
    }

    impl Views {
        fn new() -> Self {
            let mut texture = Box::new([0; 0x20]);
            texture[0x1c..0x1e].copy_from_slice(&TEXTURE_SIZE);
            let mut view = Box::new([0; 0x10]);
            let at = texture.as_ptr() as u64;
            for (i, word) in view[4..8].iter_mut().enumerate() {
                *word = (at >> (16 * i)) as u16;
            }
            Self { texture, view }
        }

        fn range(mut self, first: u16, last: u16) -> Self {
            (self.view[9], self.view[11]) = (first, last);
            self
        }

        fn at(&self) -> usize {
            assert_eq!(self.texture[0x1c..0x1e], TEXTURE_SIZE);
            self.view.as_ptr() as usize
        }
    }

    #[test]
    fn a_view_of_the_whole_texture_has_the_texture_s_extent() {
        let whole = Views::new().range(0xffff, 0xffff);
        assert_eq!(unsafe { view_extent(whole.at()) }, Some([3840, 2160]));
        assert_eq!(unsafe { target_extent(whole.at()) }, None);
    }

    #[test]
    fn a_view_s_first_mip_and_a_target_s_mip_halve_the_extent() {
        let plane_one = 1 << 4;
        for (first, size) in [(0, [3840, 2160]), (1, [1920, 1080]), (2 | plane_one, [960, 540])] {
            assert_eq!(unsafe { view_extent(Views::new().range(first, 0).at()) }, Some(size));
        }
        for (mip, size) in [(0u16, [3840, 2160]), (1, [1920, 1080]), (2, [960, 540])] {
            for low_bit in [0, 1] {
                assert_eq!(unsafe { target_extent(Views::new().range(mip << 1 | low_bit, 0xffff).at()) }, Some(size));
            }
        }
        assert_eq!(unsafe { view_extent(0) }, None);
        assert_eq!(unsafe { target_extent(0) }, None);
    }
}
