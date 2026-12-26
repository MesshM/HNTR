//! Buffers.

use std::sync::Arc;

use anyhow::{Context, Result, ensure};
use ash::vk;

use crate::Device;

/// Where a buffer's bytes are.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Place {
    /// The card's memory: what the card reads often.
    Card,
    /// The card's memory, written by the CPU. Reading it from the CPU takes
    /// some 400 times as long as [`Place::ReadBack`], so [`Buffer::read`]
    /// refuses it.
    CardMapped,
    /// The PC's memory, written by the CPU.
    Upload,
    /// The PC's memory, read by the CPU.
    ReadBack,
}

pub struct Buffer {
    device: Arc<Device>,
    pub(crate) buffer: vk::Buffer,
    memory: vk::DeviceMemory,
    mapping: *mut u8,
    size: u64,
    place: Place,
    address: u64,
}

// SAFETY: the mapping is reached only through `read` and `write`, whose
// callers keep the ranges apart from the card's work and from each other.
unsafe impl Send for Buffer {}
unsafe impl Sync for Buffer {}

impl Buffer {
    pub fn new(device: &Arc<Device>, size: u64, place: Place) -> Result<Arc<Buffer>> {
        use vk::{BufferUsageFlags as Use, MemoryPropertyFlags as M};
        ensure!(size > 0, "a buffer of no bytes");
        let host = M::HOST_VISIBLE | M::HOST_COHERENT;
        let flags = match place {
            Place::Card => M::DEVICE_LOCAL,
            Place::CardMapped => M::DEVICE_LOCAL | host,
            Place::Upload => host,
            Place::ReadBack => host | M::HOST_CACHED,
        };
        let d = &device.d;
        // SAFETY: `made` owns each handle from its creation on.
        unsafe {
            let mut made = Buffer {
                device: device.clone(),
                buffer: vk::Buffer::null(),
                memory: vk::DeviceMemory::null(),
                mapping: std::ptr::null_mut(),
                size,
                place,
                address: 0,
            };
            let rays = if device.traces_rays() {
                Use::ACCELERATION_STRUCTURE_STORAGE_KHR | Use::ACCELERATION_STRUCTURE_BUILD_INPUT_READ_ONLY_KHR
            } else {
                Use::empty()
            };
            let usage = rays | Use::INDIRECT_BUFFER | Use::STORAGE_BUFFER | Use::UNIFORM_BUFFER | Use::TRANSFER_SRC | Use::TRANSFER_DST | Use::SHADER_DEVICE_ADDRESS;
            made.buffer = d.create_buffer(&vk::BufferCreateInfo::default().size(size).usage(usage), None)?;
            let needs = d.get_buffer_memory_requirements(made.buffer);
            // Exactly these: memory with more properties than asked for is
            // another place (card memory the CPU sees, uncached memory).
            let kind = device
                .memory
                .memory_types_as_slice()
                .iter()
                .enumerate()
                .position(|(i, t)| needs.memory_type_bits & 1 << i != 0 && t.property_flags == flags)
                .with_context(|| format!("the card has no memory for {place:?}"))?;
            let mut addressed = vk::MemoryAllocateFlagsInfo::default().flags(vk::MemoryAllocateFlags::DEVICE_ADDRESS);
            let info = vk::MemoryAllocateInfo::default().allocation_size(needs.size).memory_type_index(kind as u32).push_next(&mut addressed);
            made.memory = d.allocate_memory(&info, None).with_context(|| format!("{size} bytes of {place:?}"))?;
            d.bind_buffer_memory(made.buffer, made.memory, 0)?;
            made.address = d.get_buffer_device_address(&vk::BufferDeviceAddressInfo::default().buffer(made.buffer));
            if place != Place::Card {
                made.mapping = d.map_memory(made.memory, 0, vk::WHOLE_SIZE, vk::MemoryMapFlags::empty())?.cast();
            }
            Ok(Arc::new(made))
        }
    }

    pub fn size(&self) -> u64 {
        self.size
    }
    /// The card's address of the first byte.
    pub fn address(&self) -> u64 {
        self.address
    }
    pub(crate) fn holds(&self, at: u64, len: u64) -> bool {
        at.checked_add(len).is_some_and(|end| end <= self.size)
    }

    /// Copies `bytes` to `at`. No batch that uses the range may be pending.
    pub fn write(&self, at: u64, bytes: &[u8]) -> Result<()> {
        ensure!(matches!(self.place, Place::Upload | Place::CardMapped), "the CPU does not write {:?}", self.place);
        ensure!(self.holds(at, bytes.len() as u64), "a write past the buffer's end");
        // SAFETY: inside the mapping.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), self.mapping.add(at as usize), bytes.len()) };
        Ok(())
    }

    /// Copies from `at`. The batch that wrote the range must be done.
    pub fn read(&self, at: u64, into: &mut [u8]) -> Result<()> {
        ensure!(self.place == Place::ReadBack, "the CPU does not read {:?}", self.place);
        ensure!(self.holds(at, into.len() as u64), "a read past the buffer's end");
        // SAFETY: inside the mapping.
        unsafe { std::ptr::copy_nonoverlapping(self.mapping.add(at as usize), into.as_mut_ptr(), into.len()) };
        Ok(())
    }
}

impl Drop for Buffer {
    fn drop(&mut self) {
        // SAFETY: batches hold what they use until the card is done with it.
        unsafe {
            self.device.d.destroy_buffer(self.buffer, None);
            self.device.d.free_memory(self.memory, None);
        }
    }
}
