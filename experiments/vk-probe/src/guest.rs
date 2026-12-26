//! VK-02 memory: title addresses resolved by the shader, against a CPU model.
//! A page directory gives a copy and an offset; a page without a copy reads
//! 0, drops the store and is noted as a fault, as in larp-gpu/src/memory.rs.
use crate::gpu::{Buf, Gpu};
use anyhow::{Context, Result, ensure};
use ash::vk;
use std::{collections::HashMap, time::Instant};
use vk::{MemoryPropertyFlags as M, ShaderStageFlags as Stage};

const PAGE: u64 = 1 << 16;
const PAGES: u64 = 1 << 21;
const FAULTS: usize = 4096;
const OPS: usize = 32768;
const SLOTS: u32 = 16;
const HOST: M = M::from_raw(M::HOST_VISIBLE.as_raw() | M::HOST_COHERENT.as_raw());
const CACHED: M = M::from_raw(HOST.as_raw() | M::HOST_CACHED.as_raw());
const DIRECT: M = M::from_raw(HOST.as_raw() | M::DEVICE_LOCAL.as_raw());

const SIZES: [usize; 3] = [4 << 20, 1 << 20, 256 << 10];
/// Copies 1 and 2 back to back, a hole, copy 3.
const LINEAR: u64 = 0x10_0000_0000;
const HOLE: u64 = LINEAR + (5 << 20);
const THIRD: u64 = HOLE + PAGE;
/// Copy 1 again, its pages in reverse order.
const REVERSED: u64 = 0x18_0000_0000;
/// Copy 2 again.
const SECOND: u64 = 0x1c_0001_0000;

#[repr(C)]
#[derive(Clone, Copy, Default, Debug)]
struct Op {
    a: u64,
    b: u64,
    value: u32,
    kind: u32,
    pad: [u32; 2],
}
const LOAD: u32 = 0;
const S8: u32 = 1;
const S16: u32 = 2;
const S32: u32 = 3;
const ALIASED: u32 = 4;
const ADD: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Entry {
    copy: u32,
    offset: u32,
    address: u64,
}

fn as_bytes<T: Copy>(v: &[T]) -> &[u8] {
    // SAFETY: `Op`, `Entry` and `u32` have no padding.
    unsafe { std::slice::from_raw_parts(v.as_ptr().cast(), std::mem::size_of_val(v)) }
}

struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
    fn below(&mut self, n: u64) -> u64 {
        u64::from(self.next()) % n
    }
    fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i as u64 + 1) as usize);
        }
    }
}

/// What the shader must do, one operation after the other.
#[derive(Clone)]
struct Model {
    pages: HashMap<u64, (usize, usize)>,
    copies: Vec<Vec<u8>>,
    faults: Vec<u32>,
}
impl Model {
    fn new(seed: u64) -> Model {
        let mut rng = Rng(seed | 1);
        let copies = SIZES.iter().map(|&n| (0..n / 4).flat_map(|_| rng.next().to_le_bytes()).collect()).collect();
        let mut pages = HashMap::new();
        let mut map = |base: u64, copy: usize, reversed: bool| {
            let n = SIZES[copy] / PAGE as usize;
            for i in 0..n {
                let from = if reversed { n - 1 - i } else { i };
                pages.insert(base / PAGE + i as u64, (copy, from * PAGE as usize));
            }
        };
        map(LINEAR, 0, false);
        map(LINEAR + SIZES[0] as u64, 1, false);
        map(THIRD, 2, false);
        map(REVERSED, 0, true);
        map(SECOND, 1, false);
        Model { pages, copies, faults: Vec::new() }
    }
    fn at(&mut self, a: u64) -> Option<(usize, usize)> {
        let page = (a / PAGE).min(PAGES - 1);
        match self.pages.get(&page) {
            Some(&(c, o)) => Some((c, o + (a % PAGE) as usize)),
            None => {
                self.faults.push(page as u32);
                None
            }
        }
    }
    fn word(&mut self, a: u64) -> u32 {
        self.at(a).map_or(0, |(c, o)| u32::from_le_bytes(self.copies[c][o..o + 4].try_into().unwrap()))
    }
    fn set(&mut self, a: u64, v: u32) {
        if let Some((c, o)) = self.at(a) {
            self.copies[c][o..o + 4].copy_from_slice(&v.to_le_bytes());
        }
    }
    fn byte(&mut self, a: u64, v: u32) {
        if let Some((c, o)) = self.at(a) {
            self.copies[c][o] = v as u8;
        }
    }
    fn run(&mut self, op: &Op) -> Option<u32> {
        match op.kind {
            LOAD => {
                let s = op.a & 3;
                let lo = self.word(op.a - s);
                Some(if s == 0 { lo } else { lo >> (8 * s) | self.word(op.a - s + 4) << (32 - 8 * s) })
            }
            S32 if op.a & 3 == 0 => {
                self.set(op.a, op.value);
                None
            }
            S8 | S16 | S32 => {
                for k in 0..[1, 2, 4][op.kind as usize - 1] {
                    self.byte(op.a + k, op.value >> (8 * k));
                }
                None
            }
            ALIASED => {
                self.set(op.a, op.value);
                Some(self.word(op.b))
            }
            _ => {
                if let Some((c, o)) = self.at(op.a) {
                    let w = &mut self.copies[c][o..o + 4];
                    let v = u32::from_le_bytes((&*w).try_into().unwrap()).wrapping_add(op.value);
                    w.copy_from_slice(&v.to_le_bytes());
                }
                None
            }
        }
    }
}

/// Dense, disjoint stores of 1, 2 and 4 bytes over `len` bytes of copy 1:
/// neighbours share words, invocations race, titles addresses vary.
fn partial_stores(rng: &mut Rng, from: u64, len: u64) -> Vec<Op> {
    let mut ops = Vec::new();
    let mut at = from;
    while at < from + len {
        let kind = [S8, S16, S32][rng.below(3) as usize];
        let n = [1, 2, 4][kind as usize - 1].min(from + len - at);
        let kind = [0, S8, S16, S16, S32][n as usize];
        let n = [1, 2, 4][kind as usize - 1];
        let inside = at % PAGE + n <= PAGE;
        let a = if inside && rng.below(2) == 0 { reversed(at) } else { LINEAR + at };
        ops.push(Op { a, value: rng.next(), kind, ..Op::default() });
        at += n;
    }
    rng.shuffle(&mut ops);
    ops
}
fn reversed(offset: u64) -> u64 {
    REVERSED + (SIZES[0] as u64 / PAGE - 1 - offset / PAGE) * PAGE + offset % PAGE
}

fn cases(rng: &mut Rng) -> Vec<(&'static str, Vec<Op>)> {
    let mut loads: Vec<Op> = (0..4097)
        .map(|_| {
            let a = match rng.below(12) {
                0 => HOLE + rng.below(PAGE),
                1 => PAGES * PAGE - PAGE + rng.below(1 << 34),
                2 => REVERSED + rng.below(SIZES[0] as u64 - 8),
                3 => SECOND + rng.below(SIZES[1] as u64 - 8),
                4 => THIRD + rng.below(SIZES[2] as u64 - 8),
                // Around page ends.
                5 => LINEAR + (1 + rng.below(78)) * PAGE - 4 + rng.below(8),
                _ => LINEAR + rng.below(5 << 20),
            };
            Op { a, kind: LOAD, ..Op::default() }
        })
        .collect();
    loads.push(Op { a: LINEAR + SIZES[0] as u64 - 3, ..Op::default() }); // copy 1 into copy 2
    loads.push(Op { a: HOLE - 2, ..Op::default() }); // copy 2 into the hole
    let seam = |a, kind, value| Op { a, kind, value, ..Op::default() };
    let mut seams = vec![
        seam(LINEAR + SIZES[0] as u64 - 2, S32, 0x1122_3344),
        seam(HOLE - 1, S16, 0x5566),
        seam(THIRD - 3, S32, 0x7788_99aa),
        seam(u64::MAX >> 8, S8, 0xff),
    ];
    seams.extend((0..60).map(|i| seam(HOLE + 4 * i, S32, i as u32)));
    let mut words: Vec<u64> = (0..4096).map(|i| (9 * PAGE) + 4 * i * 5).collect();
    rng.shuffle(&mut words);
    let aliased = words
        .iter()
        .map(|&w| Op { a: LINEAR + w, b: reversed(w), value: rng.next(), kind: ALIASED, ..Op::default() })
        .collect();
    let counter = 20 * PAGE + 64;
    let adds = (0..4097u32)
        .map(|i| Op {
            a: if i % 2 == 0 { LINEAR + counter } else { reversed(counter) },
            value: i,
            kind: ADD,
            ..Op::default()
        })
        .collect();
    vec![
        ("loads: aliases, seams, holes", loads.clone()),
        ("concurrent 1/2/4-byte stores", partial_stores(rng, 5 * PAGE - 101, 50_003)),
        ("stores across copies and into holes", seams),
        ("store, read through the alias", aliased),
        ("atomic add through two aliases", adds),
        ("loads after stores", loads),
    ]
}

struct Kernel<'a> {
    g: &'a Gpu,
    sets: [vk::DescriptorSetLayout; 2],
    layout: vk::PipelineLayout,
    pool: vk::DescriptorPool,
}
impl<'a> Kernel<'a> {
    fn new(g: &'a Gpu) -> Result<Self> {
        let d = &g.d;
        let ty = vk::DescriptorType::STORAGE_BUFFER;
        let bind = |n, count| {
            vk::DescriptorSetLayoutBinding::default().binding(n).descriptor_type(ty).descriptor_count(count).stage_flags(Stage::COMPUTE)
        };
        // SAFETY: descriptions outlive the calls. The probe exits on error.
        unsafe {
            let plain = [bind(0, 1), bind(1, 1), bind(2, 1), bind(3, 1)];
            let frame = d.create_descriptor_set_layout(&vk::DescriptorSetLayoutCreateInfo::default().bindings(&plain), None)?;
            use vk::DescriptorBindingFlags as F;
            let flags = [F::PARTIALLY_BOUND | F::UPDATE_AFTER_BIND | F::UPDATE_UNUSED_WHILE_PENDING];
            let mut fi = vk::DescriptorSetLayoutBindingFlagsCreateInfo::default().binding_flags(&flags);
            let table = [bind(0, SLOTS)];
            let copies = d.create_descriptor_set_layout(
                &vk::DescriptorSetLayoutCreateInfo::default()
                    .bindings(&table)
                    .flags(vk::DescriptorSetLayoutCreateFlags::UPDATE_AFTER_BIND_POOL)
                    .push_next(&mut fi),
                None,
            )?;
            let sets = [frame, copies];
            let push = [vk::PushConstantRange::default().size(4).stage_flags(Stage::COMPUTE)];
            let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().set_layouts(&sets).push_constant_ranges(&push), None)?;
            let sizes = [vk::DescriptorPoolSize { ty, descriptor_count: 256 }];
            let pool = d.create_descriptor_pool(
                &vk::DescriptorPoolCreateInfo::default().max_sets(16).pool_sizes(&sizes).flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND),
                None,
            )?;
            Ok(Kernel { g, sets, layout, pool })
        }
    }
    fn pipeline(&self, mode: u32, store: u32) -> Result<vk::Pipeline> {
        let module = self.g.module(include_bytes!("../guest.spv"))?;
        let data = [mode, store];
        let map = [0u32, 1].map(|i| vk::SpecializationMapEntry { constant_id: i, offset: i * 4, size: 4 });
        let spec = vk::SpecializationInfo::default().map_entries(&map).data(as_bytes(&data));
        let stage = vk::PipelineShaderStageCreateInfo::default().stage(Stage::COMPUTE).module(module).name(c"main").specialization_info(&spec);
        // SAFETY: as above.
        unsafe {
            let p = self
                .g
                .d
                .create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(self.layout)], None)
                .map_err(|(_, e)| e)?[0];
            self.g.d.destroy_shader_module(module, None);
            Ok(p)
        }
    }
    fn set(&self, which: usize) -> Result<vk::DescriptorSet> {
        // SAFETY: the pool has room.
        Ok(unsafe {
            self.g.d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(self.pool).set_layouts(&self.sets[which..=which]))?[0]
        })
    }
    fn write(&self, set: vk::DescriptorSet, binding: u32, element: u32, buf: vk::Buffer) {
        let info = [vk::DescriptorBufferInfo::default().buffer(buf).range(vk::WHOLE_SIZE)];
        let w = vk::WriteDescriptorSet::default()
            .dst_set(set)
            .dst_binding(binding)
            .dst_array_element(element)
            .descriptor_type(vk::DescriptorType::STORAGE_BUFFER)
            .buffer_info(&info);
        // SAFETY: the element is unused by pending work.
        unsafe { self.g.d.update_descriptor_sets(&[w], &[]) }
    }
    fn dispatch(&self, cmd: vk::CommandBuffer, pipe: vk::Pipeline, sets: [vk::DescriptorSet; 2], n: usize) {
        // SAFETY: a recording command buffer, live objects.
        unsafe {
            let d = &self.g.d;
            d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
            d.cmd_bind_descriptor_sets(cmd, vk::PipelineBindPoint::COMPUTE, self.layout, 0, &sets, &[]);
            d.cmd_push_constants(cmd, self.layout, Stage::COMPUTE, 0, &(n as u32).to_ne_bytes());
            d.cmd_dispatch(cmd, (n as u32).div_ceil(64), 1, 1);
        }
    }
}
impl Drop for Kernel<'_> {
    fn drop(&mut self) {
        // SAFETY: the GPU is idle after every test.
        unsafe {
            let _ = self.g.d.device_wait_idle();
            self.g.d.destroy_descriptor_pool(self.pool, None);
            self.g.d.destroy_pipeline_layout(self.layout, None);
            for s in self.sets {
                self.g.d.destroy_descriptor_set_layout(s, None);
            }
        }
    }
}

/// What one dispatch reads and leaves for the CPU.
struct Frame<'a> {
    ops: Buf<'a>,
    results: Buf<'a>,
    faults: Buf<'a>,
    set: vk::DescriptorSet,
}
impl<'a> Frame<'a> {
    fn new(g: &'a Gpu, k: &Kernel<'a>, directory: &Buf<'_>) -> Result<Self> {
        let f = Frame {
            ops: g.buffer((OPS * 32) as u64, HOST)?,
            results: g.buffer((OPS * 4) as u64, CACHED)?,
            faults: g.buffer((FAULTS * 4 + 4) as u64, CACHED)?,
            set: k.set(0)?,
        };
        for (i, b) in [directory, &f.ops, &f.results, &f.faults].into_iter().enumerate() {
            k.write(f.set, i as u32, 0, b.buf);
        }
        Ok(f)
    }
    fn load(&self, ops: &[Op]) {
        assert!(ops.len() <= OPS);
        let b = as_bytes(ops);
        self.ops.bytes()[..b.len()].copy_from_slice(b);
        self.results.words().fill(0xcccc_cccc);
        self.faults.words().fill(0);
    }
    /// Results and faults against the model's.
    fn check(&self, ops: &[Op], model: &mut Model) -> Result<usize> {
        model.faults.clear();
        for (i, op) in ops.iter().enumerate() {
            let want = model.run(op).unwrap_or(0xcccc_cccc);
            let got = self.results.words()[i];
            ensure!(got == want, "operation {i} {op:x?}: got {got:#x}, expected {want:#x}");
        }
        ensure!(self.results.words()[ops.len()..].iter().all(|&w| w == 0xcccc_cccc), "results guard overwritten");
        let count = self.faults.words()[0] as usize;
        ensure!(count == model.faults.len() && count <= FAULTS, "faults: got {count}, expected {}", model.faults.len());
        let mut got = self.faults.words()[1..=count].to_vec();
        got.sort_unstable();
        model.faults.sort_unstable();
        ensure!(got == model.faults, "fault pages differ");
        Ok(count)
    }
}

fn lost(got: &[u8], want: &[u8]) -> usize {
    got.iter().zip(want).filter(|(a, b)| a != b).count()
}

/// The title's memory on the card, the directory and the copies' set.
struct World<'a> {
    g: &'a Gpu,
    copies: Vec<Buf<'a>>,
    back: Vec<Buf<'a>>,
}
impl<'a> World<'a> {
    fn new(g: &'a Gpu) -> Result<Self> {
        let make = |flags| SIZES.iter().map(|&n| g.buffer(n as u64, flags)).collect::<Result<Vec<_>>>();
        Ok(World { g, copies: make(M::DEVICE_LOCAL)?, back: make(CACHED)? })
    }
    fn copy(&self, up: bool) -> Result<()> {
        self.g.run(|cmd| {
            for (c, b) in self.copies.iter().zip(&self.back) {
                let (from, to) = if up { (b, c) } else { (c, b) };
                // SAFETY: recording, equal sizes.
                unsafe { self.g.d.cmd_copy_buffer(cmd, from.buf, to.buf, &[vk::BufferCopy::default().size(c.size)]) }
            }
        })
    }
    fn upload(&self, m: &Model) -> Result<()> {
        for (b, v) in self.back.iter().zip(&m.copies) {
            b.bytes().copy_from_slice(v);
        }
        self.copy(true)
    }
    fn check(&self, m: &Model) -> Result<()> {
        self.copy(false)?;
        for (i, (b, v)) in self.back.iter().zip(&m.copies).enumerate() {
            let n = lost(b.bytes(), v);
            ensure!(n == 0, "copy {}: {n} bytes differ", i + 1);
        }
        Ok(())
    }
}

fn directory<'a>(g: &'a Gpu) -> Result<Buf<'a>> {
    let b = g.buffer(PAGES * 16, DIRECT)?;
    // SAFETY: the whole mapping.
    unsafe { std::ptr::write_bytes(b.ptr, 0, b.size as usize) };
    Ok(b)
}
fn put(directory: &Buf<'_>, page: u64, e: Entry) {
    // SAFETY: inside the mapping; no GPU work is pending.
    unsafe { directory.ptr.cast::<Entry>().add(page as usize).write(e) };
}

pub fn test(g: &Gpu) -> Result<()> {
    let k = Kernel::new(g)?;
    let dir = directory(g)?;
    let world = World::new(g)?;
    let table = k.set(1)?;
    for (i, c) in world.copies.iter().enumerate() {
        k.write(table, 0, i as u32 + 1, c.buf);
    }
    let frame = Frame::new(g, &k, &dir)?;
    let base = Model::new(1);
    for (&page, &(c, o)) in &base.pages {
        put(&dir, page, Entry { copy: c as u32 + 1, offset: o as u32, address: world.copies[c].address + o as u64 });
    }
    let go = |pipe, ops: &[Op]| -> Result<()> {
        frame.load(ops);
        g.run(|cmd| k.dispatch(cmd, pipe, [frame.set, table], ops.len()))
    };
    let (mut total, mut stores) = (0, 0);
    for (mode, mode_name) in [(0, "descriptor index"), (1, "device address")] {
        for (store, store_name) in [(0, "atomic and/or"), (1, "8-bit store")] {
            let pipe = k.pipeline(mode, store)?;
            for pass in 0..2u64 {
                let seed = 0x9e37_79b9_7f4a_7c15 ^ (pass * 4 + u64::from(mode * 2 + store));
                let mut model = Model::new(seed);
                world.upload(&model)?;
                for (name, ops) in cases(&mut Rng(seed)) {
                    let what = || format!("{mode_name}, {store_name}, pass {}: {name}", pass + 1);
                    go(pipe, &ops).with_context(what)?;
                    let faults = frame.check(&ops, &mut model).with_context(what)?;
                    world.check(&model).with_context(what)?;
                    total += ops.len();
                    stores += ops.iter().filter(|o| o.kind != LOAD).count();
                    if pass == 0 {
                        println!("{}: {} operations, {faults} faults OK", what(), ops.len());
                    }
                }
            }
            // SAFETY: idle.
            unsafe { g.d.destroy_pipeline(pipe, None) };
        }
        // Controls: the checks must see a wrong directory entry, and an
        // unsafe read-modify-write shows whether the stores really race.
        let pipe = k.pipeline(mode, 2)?;
        let mut model = Model::new(7);
        world.upload(&model)?;
        let ops = partial_stores(&mut Rng(7), 5 * PAGE - 101, 50_003);
        go(pipe, &ops)?;
        frame.check(&ops, &mut model)?;
        world.copy(false)?;
        let n = lost(world.back[0].bytes(), &model.copies[0]);
        println!("control, {mode_name}: unsafe read-modify-write loses {n} bytes of 50003");
        ensure!(n > 0, "the partial stores never raced: the test proves nothing");
        let page = LINEAR / PAGE + 3;
        // SAFETY: idle, inside the mapping.
        let kept = unsafe { *dir.ptr.cast::<Entry>().add(page as usize) };
        put(&dir, page, Entry { offset: kept.offset + 4, address: kept.address + 4, ..kept });
        let ops = [Op { a: LINEAR + 3 * PAGE, ..Op::default() }];
        go(pipe, &ops)?;
        ensure!(frame.check(&ops, &mut model).is_err(), "a wrong directory entry went unseen");
        put(&dir, page, kept);
        println!("control, {mode_name}: wrong directory entry detected");
        // SAFETY: idle.
        unsafe { g.d.destroy_pipeline(pipe, None) };
    }
    println!("Translation: {total} operations, {stores} stores, results, faults and all {} bytes of each state exact", SIZES.iter().sum::<usize>());
    for mode in 0..2 {
        reuse(g, &k, &dir, mode)?;
    }
    Ok(())
}

/// One block of memory passed from resource to resource while earlier work is
/// still queued: a new buffer over the same bytes every round, the directory
/// changed on the GPU's timeline, the old buffer destroyed when its round ends.
fn reuse(g: &Gpu, k: &Kernel<'_>, dir: &Buf<'_>, mode: u32) -> Result<()> {
    const ROUNDS: u64 = 48;
    const DEPTH: u64 = 3;
    const BLOCK: u64 = 8 * PAGE;
    const GUEST: u64 = 0x14_0000_0000;
    let d = &g.d;
    let block = g.buffer(BLOCK, M::DEVICE_LOCAL)?;
    let pipe = k.pipeline(mode, 0)?;
    let table = k.set(1)?;
    let frames = (0..=DEPTH).map(|_| Ok((Frame::new(g, k, dir)?, g.buffer(4 * PAGE, CACHED)?))).collect::<Result<Vec<_>>>()?;
    struct Round {
        buf: vk::Buffer,
        ops: Vec<Op>,
        model: Model,
    }
    let mut live: Vec<Option<Round>> = (0..=DEPTH).map(|_| None).collect();
    let mut deepest = 0;
    // SAFETY: a round's buffer, commands and host reads are touched again only
    // after the timeline passed its value.
    unsafe {
        let mut ti = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
        let timeline = d.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut ti), None)?;
        // Holds every group of DEPTH + 1 rounds until all are submitted, so
        // the rounds are sure to be queued together.
        let mut gi = vk::SemaphoreTypeCreateInfo::default().semaphore_type(vk::SemaphoreType::TIMELINE);
        let gate = d.create_semaphore(&vk::SemaphoreCreateInfo::default().push_next(&mut gi), None)?;
        let pool = d.create_command_pool(
            &vk::CommandPoolCreateInfo::default().queue_family_index(g.family).flags(vk::CommandPoolCreateFlags::RESET_COMMAND_BUFFER),
            None,
        )?;
        let cmds = d.allocate_command_buffers(&vk::CommandBufferAllocateInfo::default().command_pool(pool).command_buffer_count(DEPTH as u32 + 1))?;
        let finish = |live: &mut Vec<Option<Round>>, round: u64| -> Result<()> {
            let slot = (round % (DEPTH + 1)) as usize;
            let Some(mut r) = live[slot].take() else { return Ok(()) };
            if let Err(e) = d.wait_semaphores(&vk::SemaphoreWaitInfo::default().semaphores(&[timeline]).values(&[round + 1]), 10_000_000_000) {
                eprintln!("VK-02 timeline failure (10 s deadline): {e:?}");
                std::process::exit(2);
            }
            let (frame, back) = &frames[slot];
            frame.check(&r.ops, &mut r.model).with_context(|| format!("reuse round {round}"))?;
            let want = &r.model.copies[0];
            let n = lost(&back.bytes()[..want.len()], want);
            ensure!(n == 0, "reuse round {round}: {n} stale or wrong bytes");
            d.destroy_buffer(r.buf, None);
            Ok(())
        };
        let mut before: Option<(u64, u64)> = None; // title address and pages of the last round
        for round in 0..ROUNDS {
            let slot = (round % (DEPTH + 1)) as usize;
            if round > DEPTH {
                finish(&mut live, round - DEPTH - 1)?;
            }
            let done = d.get_semaphore_counter_value(timeline)?;
            deepest = deepest.max(round - done);
            let n = 1 + round % 4;
            let buf = d.create_buffer(
                &vk::BufferCreateInfo::default().size(n * PAGE).usage(
                    vk::BufferUsageFlags::STORAGE_BUFFER
                        | vk::BufferUsageFlags::TRANSFER_SRC
                        | vk::BufferUsageFlags::TRANSFER_DST
                        | vk::BufferUsageFlags::SHADER_DEVICE_ADDRESS,
                ),
                None,
            )?;
            let _ = d.get_buffer_memory_requirements(buf);
            d.bind_buffer_memory(buf, block.mem, (round % 3) * PAGE)?;
            let address = g.address(buf);
            let index = 1 + slot as u32;
            k.write(table, 0, index, buf);
            let guest = GUEST + (round % 2) * (16 << 20);

            let fill = 0x5a00_0000 | round as u32;
            let mut model = Model { pages: HashMap::new(), copies: vec![fill.to_le_bytes().repeat((n * PAGE / 4) as usize)], faults: vec![] };
            for p in 0..n {
                model.pages.insert(guest / PAGE + p, (0, (p * PAGE) as usize));
            }
            let mut rng = Rng(round * 977 + 13);
            let mut ops: Vec<Op> = (0..n * PAGE / 128)
                .map(|i| Op { a: guest + i * 128 + rng.below(125), value: rng.next(), kind: S32, ..Op::default() })
                .collect();
            if let Some((old, _)) = before {
                ops.extend((0..64).map(|i| Op { a: old + i * 4, kind: LOAD, ..Op::default() }));
            }
            let (frame, back) = &frames[slot];
            frame.load(&ops);

            let cmd = cmds[slot];
            d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default().flags(vk::CommandBufferUsageFlags::ONE_TIME_SUBMIT))?;
            g.barrier(cmd);
            d.cmd_fill_buffer(cmd, buf, 0, vk::WHOLE_SIZE, fill);
            if let Some((old, pages)) = before {
                d.cmd_fill_buffer(cmd, dir.buf, old / PAGE * 16, pages * 16, 0);
            }
            let entries: Vec<Entry> =
                (0..n).map(|p| Entry { copy: index, offset: (p * PAGE) as u32, address: address + p * PAGE }).collect();
            d.cmd_update_buffer(cmd, dir.buf, guest / PAGE * 16, as_bytes(&entries));
            g.barrier(cmd);
            k.dispatch(cmd, pipe, [frame.set, table], ops.len());
            g.barrier(cmd);
            d.cmd_copy_buffer(cmd, buf, back.buf, &[vk::BufferCopy::default().size(n * PAGE)]);
            g.barrier(cmd);
            d.end_command_buffer(cmd)?;
            let values = [round + 1];
            let group = [round / (DEPTH + 1) + 1];
            let mut tl = vk::TimelineSemaphoreSubmitInfo::default().signal_semaphore_values(&values).wait_semaphore_values(&group);
            d.queue_submit(
                g.queue,
                &[vk::SubmitInfo::default()
                    .command_buffers(&[cmd])
                    .wait_semaphores(&[gate])
                    .wait_dst_stage_mask(&[vk::PipelineStageFlags::ALL_COMMANDS])
                    .signal_semaphores(&[timeline])
                    .push_next(&mut tl)],
                vk::Fence::null(),
            )?;
            if round % (DEPTH + 1) == DEPTH {
                d.signal_semaphore(&vk::SemaphoreSignalInfo::default().semaphore(gate).value(group[0]))?;
            }
            live[slot] = Some(Round { buf, ops, model });
            before = Some((guest, n));
        }
        for round in ROUNDS - DEPTH - 1..ROUNDS {
            finish(&mut live, round)?;
        }
        if let Some((old, pages)) = before {
            for p in 0..pages {
                put(dir, old / PAGE + p, Entry::default());
            }
        }
        d.destroy_command_pool(pool, None);
        d.destroy_semaphore(timeline, None);
        d.destroy_semaphore(gate, None);
        d.destroy_pipeline(pipe, None);
    }
    ensure!(deepest == DEPTH, "the rounds never overlapped");
    println!(
        "Reuse, {}: {ROUNDS} buffers over one block, up to {deepest} rounds queued, no stale byte, old addresses fault",
        ["descriptor index", "device address"][mode as usize]
    );
    Ok(())
}

/// Median of the samples, in microseconds.
fn median(v: &mut [f64]) -> f64 {
    v.sort_by(f64::total_cmp);
    v[v.len() / 2]
}

pub fn bench(g: &Gpu) -> Result<()> {
    const N: usize = 15;
    let d = &g.d;
    // SAFETY: all work is waited for before its objects go.
    unsafe {
        let qp = d.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(vk::QueryType::TIMESTAMP).query_count(2), None)?;
        let push = [vk::PushConstantRange::default().size(20).stage_flags(Stage::COMPUTE)];
        let layout = d.create_pipeline_layout(&vk::PipelineLayoutCreateInfo::default().push_constant_ranges(&push), None)?;
        let module = g.module(include_bytes!("../sum.spv"))?;
        let stage = vk::PipelineShaderStageCreateInfo::default().stage(Stage::COMPUTE).module(module).name(c"main");
        let pipe = d
            .create_compute_pipelines(vk::PipelineCache::null(), &[vk::ComputePipelineCreateInfo::default().stage(stage).layout(layout)], None)
            .map_err(|(_, e)| e)?[0];
        let timed = |f: &dyn Fn(vk::CommandBuffer)| -> Result<f64> {
            g.run(|cmd| {
                d.cmd_reset_query_pool(cmd, qp, 0, 2);
                g.barrier(cmd);
                d.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, qp, 0);
                f(cmd);
                g.barrier(cmd);
                d.cmd_write_timestamp2(cmd, vk::PipelineStageFlags2::ALL_COMMANDS, qp, 1);
            })?;
            let mut t = [0u64; 2];
            d.get_query_pool_results(qp, 0, &mut t, vk::QueryResultFlags::TYPE_64 | vk::QueryResultFlags::WAIT)?;
            let mask = if g.tick.1 >= 64 { u64::MAX } else { (1 << g.tick.1) - 1 };
            Ok((t[1].wrapping_sub(t[0]) & mask) as f64 * g.tick.0 / 1e3)
        };
        println!("Median of {N}, microseconds. cpu: memcpy on one thread; gpu: timestamps.");
        for size in [64u64 << 10, 1 << 20, 16 << 20, 128 << 20] {
            let mut rng = Rng(size);
            let data: Vec<u32> = (0..size / 4).map(|_| rng.next()).collect();
            let want = data.iter().fold(0u32, |a, &b| a.wrapping_add(b));
            let mut out = vec![0u32; data.len()];
            let local = g.buffer(size, M::DEVICE_LOCAL)?;
            let direct = g.buffer(size, DIRECT)?;
            let staging = g.buffer(size, HOST)?;
            let cached = g.buffer(size, CACHED)?;
            let total = g.buffer(4, CACHED)?;
            let copy = |from: &Buf<'_>, to: &Buf<'_>| {
                let (a, b) = (from.buf, to.buf);
                timed(&|cmd| d.cmd_copy_buffer(cmd, a, b, &[vk::BufferCopy::default().size(size)]))
            };
            let cpu = |f: &mut dyn FnMut()| {
                let t = Instant::now();
                f();
                t.elapsed().as_secs_f64() * 1e6
            };
            let sum = |b: &Buf<'_>| -> Result<f64> {
                total.words()[0] = 0;
                let blocks = (size / 4096) as u32;
                let mut p = [0u8; 20];
                p[..8].copy_from_slice(&b.address.to_le_bytes());
                p[8..16].copy_from_slice(&total.address.to_le_bytes());
                p[16..].copy_from_slice(&blocks.to_le_bytes());
                let t = timed(&|cmd| {
                    d.cmd_bind_pipeline(cmd, vk::PipelineBindPoint::COMPUTE, pipe);
                    d.cmd_push_constants(cmd, layout, Stage::COMPUTE, 0, &p);
                    d.cmd_dispatch(cmd, blocks.div_ceil(64), 1, 1);
                })?;
                ensure!(total.words()[0] == want, "bench sum differs");
                Ok(t)
            };
            let mut s: [Vec<f64>; 9] = Default::default();
            for i in 0..=N {
                let row = [
                    cpu(&mut || staging.words().copy_from_slice(&data)),
                    copy(&staging, &local)?,
                    cpu(&mut || direct.words().copy_from_slice(&data)),
                    sum(&local)?,
                    sum(&direct)?,
                    sum(&staging)?,
                    copy(&local, &cached)?,
                    cpu(&mut || out.copy_from_slice(cached.words())),
                    // Uncached reads over the bus: up to 16 MiB.
                    if size <= 16 << 20 { cpu(&mut || out.copy_from_slice(direct.words())) } else { f64::NAN },
                ];
                ensure!(out == data, "bench read-back differs");
                if i > 0 {
                    s.iter_mut().zip(row).for_each(|(v, x)| v.push(x)); // first: warm-up
                }
            }
            let m = s.each_mut().map(|v| median(v));
            println!(
                "{:>6} KiB | write: staging cpu {:.0} + gpu copy {:.0}, direct cpu {:.0} | shader read: local {:.0}, direct {:.0}, PC memory {:.0} | read back: gpu copy {:.0} + cpu cached {:.0}, direct cpu {:.0}",
                size >> 10, m[0], m[1], m[2], m[3], m[4], m[5], m[6], m[7], m[8]
            );
        }
        d.destroy_pipeline(pipe, None);
        d.destroy_shader_module(module, None);
        d.destroy_pipeline_layout(layout, None);
        d.destroy_query_pool(qp, None);
    }
    Ok(())
}
