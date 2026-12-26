//! VK-02 SPIR-V: GFX10 programs translated by pengvin-shader (see
//! ../translator-study), run here and checked against plain Rust.
//! Twice: title memory as one block, as the translator expects it, and as
//! scattered pages found through a directory (../translator-study/directory.patch),
//! as HNTR keeps it.
//! Set 0 is the translator's indexed contract: binding 0 the block that holds
//! title memory, sampled images from binding 2, storage images from 29.
use crate::gpu::{Buf, Gpu, Img, LAYERS};
use anyhow::{Context, Result, ensure};
use ash::vk;
use vk::{DescriptorType as T, ImageLayout as L, ImageUsageFlags as U, MemoryPropertyFlags as M, ShaderStageFlags as Stage};

const ARENA: u64 = 4 << 20;
const CONSTANTS: u32 = 0x1_0000;
const INPUT: u32 = 0x2_fe00; // runs over a page end, as OUTPUT
const PAGES: usize = 1 << 21;
/// Title address of the block when its pages are scattered: over 32 bits.
const HIGH: u64 = 0x12_3456_0000;
const TABLE: u32 = 0x5_0000;
const VERTICES: u32 = 0x6_ffe0;
const OUTPUT: u32 = 0x10_ff00;
const SIDE: u32 = 64;
const FLOATS: vk::Format = vk::Format::R32G32B32A32_SFLOAT;
/// Sampled and storage arrays the image program declares: float, uint, sint 2D.
const SAMPLED: [u32; 3] = [3, 12, 21];
const STORAGE: [u32; 3] = [30, 37, 44];

/// Where page `page` of the block lies when scattered; the last keeps its place.
fn scatter(page: u64) -> u64 {
    if page == (ARENA >> 16) - 1 { page } else { (page * 37 + 11) % ((ARENA >> 16) - 1) }
}

struct Rig<'a> {
    g: &'a Gpu,
    arena: Buf<'a>,
    _globals: Buf<'a>,
    /// Scattered: the directory, and where the block starts for the title.
    _directory: Option<Buf<'a>>,
    /// Zeros, stores that go nowhere, faults (dword 0 a sink).
    special: [Buf<'a>; 3],
    base: u64,
    set_layout: vk::DescriptorSetLayout,
    layout: vk::PipelineLayout,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
}
impl<'a> Rig<'a> {
    fn new(g: &'a Gpu, scattered: bool) -> Result<Self> {
        let d = &g.d;
        let arena = g.buffer(ARENA, M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED)?;
        let globals = g.buffer(64, M::HOST_VISIBLE | M::HOST_COHERENT)?;
        globals.bytes().fill(0);
        let page = || g.buffer(0x1_0000, M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED);
        let special = [page()?, page()?, page()?];
        for b in &special {
            b.bytes().fill(0);
        }
        let (mut start, mut size, mut base, mut directory) = (arena.address, ARENA, 0, None);
        if scattered {
            // 0: no copy. Behind the pages: zeros, discarded stores, faults.
            let dir = g.buffer((PAGES as u64 + 3) * 8, M::HOST_VISIBLE | M::HOST_COHERENT | M::DEVICE_LOCAL)?;
            // SAFETY: the whole mapping, 8-byte aligned.
            let entries = unsafe { std::slice::from_raw_parts_mut(dir.ptr.cast::<u64>(), PAGES + 3) };
            entries.fill(0);
            for (e, b) in entries[PAGES..].iter_mut().zip(&special) {
                *e = b.address;
            }
            for page in 0..(ARENA >> 16) - 1 {
                entries[(HIGH >> 16) as usize + page as usize] = arena.address + scatter(page) * 0x1_0000;
            }
            globals.bytes()[40..48].copy_from_slice(&dir.address.to_le_bytes());
            (start, size, base, directory) = (0, 1 << 37, HIGH, Some(dir));
        }
        arena.bytes().fill(0);
        globals.bytes()[..8].copy_from_slice(&start.to_le_bytes());
        globals.bytes()[8..16].copy_from_slice(&size.to_le_bytes());
        let mut bindings = vec![(0, T::UNIFORM_BUFFER, 1)];
        bindings.extend(SAMPLED.map(|b| (b, T::SAMPLED_IMAGE, 8)));
        bindings.extend(STORAGE.map(|b| (b, T::STORAGE_IMAGE, 8)));
        let b: Vec<_> = bindings
            .iter()
            .map(|&(n, ty, count)| vk::DescriptorSetLayoutBinding::default().binding(n).descriptor_type(ty).descriptor_count(count).stage_flags(Stage::ALL))
            .collect();
        let flags = vec![vk::DescriptorBindingFlags::PARTIALLY_BOUND; b.len()];
        let mut fi = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&flags);
        // SAFETY: descriptions outlive the calls. The probe exits on error.
        unsafe {
            let set_layout = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&b).push_next(&mut fi), None)?;
            let push = [vk::PushConstantRange::default().size(256).stage_flags(Stage::ALL)];
            let sets = [set_layout];
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push), None)?;
            let sizes = [T::UNIFORM_BUFFER, T::SAMPLED_IMAGE, T::STORAGE_IMAGE].map(|ty| vk::DescriptorPoolSize { ty, descriptor_count: 24 });
            let pool = d.create_descriptor_pool(&vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes), None)?;
            let set = d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(pool).set_layouts(&sets))?[0];
            let info = [vk::DescriptorBufferInfo::default().buffer(globals.buf).range(64)];
            d.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(set).descriptor_type(T::UNIFORM_BUFFER).buffer_info(&info)], &[]);
            Ok(Rig { g, arena, _globals: globals, _directory: directory, special, base, set_layout, layout, pool, set })
        }
    }
    /// The word of the block that shows at offset `at`.
    fn word(&self, at: u32) -> &mut u32 {
        let page = u64::from(at >> 16);
        let page = if self.base != 0 { scatter(page) } else { page };
        &mut self.arena.words()[(page << 14) as usize + (at as usize & 0xffff) / 4]
    }
    fn put(&self, at: u32, words: &[u32]) {
        for (i, &w) in words.iter().enumerate() {
            *self.word(at + 4 * i as u32) = w;
        }
    }
    fn title(&self, at: u32) -> [u32; 2] {
        let a = self.base + u64::from(at);
        [a as u32, (a >> 32) as u32]
    }
    fn image(&self, binding: u32, ty: T, slot: u32, view: vk::ImageView) {
        let info = [vk::DescriptorImageInfo::default().image_view(view).image_layout(L::GENERAL)];
        let w = vk::WriteDescriptorSet::default().dst_set(self.set).dst_binding(binding).dst_array_element(slot).descriptor_type(ty).image_info(&info);
        // SAFETY: no work is pending.
        unsafe { self.g.d.update_descriptor_sets(&[w], &[]) }
    }
    fn module(&self, name: &str) -> Result<vk::ShaderModule> {
        let kind = if self.base != 0 { "dir" } else { "run" };
        let path = format!("../translator-study/target/fixtures/{kind}-{name}.spv");
        let bytes = std::fs::read(&path).with_context(|| format!("{path}: run ../translator-study/run.ps1 first"))?;
        self.g.module(&bytes)
    }
    fn compute(&self, name: &str, wave: u32, user: &[u32], groups: u32, full: bool) -> Result<()> {
        let d = &self.g.d;
        let module = self.module(name)?;
        let mut size = vk::PipelineShaderStageRequiredSubgroupSizeCreateInfo::default().required_subgroup_size(wave);
        // `full`: only valid where the group's X is a multiple of the wave,
        // so not for the 8x8 groups most image programs use.
        let stage = vk::PipelineShaderStageCreateInfo::default()
            .stage(Stage::COMPUTE)
            .module(module)
            .name(c"main")
            .flags(if full { vk::PipelineShaderStageCreateFlags::REQUIRE_FULL_SUBGROUPS } else { Default::default() })
            .push_next(&mut size);
        // SAFETY: as in `new`; `run` waits for the GPU.
        unsafe {
            let pipe = d
                .create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(self.layout)], None)
                .map_err(|(_, e)| e)?[0];
            self.g.run(|cmd| {
                self.bind(cmd, vk::PipelineBindPoint::COMPUTE, user);
                d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
                d.cmd_dispatch(cmd, groups, 1, 1);
            })?;
            d.destroy_pipeline(pipe, None);
            d.destroy_shader_module(module, None);
        }
        Ok(())
    }
    fn bind(&self, cmd: vk::CommandBuffer, at: vk::PipelineBindPoint, user: &[u32]) {
        let mut push = [0u8; 256];
        for (b, w) in push.chunks_exact_mut(4).zip(user) {
            b.copy_from_slice(&w.to_le_bytes());
        }
        // SAFETY: recording.
        unsafe {
            self.g.d.cmd_bind_descriptor_sets(cmd, at, self.layout, 0, &[self.set], &[]);
            self.g.d.cmd_push_constants(cmd, self.layout, Stage::ALL, 0, &push);
        }
    }
    fn calc(&self, wave: u32) -> Result<()> {
        const GROUPS: u32 = 9;
        const RECORDS: u32 = 300; // fewer than the invocations: the rest must load 0
        const MUL: u32 = 1664525;
        const ADD: u32 = 1013904223;
        let input: Vec<u32> = (0..1024u32).map(|i| i.wrapping_mul(0x9e37_79b9) ^ wave).collect();
        self.put(INPUT, &input);
        self.put(CONSTANTS, &[0xbad, 0xbad, 0xbad, 0xbad, MUL]);
        let n = GROUPS * wave;
        self.put(OUTPUT - 4, &vec![0xcccc_cccc; n as usize * 4 + 2]);
        // V#: address, stride 4, records, identity swizzle, 32_UINT.
        let [low, high] = self.title(INPUT);
        let vsharp = [low, high | 4 << 16, RECORDS, 0o7654 | 20 << 12 | 1 << 24];
        let mut user = [self.title(CONSTANTS), self.title(OUTPUT)].concat();
        user.extend(vsharp);
        self.put(INPUT + 4, &[ADD]); // read by s_buffer_load through the same V#
        self.compute(&format!("calc-{wave}"), wave, &user, GROUPS, true)?;
        let out: Vec<u32> = (0..n * 4 + 2).map(|i| *self.word(OUTPUT - 4 + 4 * i)).collect();
        for i in 0..n {
            let loaded = match i {
                1 => ADD,
                i if i < RECORDS => input[i as usize],
                _ => 0,
            };
            let want = [loaded.wrapping_mul(MUL).wrapping_add(ADD) ^ i, i % wave, i / wave * wave, MUL];
            let got = &out[1 + 4 * i as usize..][..4];
            ensure!(got == want, "calc wave{wave} invocation {i}: got {got:x?}, expected {want:x?}");
        }
        ensure!(out[0] == 0xcccc_cccc && out[out.len() - 1] == 0xcccc_cccc, "calc wave{wave}: guard overwritten");
        println!("calc wave{wave}: {n} invocations; constants by pointer and V#, bounded buffer load, lane numbers, first lane, stores exact");
        Ok(())
    }
    /// Page numbers noted as faults since the last call.
    fn faults(&self) -> Vec<u32> {
        let w = self.special[2].words();
        let mut pages: Vec<u32> = w[1..4096].iter().copied().filter(|&p| p != 0).collect();
        pages.sort_unstable();
        w.fill(0);
        pages
    }
    /// Loads, stores and atomics on a page without a copy.
    fn holes(&self, wave: u32) -> Result<()> {
        let hole = HIGH + ARENA + 0x5_0000;
        self.put(OUTPUT, &vec![0xcccc_cccc; wave as usize * 4 + 1]);
        self.put(CONSTANTS, &[1000]);
        let user = [[hole as u32, (hole >> 32) as u32], self.title(OUTPUT), self.title(CONSTANTS)].concat();
        self.compute(&format!("holes-{wave}"), wave, &user, 1, true)?;
        let mut before = Vec::new();
        for i in 0..wave {
            let got = [0, 1, 2, 3].map(|k| *self.word(OUTPUT + 16 * i + 4 * k));
            ensure!(got[0] == 0 && got[1] == 0 && got[3] == 64 | i, "holes wave{wave} lane {i}: {got:x?}");
            before.push(got[2]);
        }
        let added: u32 = (0..wave).map(|i| 64 | i).sum();
        ensure!(*self.word(CONSTANTS) == 1000 + added, "the counter that has a copy is wrong");
        before.sort_unstable();
        before.dedup();
        ensure!(before.len() == wave as usize && before[0] == 1000, "the counter's old values repeat");
        ensure!(self.special[0].bytes().iter().all(|&b| b == 0), "a store dirtied the page of zeros");
        ensure!(self.special[1].bytes().iter().any(|&b| b != 0), "no store reached the discard page: the test proves nothing");
        let faults = self.faults();
        ensure!(faults == [(hole >> 16) as u32], "faults {faults:x?}, expected {:x}", hole >> 16);
        println!("holes wave{wave}: loads and atomics give 0, stores discarded, zeros clean, one fault noted, counter exact");
        Ok(())
    }
    fn fill(&self, cmd: vk::CommandBuffer, i: &Img<'_>, c: [f32; 4]) {
        self.g.layout(cmd, i.image, L::UNDEFINED, L::GENERAL);
        // SAFETY: recording.
        unsafe { self.g.d.cmd_clear_color_image(cmd, i.image, L::GENERAL, &vk::ClearColorValue { float32: c }, &[crate::gpu::RANGE]) }
        self.g.barrier(cmd);
    }
    fn copy(&self, cmd: vk::CommandBuffer, i: &Img<'_>, buf: &Buf<'_>, layout: L, down: bool) {
        let r = [vk::BufferImageCopy::default().image_subresource(LAYERS).image_extent(i.extent.into())];
        // SAFETY: recording; the buffer holds the image.
        unsafe {
            if down {
                self.g.d.cmd_copy_image_to_buffer(cmd, i.image, layout, buf.buf, &r);
            } else {
                self.g.d.cmd_copy_buffer_to_image(cmd, buf.buf, i.image, layout, &r);
            }
        }
        self.g.barrier(cmd);
    }
    fn images(&self, wave: u32) -> Result<()> {
        let extent = vk::Extent2D { width: 8, height: 8 };
        let make = || self.g.image(FLOATS, extent, U::SAMPLED | U::STORAGE | U::TRANSFER_SRC | U::TRANSFER_DST);
        let (source, decoy, result) = (make()?, make()?, make()?);
        let host = self.g.buffer(8 * 8 * 16, M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED)?;
        let texel = |i: usize| (i * 7 % 256) as f32 * 0.25 - 9.5;
        for (i, w) in host.words().iter_mut().enumerate() {
            *w = texel(i).to_bits();
        }
        self.g.run(|cmd| {
            for i in [&source, &decoy, &result] {
                self.fill(cmd, i, [77.0; 4]);
            }
            self.copy(cmd, &source, &host, L::GENERAL, false);
        })?;
        for slot in 0..8 {
            self.image(SAMPLED[0], T::SAMPLED_IMAGE, slot, if slot == 5 { source.view } else { decoy.view });
            self.image(STORAGE[0], T::STORAGE_IMAGE, slot, if slot == 3 { result.view } else { decoy.view });
        }
        // Handles of the indexed contract: magic, 2D (1), float; bit 6: storage.
        let handle = |uav: u32, slot: u32| [0x4e56_0000 | uav << 6 | 1, slot, 0, 0, 0, 0, 0, 0];
        self.put(TABLE, &[[0; 8], handle(0, 5), handle(1, 3)].concat());
        self.compute(&format!("image-{wave}"), wave, &self.title(TABLE), 1, false)?;
        self.g.run(|cmd| self.copy(cmd, &result, &host, L::GENERAL, true))?;
        for (i, &w) in host.words().iter().enumerate() {
            let want = texel(i) + if i % 4 == 0 { 1.0 } else { 0.0 };
            ensure!(f32::from_bits(w) == want, "image wave{wave} component {i}: got {}, expected {want}", f32::from_bits(w));
        }
        println!("image wave{wave}: descriptors read from title memory, sampled slot 5 to storage slot 3, 64 texels exact");
        Ok(())
    }
    fn draw(&self, wave: u32) -> Result<()> {
        let extent = vk::Extent2D { width: SIDE, height: SIDE };
        let w = [1.0f32, 2.0, 4.0];
        let ndc = [[-1.0f32, -1.0], [3.0, -1.0], [-1.0, 3.0]];
        let colour = [[1.0f32, 0.0, 0.25, 1.0], [0.0, 2.0, 0.5, 0.5], [-1.0, 0.0, 0.75, 0.25]];
        let vertices: Vec<u32> = (0..3)
            .flat_map(|i| [ndc[i][0] * w[i], ndc[i][1] * w[i], 0.5 * w[i], w[i]].into_iter().chain(colour[i]))
            .map(f32::to_bits)
            .collect();
        self.put(VERTICES, &vertices);
        let target = self.g.image(FLOATS, extent, U::COLOR_ATTACHMENT | U::TRANSFER_SRC)?;
        let host = self.g.buffer(u64::from(SIDE * SIDE * 16), M::HOST_VISIBLE | M::HOST_COHERENT | M::HOST_CACHED)?;
        let (vs, ps) = (self.module(&format!("vert-{wave}"))?, self.module(&format!("frag-{wave}"))?);
        let mut size = vk::PipelineShaderStageRequiredSubgroupSizeCreateInfo::default().required_subgroup_size(wave);
        let stage = |s, m| vk::PipelineShaderStageCreateInfo::default().stage(s).module(m).name(c"main");
        // The card takes no required size for vertex stages.
        let stages = [stage(Stage::VERTEX, vs), stage(Stage::FRAGMENT, ps).push_next(&mut size)];
        let pipe = self.g.raster(&stages, self.layout, FLOATS)?;
        self.g.run(|cmd| {
            self.g.layout(cmd, target.image, L::UNDEFINED, L::COLOR_ATTACHMENT_OPTIMAL);
            self.bind(cmd, vk::PipelineBindPoint::GRAPHICS, &self.title(VERTICES));
            self.g.draw(cmd, target.view, extent, [77.0; 4], pipe);
            self.g.layout(cmd, target.image, L::COLOR_ATTACHMENT_OPTIMAL, L::TRANSFER_SRC_OPTIMAL);
            self.copy(cmd, &target, &host, L::TRANSFER_SRC_OPTIMAL, true);
        })?;
        // SAFETY: idle.
        unsafe {
            self.g.d.destroy_pipeline(pipe, None);
            self.g.d.destroy_shader_module(vs, None);
            self.g.d.destroy_shader_module(ps, None);
        }
        const TOLERANCE: f32 = 1e-3; // fixed before the first run
        let mut worst = 0f32;
        for (p, got) in host.words().chunks_exact(4).enumerate() {
            let at = [p as u32 % SIDE, p as u32 / SIDE].map(|c| (c as f32 + 0.5) / SIDE as f32 * 2.0 - 1.0);
            let (b, c) = ((at[0] + 1.0) / 4.0, (at[1] + 1.0) / 4.0);
            let share = [(1.0 - b - c) / w[0], b / w[1], c / w[2]];
            let sum: f32 = share.iter().sum();
            for k in 0..4 {
                let want = (0..3).map(|v| share[v] * colour[v][k]).sum::<f32>() / sum;
                let off = (f32::from_bits(got[k]) - want).abs();
                ensure!(off <= TOLERANCE, "draw wave{wave} pixel {p} channel {k}: got {}, expected {want}", f32::from_bits(got[k]));
                worst = worst.max(off);
            }
        }
        println!("draw wave{wave}: vertices from title memory, perspective interpolation, {} pixels, largest difference {worst:.1e} (limit {TOLERANCE:.0e})", SIDE * SIDE);
        Ok(())
    }
}
impl Drop for Rig<'_> {
    fn drop(&mut self) {
        // SAFETY: idle after every test.
        unsafe {
            let _ = self.g.d.device_wait_idle();
            self.g.d.destroy_descriptor_pool(self.pool, None);
            self.g.d.destroy_pipeline_layout(self.layout, None);
            self.g.d.destroy_descriptor_set_layout(self.set_layout, None);
        }
    }
}

pub fn test(g: &Gpu) -> Result<()> {
    let mut size = vk::PhysicalDeviceSubgroupSizeControlProperties::default();
    let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut size);
    // SAFETY: a live device.
    unsafe { g.inst.get_physical_device_properties2(g.phys, &mut props) };
    println!("Subgroups {}..{}, required size in {:?}", size.min_subgroup_size, size.max_subgroup_size, size.required_subgroup_size_stages);
    for scattered in [false, true] {
        println!("{}", if scattered { "Scattered pages through a directory:" } else { "One block:" });
        let rig = Rig::new(g, scattered)?;
        for wave in [32, 64] {
            rig.calc(wave)?;
            rig.images(wave)?;
            rig.draw(wave)?;
            if scattered {
                let faults = rig.faults();
                ensure!(faults.is_empty(), "faults on pages that have copies: {faults:x?}");
                rig.holes(wave)?;
            }
        }
    }
    Ok(())
}
