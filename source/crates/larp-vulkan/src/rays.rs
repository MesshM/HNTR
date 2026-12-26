//! Ray-tracing structures: build, update in place, compaction. And a check
//! of them ([`check`]) against triangles intersected one by one on the CPU.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result, ensure};
use ash::{khr::acceleration_structure, vk};
use vk::{AccelerationStructureTypeKHR as Kind, BuildAccelerationStructureFlagsKHR as Flags, BuildAccelerationStructureModeKHR as Mode};

use crate::{Access, Batch, Binding, Buffer, Device, Kernel, Place, Queue};

/// A structure and the buffer it lives in.
pub struct Structure {
    device: Arc<Device>,
    calls: acceleration_structure::Device,
    handle: vk::AccelerationStructureKHR,
    _memory: Arc<Buffer>,
    address: u64,
}

impl Structure {
    fn new(device: &Arc<Device>, kind: Kind, size: u64) -> Result<Arc<Structure>> {
        let calls = acceleration_structure::Device::new(&device.instance, &device.d);
        let memory = Buffer::new(device, size, Place::Card)?;
        // SAFETY: a live buffer of that size, at offset 0; owned from here on.
        unsafe {
            let info = vk::AccelerationStructureCreateInfoKHR::default().buffer(memory.buffer).size(size).ty(kind);
            let handle = calls.create_acceleration_structure(&info, None)?;
            let address = calls.get_acceleration_structure_device_address(
                &vk::AccelerationStructureDeviceAddressInfoKHR::default().acceleration_structure(handle),
            );
            Ok(Arc::new(Structure { device: device.clone(), calls, handle, _memory: memory, address }))
        }
    }
    pub fn address(&self) -> u64 {
        self.address
    }
    pub fn size(&self) -> u64 {
        self._memory.size()
    }
}
impl Drop for Structure {
    fn drop(&mut self) {
        // SAFETY: batches hold what they build and trace.
        unsafe { self.calls.destroy_acceleration_structure(self.handle, None) };
        let _ = &self.device;
    }
}

/// Triangles of three floats a corner and three 32-bit indices.
pub struct Triangles<'a> {
    pub corners: &'a Arc<Buffer>,
    pub corner_count: u32,
    pub indices: &'a Arc<Buffer>,
    pub triangle_count: u32,
}

/// One use of a bottom structure in a top one: rows of a 3x4 matrix.
#[derive(Clone, Copy)]
pub struct Instance<'a> {
    pub of: &'a Arc<Structure>,
    pub place: [f32; 12],
    pub number: u32,
    pub mask: u8,
}

enum Input<'a> {
    Triangles(&'a Triangles<'a>),
    Instances(&'a Arc<Buffer>, u32),
}

/// Records a build; with `update`, of that structure in place.
fn build(device: &Arc<Device>, batch: &mut Batch, input: &Input<'_>, flags: Flags, update: Option<&Arc<Structure>>) -> Result<Arc<Structure>> {
    ensure!(device.traces_rays(), "the card or this host has no ray queries");
    let at = |b: &Arc<Buffer>| vk::DeviceOrHostAddressConstKHR { device_address: b.address() };
    let (kind, count, geometry) = match input {
        Input::Triangles(t) => {
            ensure!(t.corner_count > 0 && t.triangle_count > 0, "no triangles");
            ensure!(t.corners.holds(0, u64::from(t.corner_count) * 12) && t.indices.holds(0, u64::from(t.triangle_count) * 12), "triangles past a buffer's end");
            let data = vk::AccelerationStructureGeometryTrianglesDataKHR::default()
                .vertex_format(vk::Format::R32G32B32_SFLOAT)
                .vertex_data(at(t.corners))
                .vertex_stride(12)
                .max_vertex(t.corner_count - 1)
                .index_type(vk::IndexType::UINT32)
                .index_data(at(t.indices));
            batch.keep(t.corners.clone());
            batch.keep(t.indices.clone());
            let geometry = vk::AccelerationStructureGeometryKHR::default()
                .geometry_type(vk::GeometryTypeKHR::TRIANGLES)
                .geometry(vk::AccelerationStructureGeometryDataKHR { triangles: data })
                .flags(vk::GeometryFlagsKHR::OPAQUE);
            (Kind::BOTTOM_LEVEL, t.triangle_count, geometry)
        }
        Input::Instances(b, n) => {
            batch.keep((*b).clone());
            let data = vk::AccelerationStructureGeometryInstancesDataKHR::default().data(at(b));
            let geometry = vk::AccelerationStructureGeometryKHR::default()
                .geometry_type(vk::GeometryTypeKHR::INSTANCES)
                .geometry(vk::AccelerationStructureGeometryDataKHR { instances: data });
            (Kind::TOP_LEVEL, *n, geometry)
        }
    };
    let geometry = [geometry];
    let mode = if update.is_some() { Mode::UPDATE } else { Mode::BUILD };
    let mut info = vk::AccelerationStructureBuildGeometryInfoKHR::default().ty(kind).flags(flags).mode(mode).geometries(&geometry);
    let calls = acceleration_structure::Device::new(&device.instance, &device.d);
    // SAFETY: the inputs, scratch and structures are held by the batch.
    unsafe {
        let mut sizes = vk::AccelerationStructureBuildSizesInfoKHR::default();
        calls.get_acceleration_structure_build_sizes(vk::AccelerationStructureBuildTypeKHR::DEVICE, &info, &[count], &mut sizes);
        let mut limits = vk::PhysicalDeviceAccelerationStructurePropertiesKHR::default();
        let mut props = vk::PhysicalDeviceProperties2::default().push_next(&mut limits);
        device.instance.get_physical_device_properties2(device.phys, &mut props);
        let align = u64::from(limits.min_acceleration_structure_scratch_offset_alignment);
        let need = if update.is_some() { sizes.update_scratch_size } else { sizes.build_scratch_size };
        let scratch = Buffer::new(device, need + align, Place::Card)?;
        let made = match update {
            Some(s) => {
                ensure!(sizes.acceleration_structure_size <= s.size(), "an update that no longer fits");
                info = info.src_acceleration_structure(s.handle);
                s.clone()
            }
            None => Structure::new(device, kind, sizes.acceleration_structure_size)?,
        };
        info = info
            .dst_acceleration_structure(made.handle)
            .scratch_data(vk::DeviceOrHostAddressKHR { device_address: scratch.address().next_multiple_of(align) });
        let range = [vk::AccelerationStructureBuildRangeInfoKHR::default().primitive_count(count)];
        batch.keep(scratch);
        batch.keep(made.clone());
        batch.alone(|cmd| calls.cmd_build_acceleration_structures(cmd, &[info], &[&range]));
        Ok(made)
    }
}

/// A bottom structure that can be updated and compacted.
pub fn bottom(device: &Arc<Device>, batch: &mut Batch, triangles: &Triangles<'_>, update: Option<&Arc<Structure>>) -> Result<Arc<Structure>> {
    let flags = Flags::PREFER_FAST_TRACE | Flags::ALLOW_UPDATE | Flags::ALLOW_COMPACTION;
    build(device, batch, &Input::Triangles(triangles), flags, update)
}

/// A top structure, always built anew.
pub fn top(device: &Arc<Device>, batch: &mut Batch, instances: &[Instance<'_>]) -> Result<Arc<Structure>> {
    ensure!(!instances.is_empty(), "no instances");
    let mut bytes = Vec::with_capacity(instances.len() * 64);
    for i in instances {
        ensure!(i.number < 1 << 24, "an instance number of more than 24 bits");
        bytes.extend(i.place.iter().flat_map(|v| v.to_le_bytes()));
        bytes.extend((i.number | u32::from(i.mask) << 24).to_le_bytes());
        // No culling by side: what the title's rays ask for is in the rays.
        bytes.extend((vk::GeometryInstanceFlagsKHR::TRIANGLE_FACING_CULL_DISABLE.as_raw() << 24).to_le_bytes());
        bytes.extend(i.of.address().to_le_bytes());
        batch.keep(i.of.clone());
    }
    let buffer = Buffer::new(device, bytes.len() as u64, Place::Upload)?;
    buffer.write(0, &bytes)?;
    build(device, batch, &Input::Instances(&buffer, instances.len() as u32), Flags::PREFER_FAST_TRACE, None)
}

/// Copies `from`, whose build is done, into a structure of its real size.
pub fn compact(device: &Arc<Device>, queue: &Queue, from: &Arc<Structure>, limit: Duration) -> Result<Arc<Structure>> {
    let d = &device.d;
    let kind = vk::QueryType::ACCELERATION_STRUCTURE_COMPACTED_SIZE_KHR;
    // SAFETY: the pool goes after the batch that writes it is done.
    unsafe {
        let pool = d.create_query_pool(&vk::QueryPoolCreateInfo::default().query_type(kind).query_count(1), None)?;
        let size = (|| {
            let mut batch = queue.batch()?;
            batch.keep(from.clone());
            batch.alone(|cmd| {
                d.cmd_reset_query_pool(cmd, pool, 0, 1);
                from.calls.cmd_write_acceleration_structures_properties(cmd, &[from.handle], kind, pool, 0);
            });
            queue.wait(queue.submit(batch)?, limit)?;
            let mut size = [0u64];
            d.get_query_pool_results(pool, 0, &mut size, vk::QueryResultFlags::TYPE_64)?;
            anyhow::Ok(size[0])
        })();
        d.destroy_query_pool(pool, None);
        let made = Structure::new(device, Kind::BOTTOM_LEVEL, size.context("the compacted size")?)?;
        let mut batch = queue.batch()?;
        batch.keep(from.clone());
        batch.keep(made.clone());
        let info = vk::CopyAccelerationStructureInfoKHR::default()
            .src(from.handle)
            .dst(made.handle)
            .mode(vk::CopyAccelerationStructureModeKHR::COMPACT);
        batch.alone(|cmd| from.calls.cmd_copy_acceleration_structure(cmd, &info));
        queue.wait(queue.submit(batch)?, limit)?;
        Ok(made)
    }
}

type V3 = [f64; 3];
fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn cross(a: V3, b: V3) -> V3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}
fn dot(a: V3, b: V3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn placed(m: &[f32; 12], p: V3) -> V3 {
    [0, 4, 8].map(|r| f64::from(m[r]) * p[0] + f64::from(m[r + 1]) * p[1] + f64::from(m[r + 2]) * p[2] + f64::from(m[r + 3]))
}

struct Ray {
    origin: [f32; 3],
    direction: [f32; 3],
    near: f32,
    far: f32,
    mask: u32,
}

/// Every triangle in turn: the nearest hit, and whether rounding could make
/// it another (an edge, or two hits at one distance).
fn nearest(ray: &Ray, corners: &[[f32; 3]], indices: &[[u32; 3]], instances: &[([f32; 12], u32, u8)]) -> (Option<(f64, u32, u32, [f64; 2])>, bool) {
    const NEAR: f64 = 1e-4;
    let (o, d) = (ray.origin.map(f64::from), ray.direction.map(f64::from));
    let (mut best, mut unsure): (Option<(f64, u32, u32, [f64; 2])>, bool) = (None, false);
    let mut edges = Vec::new();
    for (place, number, mask) in instances {
        if u32::from(*mask) & ray.mask == 0 {
            continue;
        }
        for (n, t) in indices.iter().enumerate() {
            let [a, b, c] = t.map(|i| placed(place, corners[i as usize].map(f64::from)));
            let (ab, ac) = (sub(b, a), sub(c, a));
            let p = cross(d, ac);
            let det = dot(ab, p);
            if det.abs() < 1e-12 {
                continue;
            }
            let s = sub(o, a);
            let q = cross(s, ab);
            let (u, v, t) = (dot(s, p) / det, dot(d, q) / det, dot(ac, q) / det);
            let inside = u.min(v).min(1.0 - u - v);
            let in_range = (t - f64::from(ray.near)).min(f64::from(ray.far) - t);
            if inside.min(in_range).abs() < NEAR {
                edges.push(t);
            }
            if inside >= 0.0 && in_range >= 0.0 {
                if best.is_some_and(|b| (b.0 - t).abs() < NEAR) {
                    unsure = true;
                }
                if best.is_none_or(|b| t < b.0) {
                    best = Some((t, *number, n as u32, [u, v]));
                }
            }
        }
    }
    // An edge matters where a hit on it would be the nearest.
    unsure |= edges.iter().any(|&t| best.is_none_or(|b| t <= b.0 + NEAR));
    (best, unsure)
}

/// Builds, moves, updates and compacts; traces each state; what it checked.
pub fn check(device: &Arc<Device>, queue: &Queue) -> Result<String> {
    const RAYS: usize = 4096;
    let limit = Duration::from_secs(10);
    let mut seed = 0x2545_f491_4f6c_dd1du64;
    let mut random = move |low: f32, high: f32| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        low + (high - low) * ((seed >> 40) as f32 / (1u64 << 24) as f32)
    };
    let mut corners = Vec::new();
    for _ in 0..400 {
        let middle = [0; 3].map(|_| random(-4.0, 4.0));
        corners.extend((0..3).map(|_| middle.map(|m| m + random(-0.9, 0.9))));
    }
    let indices: Vec<[u32; 3]> = (0..400).map(|t| [3 * t + 2, 3 * t, 3 * t + 1]).collect();
    // As it is; turned a quarter and moved; stretched, mirrored; seen by no ray.
    let places: [([f32; 12], u32, u8); 4] = [
        ([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], 7, 1),
        ([0.0, -1.0, 0.0, 9.0, 1.0, 0.0, 0.0, 1.0, 0.0, 0.0, 1.0, -2.0], 70_000, 2),
        ([-2.0, 0.0, 0.0, -10.0, 0.0, 0.5, 0.0, 0.0, 0.0, 0.0, 1.5, 3.0], 0xff_fffe, 4),
        ([1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 1.0, 0.0], 9, 0),
    ];
    let rays: Vec<Ray> = (0..RAYS)
        .map(|i| {
            let origin = [random(-20.0, 20.0), random(-20.0, 20.0), random(-20.0, 20.0)];
            let to = [random(-14.0, 14.0), random(-6.0, 6.0), random(-6.0, 6.0)];
            let direction = [0, 1, 2].map(|k| to[k] - origin[k]);
            Ray { origin, direction, near: 0.0, far: if i % 8 == 0 { 0.8 } else { 100.0 }, mask: [0xff, 1, 2, 4, 3, 6][i % 6] }
        })
        .collect();
    let floats = |v: &[[f32; 3]]| v.iter().flatten().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
    let upload = |bytes: &[u8]| -> Result<Arc<Buffer>> {
        let b = Buffer::new(device, bytes.len() as u64, Place::Upload)?;
        b.write(0, bytes)?;
        Ok(b)
    };
    let index_buffer = upload(&indices.iter().flatten().flat_map(|i| i.to_le_bytes()).collect::<Vec<_>>())?;
    let mut bytes = Vec::with_capacity(RAYS * 48);
    for r in &rays {
        for f in [r.origin[0], r.origin[1], r.origin[2], r.near, r.direction[0], r.direction[1], r.direction[2], r.far] {
            bytes.extend(f.to_le_bytes());
        }
        bytes.extend([r.mask, 0, 0, 0].iter().flat_map(|w| w.to_le_bytes()));
    }
    let ray_buffer = upload(&bytes)?;
    let kernel = Kernel::new(device, include_bytes!("../shaders/rays.spv"), 2)?;

    let (mut hits, mut unsure) = (0, 0);
    let mut trace = |what: &str, bottom: &Arc<Structure>, corners: &[[f32; 3]]| -> Result<Vec<u8>> {
        let instances = places.map(|(place, number, mask)| Instance { of: bottom, place, number, mask });
        let (found, back) = (Buffer::new(device, RAYS as u64 * 32, Place::Card)?, Buffer::new(device, RAYS as u64 * 32, Place::ReadBack)?);
        let mut batch = queue.batch()?;
        let top = top(device, &mut batch, &instances)?;
        batch.keep(top.clone());
        let parameters = [top.address() as u32, (top.address() >> 32) as u32, RAYS as u32, 0].map(u32::to_le_bytes).concat();
        let binding = |buffer, access| Binding { buffer, at: 0, len: Buffer::size(buffer), access };
        batch.dispatch(&kernel, &parameters, &[binding(&ray_buffer, Access::Read), binding(&found, Access::Write)], [RAYS as u32 / 64, 1, 1])?;
        batch.copy(&found, 0, &back, 0, back.size())?;
        queue.wait(queue.submit(batch)?, limit)?;
        let mut bytes = vec![0; back.size() as usize];
        back.read(0, &mut bytes)?;
        for (i, (ray, got)) in rays.iter().zip(bytes.chunks_exact(32)).enumerate() {
            let word = |k: usize| u32::from_le_bytes([got[4 * k], got[4 * k + 1], got[4 * k + 2], got[4 * k + 3]]);
            let float = |k| f64::from(f32::from_bits(word(k)));
            let (want, close) = nearest(ray, corners, &indices, &places);
            if close {
                unsure += 1;
                continue;
            }
            match want {
                None => ensure!(word(1) == u32::MAX, "{what}, ray {i}: hit instance {} where there is nothing", word(1)),
                Some((t, instance, primitive, [u, v])) => {
                    let same = word(1) == instance && word(2) == primitive;
                    let near = (float(0) - t).abs() < 1e-3 && (float(4) - u).abs() < 1e-3 && (float(5) - v).abs() < 1e-3;
                    ensure!(same && near, "{what}, ray {i}: instance {} triangle {} at {}, expected {instance} {primitive} at {t}", word(1), word(2), float(0));
                    hits += 1;
                }
            }
        }
        Ok(bytes)
    };

    let first = upload(&floats(&corners))?;
    let triangles = |corners| Triangles { corners, corner_count: 1200, indices: &index_buffer, triangle_count: 400 };
    let mut batch = queue.batch()?;
    let built = bottom(device, &mut batch, &triangles(&first), None)?;
    queue.wait(queue.submit(batch)?, limit)?;
    let before = trace("built", &built, &corners)?;
    let small = compact(device, queue, &built, limit)?;
    ensure!(small.size() < built.size(), "compaction saved nothing: {} of {} bytes", small.size(), built.size());
    ensure!(trace("compacted", &small, &corners)? == before, "the compacted structure gives other hits");

    let moved: Vec<[f32; 3]> = corners.iter().enumerate().map(|(i, c)| [c[0] + 0.7, c[1] - 0.4, c[2] + (i / 3 % 5) as f32 * 0.3]).collect();
    let second = upload(&floats(&moved))?;
    let mut batch = queue.batch()?;
    let updated = bottom(device, &mut batch, &triangles(&second), Some(&built))?;
    queue.wait(queue.submit(batch)?, limit)?;
    ensure!(trace("updated", &updated, &moved)? != before, "the update changed nothing");
    ensure!(hits > RAYS / 2, "only {hits} rays hit: the check proves little");
    ensure!(unsure < RAYS / 20, "{unsure} rays too close to call");
    Ok(format!(
        "rays: built, compacted ({} to {} bytes) and updated structures, 4 instances with masks: {hits} hits and the misses as on the CPU, {unsure} rays on an edge left out",
        built.size(),
        small.size()
    ))
}
