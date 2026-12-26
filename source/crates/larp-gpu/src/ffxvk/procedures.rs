//! The device's calls as AMD's Vulkan runtime gets them.
//!
//! The runtime puts what its shaders work in (the networks' weights and
//! scratch buffers, the histories) in the card's memory of the type with
//! `DEVICE_COHERENT` and `DEVICE_UNCACHED` (`VK_AMD_device_coherent_memory`)
//! where the device has it: reads and writes pass by the card's caches. Its
//! commands name the barriers cached memory needs (its D3D12 one works in
//! such memory), and the networks run some three times slower without the
//! caches: on an RX 9060 XT at 1440p 3.82 ms for FSR 4.1.2's upscaling
//! where D3D12 takes 1.26. Its allocations get the same memory with the
//! caches instead. `LARP_FSR_VK_UNCACHED=1` leaves them as it asks.

use std::ffi::{CStr, c_char, c_void};
use std::sync::OnceLock;

type Procedure = unsafe extern "system" fn();
type OfDevice = unsafe extern "system" fn(*mut c_void, *const c_char) -> Option<Procedure>;
type Allocate = unsafe extern "system" fn(*mut c_void, *const Allocation, *const c_void, *mut u64) -> i32;

/// `VkMemoryAllocateInfo`.
#[repr(C)]
#[derive(Clone, Copy)]
struct Allocation {
    kind: u32,
    next: *const c_void,
    size: u64,
    memory: u32,
}

/// `VkPhysicalDeviceMemoryProperties`: the types' flags and heaps, and the
/// heaps, which nothing here reads.
#[repr(C)]
pub(super) struct Memory {
    count: u32,
    types: [[u32; 2]; 32],
    heaps: u32,
    _heaps: [[u64; 2]; 16],
}
const _: () = assert!(size_of::<Allocation>() == 32 && size_of::<Memory>() == 520);

/// `VK_MEMORY_PROPERTY_DEVICE_COHERENT_BIT_AMD | ..._DEVICE_UNCACHED_BIT_AMD`.
const UNCACHED: u32 = 0xC0;

static REAL: OnceLock<OfDevice> = OnceLock::new();
static ALLOCATE: OnceLock<Allocate> = OnceLock::new();
/// Per memory type, the one to allocate from in its place.
static CACHED: OnceLock<[u32; 32]> = OnceLock::new();

impl Memory {
    pub(super) const fn empty() -> Self {
        Memory { count: 0, types: [[0; 2]; 32], heaps: 0, _heaps: [[0; 2]; 16] }
    }

    /// For each type, the first of the same heap whose flags are its own
    /// less the two of uncached memory; itself where it has neither or no
    /// such type is there. (A resource that can be in the one can be in the
    /// other: the driver's types come in such pairs.)
    fn cached(&self) -> [u32; 32] {
        let types = &self.types[..(self.count as usize).min(32)];
        std::array::from_fn(|i| {
            let same = types.get(i).filter(|[flags, _]| flags & UNCACHED != 0).and_then(|&[flags, heap]| {
                types.iter().position(|&t| t == [flags & !UNCACHED, heap])
            });
            same.unwrap_or(i) as u32
        })
    }
}

/// The `vkGetDeviceProcAddr` to give the runtime, over `real`, for a device
/// with `memory`.
pub(super) fn given(real: OfDevice, memory: &Memory) -> usize {
    let cached = memory.cached();
    let pairs = cached.iter().enumerate().filter(|&(i, &t)| i as u32 != t).count();
    if pairs == 0 || std::env::var("LARP_FSR_VK_UNCACHED").is_ok_and(|v| v.trim() == "1") {
        tracing::info!(pairs, "FSR for Vulkan: its memory is of the types it asks for");
        return real as usize;
    }
    tracing::info!("FSR for Vulkan: its memory is kept in the card's caches (LARP_FSR_VK_UNCACHED=1: as it asks)");
    let _ = REAL.set(real);
    let _ = CACHED.set(cached);
    of_device as *const () as usize
}

unsafe extern "system" fn of_device(device: *mut c_void, name: *const c_char) -> Option<Procedure> {
    // SAFETY: the caller's device and name, passed on.
    let found = unsafe { REAL.get()?(device, name) }?;
    // SAFETY: the name the caller asked by, terminated.
    if unsafe { CStr::from_ptr(name) } != c"vkAllocateMemory" {
        return Some(found);
    }
    // SAFETY: the call by this name has this type.
    let _ = ALLOCATE.set(unsafe { std::mem::transmute::<Procedure, Allocate>(found) });
    // SAFETY: as above, back to the type every call is given as.
    Some(unsafe { std::mem::transmute::<Allocate, Procedure>(allocate) })
}

unsafe extern "system" fn allocate(
    device: *mut c_void,
    asked: *const Allocation,
    callbacks: *const c_void,
    made: *mut u64,
) -> i32 {
    // Both set before this address was given out.
    let (Some(real), Some(cached)) = (ALLOCATE.get(), CACHED.get()) else { return -3 };
    // SAFETY: the caller's description.
    let mut wanted = unsafe { *asked };
    if let Some(&memory) = cached.get(wanted.memory as usize) {
        wanted.memory = memory;
    }
    // SAFETY: the caller's arguments, the description a copy alive for the call.
    unsafe { real(device, &wanted, callbacks, made) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory(types: &[[u32; 2]]) -> Memory {
        let mut m = Memory::empty();
        m.count = types.len() as u32;
        m.types[..types.len()].copy_from_slice(types);
        m
    }

    #[test]
    fn uncached_types_give_way_to_the_same_memory_with_caches() {
        // An RX 9060 XT's first eight: flags and heap.
        let m = memory(&[[0x1, 1], [0x6, 0], [0x7, 1], [0xE, 0], [0xC1, 1], [0xC6, 0], [0xC7, 1], [0xCE, 0]]);
        assert_eq!(m.cached()[..8], [0, 1, 2, 3, 0, 1, 2, 3]);
        // Another heap's or other flags are no pair, and past the count nothing is read.
        assert_eq!(memory(&[[0x1, 0], [0xC1, 1], [0xC7, 0]]).cached()[..4], [0, 1, 2, 3]);
    }

    #[test]
    fn an_allocation_changes_its_type_alone() {
        unsafe extern "system" fn seen(_: *mut c_void, a: *const Allocation, _: *const c_void, made: *mut u64) -> i32 {
            // SAFETY: what `allocate` passes on.
            unsafe {
                assert_eq!(((*a).kind, (*a).next as usize, (*a).size), (5, 0x40, 4096));
                *made = u64::from((*a).memory);
            }
            7
        }
        ALLOCATE.set(seen).unwrap();
        CACHED.set(memory(&[[0x1, 0], [0xC1, 0]]).cached()).unwrap();
        for asked in [0, 1] {
            let (a, mut made) = (Allocation { kind: 5, next: 0x40 as *const c_void, size: 4096, memory: asked }, 9);
            // SAFETY: a description and room for a handle, `seen` below it.
            assert_eq!(unsafe { allocate(std::ptr::null_mut(), &a, std::ptr::null(), &mut made) }, 7);
            assert_eq!(made, 0);
        }
    }
}
