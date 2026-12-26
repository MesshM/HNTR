//! VK-02. Synthetic address translation and exact readback through two
//! VkBuffers backed by the same allocation. No guest or driver-private APIs.
use super::{Scope, buffer};
use anyhow::{Context, Result, ensure};
use ash::{Device, vk};
use vk::{
    AccessFlags as A, BufferUsageFlags as B, MemoryPropertyFlags as M, PipelineStageFlags as S,
};

const STRIPE: usize = 65536;
const SIZE: usize = 4 * STRIPE;
const BASE: u64 = 0x2000_0000;
const ALIAS: u64 = 0x3000_0000;
const GUARD: usize = 128;
const USAGE: B = B::from_raw(B::TRANSFER_SRC.as_raw() | B::TRANSFER_DST.as_raw());

struct Region {
    address: u64,
    generation: u32,
    offset: usize,
    len: usize,
    resource: vk::Buffer,
}

impl Region {
    fn resolve(&self, generation: u32, address: u64, bytes: usize) -> Option<(vk::Buffer, usize)> {
        if generation != self.generation || bytes == 0 {
            return None;
        }
        let rel = usize::try_from(address.checked_sub(self.address)?).ok()?;
        if rel.checked_add(bytes)? > self.len {
            return None;
        }
        let pos = self.offset.checked_add(rel)?;
        (pos.checked_add(bytes)? <= SIZE).then_some((self.resource, pos))
    }
}

// Split borrows keep worker writes disjoint. The overlapping alias update
// comes after all workers join, giving it deterministic last-writer semantics.
fn write_pattern(
    bytes: &mut [u8],
    span: &Region,
    view: &Region,
    generation: u32,
) -> Result<Vec<u8>> {
    ensure!(bytes.len() == SIZE && (1..=2).contains(&generation));
    let guard = 0xa0 + generation as u8;
    bytes.fill(guard);
    let mut expected = vec![guard; SIZE];
    std::thread::scope(|scope| -> Result<()> {
        for (i, chunk) in bytes.chunks_exact_mut(STRIPE).enumerate() {
            let start = i * STRIPE + GUARD + i * 13;
            let count = 4097 + i * 61;
            let (handle, at) = span
                .resolve(generation, BASE + start as u64, count)
                .context("unmapped range")?;
            ensure!(handle == span.resource && at == start);
            let value = (generation * 16 + i as u32) as u8;
            expected[start..start + count].fill(value);
            let local = at - i * STRIPE;
            scope.spawn(move || chunk[local..local + count].fill(value));
        }
        Ok(())
    })?;
    let (handle, at) = view
        .resolve(generation, ALIAS + 17, 513)
        .context("unmapped alias")?;
    ensure!(handle == view.resource && at == GUARD + 17);
    bytes[at..at + 513].fill(0x70 + generation as u8);
    expected[GUARD + 17..GUARD + 530].fill(0x70 + generation as u8);
    ensure!(view.resolve(generation - 1, ALIAS, 1).is_none());
    ensure!(
        view.resolve(generation, ALIAS + view.len as u64 - 1, 2)
            .is_none()
    );
    Ok(expected)
}

fn path(
    d: &Device,
    mem: &vk::PhysicalDeviceMemoryProperties,
    family: u32,
    direct: bool,
) -> Result<Vec<Vec<u8>>> {
    let mut g = Scope::default();
    let size = SIZE as u64;
    let coherent = M::HOST_VISIBLE | M::HOST_COHERENT;
    let flags = if direct {
        M::DEVICE_LOCAL | coherent
    } else {
        M::DEVICE_LOCAL
    };
    let (gpu, allocation) = buffer(d, &mut g, mem, size, USAGE, flags)?;
    // Identical create info and binding offset to the first buffer. Keep both
    // handles alive for the whole test and destroy both before freeing memory.
    unsafe {
        let alias = d.create_buffer(
            &vk::BufferCreateInfo::default()
                .size(size)
                .usage(USAGE)
                .sharing_mode(vk::SharingMode::EXCLUSIVE),
            None,
        )?;
        g.0.push(Box::new(move || d.destroy_buffer(alias, None)));
        d.bind_buffer_memory(alias, allocation, 0)?;
        let (stage, upload) = if direct {
            (None, allocation)
        } else {
            let (src, m) = buffer(d, &mut g, mem, size, B::TRANSFER_SRC, coherent)?;
            (Some(src), m)
        };
        let (dst, down) = buffer(d, &mut g, mem, size, B::TRANSFER_DST, coherent)?;
        let pool = d.create_command_pool(
            &vk::CommandPoolCreateInfo::default().queue_family_index(family),
            None,
        )?;
        g.0.push(Box::new(move || d.destroy_command_pool(pool, None)));
        let cmd = d.allocate_command_buffers(
            &vk::CommandBufferAllocateInfo::default()
                .command_pool(pool)
                .command_buffer_count(1),
        )?[0];
        let fence = d.create_fence(&vk::FenceCreateInfo::default(), None)?;
        g.0.push(Box::new(move || d.destroy_fence(fence, None)));
        // Record once. The previous fence is complete before resubmission.
        d.begin_command_buffer(cmd, &vk::CommandBufferBeginInfo::default())?;
        let copy = vk::BufferCopy::default().size(size);
        if let Some(src) = stage {
            d.cmd_copy_buffer(cmd, src, gpu, &[copy]);
            // Global barrier covers accesses through different aliased handles.
            d.cmd_pipeline_barrier(
                cmd,
                S::TRANSFER,
                S::TRANSFER,
                vk::DependencyFlags::empty(),
                &[vk::MemoryBarrier::default()
                    .src_access_mask(A::TRANSFER_WRITE)
                    .dst_access_mask(A::TRANSFER_READ)],
                &[],
                &[],
            );
        }
        d.cmd_copy_buffer(cmd, alias, dst, &[copy]);
        d.cmd_pipeline_barrier(
            cmd,
            S::TRANSFER,
            S::HOST,
            vk::DependencyFlags::empty(),
            &[vk::MemoryBarrier::default()
                .src_access_mask(A::TRANSFER_WRITE)
                .dst_access_mask(A::HOST_READ)],
            &[],
            &[],
        );
        d.end_command_buffer(cmd)?;
        let mut results = Vec::new();
        for generation in 1..=2 {
            let span = Region {
                address: BASE,
                generation,
                offset: 0,
                len: SIZE,
                resource: gpu,
            };
            let view = Region {
                address: ALIAS,
                generation,
                offset: GUARD,
                len: SIZE - 2 * GUARD,
                resource: alias,
            };
            let ptr = d.map_memory(upload, 0, size, vk::MemoryMapFlags::empty())?;
            let written = write_pattern(
                std::slice::from_raw_parts_mut(ptr.cast::<u8>(), SIZE),
                &span,
                &view,
                generation,
            );
            d.unmap_memory(upload);
            let expected = written?;
            d.reset_fences(&[fence])?;
            d.queue_submit(
                d.get_device_queue(family, 0),
                &[vk::SubmitInfo::default().command_buffers(&[cmd])],
                fence,
            )?;
            if let Err(e) = d.wait_for_fences(&[fence], true, 10_000_000_000) {
                eprintln!("VK-02 memory fence failure (10 s deadline): {e:?}");
                std::process::exit(2);
            }
            let ptr = d.map_memory(down, 0, size, vk::MemoryMapFlags::empty())?;
            let got = std::slice::from_raw_parts(ptr.cast::<u8>(), SIZE).to_vec();
            d.unmap_memory(down);
            if let Some(i) = got.iter().zip(&expected).position(|(a, b)| a != b) {
                anyhow::bail!(
                    "direct={direct} generation={generation} byte={i} got={} expected={}",
                    got[i],
                    expected[i]
                );
            }
            results.push(got);
        }
        Ok(results)
    }
}

pub fn test(d: &Device, mem: &vk::PhysicalDeviceMemoryProperties, family: u32) -> Result<()> {
    let staged = path(d, mem, family, false).context("VK-02 staging")?;
    let direct = path(d, mem, family, true).context("VK-02 direct coherent local memory")?;
    ensure!(staged == direct, "VK-02 staging vs direct mismatch");
    println!(
        "VK-02 memory: staging == direct == CPU; 2 generations x {SIZE} bytes per path, 4 writers, overlapping alias and guards OK"
    );
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn address_bounds_and_stale_generation() {
        let v = Region {
            address: BASE,
            generation: 2,
            offset: GUARD,
            len: SIZE - 2 * GUARD,
            resource: vk::Buffer::null(),
        };
        assert_eq!(
            v.resolve(2, BASE + v.len as u64 - 1, 1).unwrap().1,
            SIZE - GUARD - 1
        );
        for (generation, addr, len) in [
            (1, BASE, 4),
            (2, BASE - 1, 1),
            (2, BASE, 0),
            (2, u64::MAX, 5),
            (2, BASE + 1, usize::MAX),
            (2, BASE + v.len as u64, 1),
        ] {
            assert!(v.resolve(generation, addr, len).is_none());
        }
    }
    #[test]
    fn overlapping_updates_preserve_guards() {
        let mut data = vec![0; SIZE];
        for generation in 1..=2 {
            let span = Region {
                address: BASE,
                generation,
                offset: 0,
                len: SIZE,
                resource: vk::Buffer::null(),
            };
            let view = Region {
                address: ALIAS,
                generation,
                offset: GUARD,
                len: SIZE - 2 * GUARD,
                resource: vk::Buffer::null(),
            };
            let expected = write_pattern(&mut data, &span, &view, generation).unwrap();
            assert_eq!(expected, data);
            assert_eq!(data[GUARD + 17], 0x70 + generation as u8);
            assert_eq!(data[GUARD + 530], 16 * generation as u8);
            assert!(
                data[..GUARD]
                    .iter()
                    .chain(&data[SIZE - GUARD..])
                    .all(|&b| b == 0xa0 + generation as u8)
            );
        }
    }
}
