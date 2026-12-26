//! Title memory for translated programs. The title's addresses lead through
//! a directory of 64 KiB pages to the copies the layer keeps, as D3D12's
//! `larp-gpu` `memory.rs` has it; what a program does on a page without a
//! copy goes nowhere, and the page number comes back as a fault.
//! `larp-spirv` `spirv/addresses.rs` is the other side of this layout.

use std::collections::BTreeMap;
use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard};

use anyhow::{Context, Result, ensure};
use ash::vk;
use vk::DescriptorType as T;

use crate::{Batch, Buffer, ComputePipeline, Device, Pipelines, Place};

pub const PAGE: u64 = 64 << 10;
/// Pages of the title's 37-bit addresses. The last has no copy, ever:
/// addresses past the end read its entry.
const PAGES: u64 = 1 << 21;
const FAULTS: u64 = 4096;

pub struct Title {
    device: Arc<Device>,
    pipelines: Arc<Pipelines>,
    /// A card address a page, then those of `zeros`, `discard`, `faults`.
    entries: Arc<Buffer>,
    faults: Arc<Buffer>,
    /// `zeros`, `discard` and the program's globals: reached by address.
    held: [Arc<Buffer>; 3],
    copies: Mutex<BTreeMap<u64, Arc<Buffer>>>,
    pool: vk::DescriptorPool,
    set: vk::DescriptorSet,
}

impl Title {
    /// `batch` clears the directory: submit it before any that uses this.
    pub fn new(device: &Arc<Device>, pipelines: &Arc<Pipelines>, batch: &mut Batch) -> Result<Title> {
        let entries = Buffer::new(device, (PAGES + 3) * 8, Place::Card)?;
        let [zeros, discard] = [Buffer::new(device, PAGE, Place::Card)?, Buffer::new(device, PAGE, Place::Card)?];
        let faults = Buffer::new(device, FAULTS * 4, Place::Card)?;
        for b in [&entries, &zeros, &discard, &faults] {
            batch.fill(b, 0, b.size(), 0)?;
        }
        let special = [&zeros, &discard, &faults].map(|b| b.address());
        batch.write(&entries, PAGES * 8, &special.map(u64::to_le_bytes).concat())?;
        // `larp_spirv::indexed_abi::RuntimeGlobals`, then the directory.
        let globals = Buffer::new(device, 48, Place::Upload)?;
        let words: [u64; 6] = [0, 1 << 37, 0, 0, 0, entries.address()];
        globals.write(0, &words.map(u64::to_le_bytes).concat())?;

        let d = &device.d;
        // SAFETY: descriptions outlive the calls; `made` owns the pool.
        unsafe {
            let sizes = pipelines.pool_sizes();
            let info = vk::DescriptorPoolCreateInfo::default().max_sets(1).pool_sizes(&sizes).flags(vk::DescriptorPoolCreateFlags::UPDATE_AFTER_BIND);
            let mut made = Title {
                device: device.clone(),
                pipelines: pipelines.clone(),
                entries,
                faults,
                held: [zeros, discard, globals],
                copies: Mutex::default(),
                pool: d.create_descriptor_pool(&info, None).context("the title's descriptors")?,
                set: vk::DescriptorSet::null(),
            };
            let layouts = [pipelines.set_layout()];
            made.set = d.allocate_descriptor_sets(&vk::DescriptorSetAllocateInfo::default().descriptor_pool(made.pool).set_layouts(&layouts))?[0];
            let range = [vk::DescriptorBufferInfo { buffer: made.held[2].buffer, offset: 0, range: 48 }];
            d.update_descriptor_sets(&[vk::WriteDescriptorSet::default().dst_set(made.set).descriptor_type(T::UNIFORM_BUFFER).buffer_info(&range)], &[]);
            Ok(made)
        }
    }

    fn copies(&self) -> MutexGuard<'_, BTreeMap<u64, Arc<Buffer>>> {
        self.copies.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// From this place in the batch on, the title's `address` and what
    /// follows for `len` bytes is `buffer` from `at`.
    pub fn map(&self, batch: &mut Batch, address: u64, len: u64, buffer: &Arc<Buffer>, at: u64) -> Result<()> {
        let pages = pages(address, len)?;
        ensure!(at.is_multiple_of(16) && buffer.holds(at, len), "a copy that does not hold its pages");
        let entries: Vec<u8> = pages.clone().flat_map(|p| (buffer.address() + at + (p - pages.start) * PAGE).to_le_bytes()).collect();
        self.set(batch, &pages, &entries)?;
        self.copies().extend(pages.map(|p| (p, buffer.clone())));
        Ok(())
    }

    /// From this place in the batch on, the pages have no copy.
    pub fn unmap(&self, batch: &mut Batch, address: u64, len: u64) -> Result<()> {
        let pages = pages(address, len)?;
        // Dispatches recorded before in this batch still reach them.
        self.hold(batch);
        self.set(batch, &pages, &vec![0; (pages.end - pages.start) as usize * 8])?;
        self.copies().retain(|p, _| !pages.contains(p));
        Ok(())
    }

    fn set(&self, batch: &mut Batch, pages: &Range<u64>, entries: &[u8]) -> Result<()> {
        // The most one update takes.
        for (i, part) in entries.chunks(65536).enumerate() {
            batch.write(&self.entries, pages.start * 8 + i as u64 * 65536, part)?;
        }
        Ok(())
    }
    fn hold(&self, batch: &mut Batch) {
        let copies = self.copies();
        let mut last: Option<&Arc<Buffer>> = None;
        for c in copies.values() {
            if !last.is_some_and(|l| Arc::ptr_eq(l, c)) {
                batch.keep(c.clone());
            }
            last = Some(c);
        }
    }

    /// Runs a translated program; `user` are its user SGPRs. The batch
    /// cannot know what it reaches, so it is alone between two barriers.
    pub fn dispatch(&self, batch: &mut Batch, pipeline: &Arc<ComputePipeline>, user: &[u32], groups: [u32; 3]) -> Result<()> {
        ensure!(user.len() <= 64, "more user data than a program has");
        self.hold(batch);
        for b in self.held.iter().chain([&self.entries, &self.faults]) {
            batch.keep(b.clone());
        }
        batch.keep(self.pipelines.clone());
        let mut push = [0u8; 256];
        push.chunks_exact_mut(4).zip(user).for_each(|(to, w)| to.copy_from_slice(&w.to_le_bytes()));
        batch.dispatch_alone(pipeline, self.pipelines.layout(), self.set, &push, groups)
    }

    /// Copies the faults to `into` (`Place::ReadBack`, 16 KiB) and clears them.
    pub fn take_faults(&self, batch: &mut Batch, into: &Arc<Buffer>) -> Result<()> {
        batch.copy(&self.faults, 0, into, 0, FAULTS * 4)?;
        batch.fill(&self.faults, 0, FAULTS * 4, 0)
    }
}

/// The page numbers in what [`Title::take_faults`] copied.
pub fn faults(read: &Buffer) -> Result<Vec<u32>> {
    let mut bytes = vec![0; (FAULTS * 4) as usize];
    read.read(0, &mut bytes)?;
    // Dword 0 is a sink.
    Ok(bytes.chunks_exact(4).skip(1).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).filter(|&p| p != 0).collect())
}

fn pages(address: u64, len: u64) -> Result<Range<u64>> {
    ensure!(len > 0 && address.is_multiple_of(PAGE) && len.is_multiple_of(PAGE), "title memory is mapped in whole pages");
    let first = address / PAGE;
    let end = first.checked_add(len / PAGE).filter(|&end| end < PAGES).context("past the title's addresses")?;
    // Page 0 is where the translator sends accesses that are off.
    ensure!(first > 0, "page 0 stays empty");
    Ok(first..end)
}

impl Drop for Title {
    fn drop(&mut self) {
        // SAFETY: the set is used by batches on the one queue: wait for it.
        unsafe {
            let _ = self.device.d.device_wait_idle();
            self.device.d.destroy_descriptor_pool(self.pool, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_whole_pages_inside_the_directory_are_mapped() {
        assert_eq!(pages(PAGE, 2 * PAGE).unwrap(), 1..3);
        assert_eq!(pages((PAGES - 2) * PAGE, PAGE).unwrap(), PAGES - 2..PAGES - 1);
        for (address, len) in [(0, PAGE), (PAGE, 0), (PAGE + 4, PAGE), (PAGE, 100), ((PAGES - 1) * PAGE, PAGE), (u64::MAX - PAGE + 1, PAGE)] {
            assert!(pages(address, len).is_err(), "{address:#x} {len:#x}");
        }
    }
}
