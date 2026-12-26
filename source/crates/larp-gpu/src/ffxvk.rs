//! AMD's FidelityFX runtime for Vulkan under the layer's D3D12 calls of it.
//!
//! Over vkd3d-proton the runtime for D3D12 offers FSR 3.1 at most: FSR 4
//! asks AMD's D3D12 driver, which is not there. AMD's runtime for Vulkan
//! (`amd_fidelityfx_loader_vk.dll`, of the same SDK and the same
//! descriptions) has FSR 4 for upscaling and frame generation. [`load`]
//! gives the five calls of [`crate::ffx::Api`]; each passes a copy of the
//! description on, with vkd3d-proton's Vulkan objects in place of D3D12's:
//! the device, the command buffer behind the host list and the images
//! behind the resources, brought to the layouts the runtime expects for the
//! states named and back.

use std::ffi::c_void;
use std::sync::OnceLock;

use windows::Win32::Graphics::Direct3D12::ID3D12Device;
use windows::core::{GUID, HRESULT, Interface};

use crate::ffx::{self, Api, Header, Resource};

pub(crate) const LOADER: &str = "amd_fidelityfx_loader_vk.dll";
/// `FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_VK`.
const CREATE_BACKEND_VK: u64 = 0x0100_0003;

type Handle = *mut c_void;

/// `ffxCreateBackendVKDesc` after its header, and what a versions query
/// names as its device.
#[repr(C)]
#[derive(Clone, Copy)]
struct DeviceContext {
    device: Handle,
    physical: Handle,
    procedures: usize,
}

#[repr(C)]
struct Backend {
    header: Header,
    device: DeviceContext,
}

/// `ID3D12DXVKInteropDevice1` (`vkd3d_device_vkd3d_ext.idl`): what is called of it.
#[repr(C)]
struct InteropVtbl {
    unknown: [usize; 3],
    _adapter_and_lists: [usize; 4],
    handles: unsafe extern "system" fn(Handle, *mut Handle, *mut Handle, *mut Handle) -> HRESULT,
    _queue: usize,
    layout: unsafe extern "system" fn(Handle, Handle, u32, *mut i32),
    _info_and_locks: [usize; 3],
    info: unsafe extern "system" fn(Handle, Handle, *mut u64, *mut u64, *mut i32) -> HRESULT,
    _queue_and_allocator: [usize; 2],
    begin: unsafe extern "system" fn(Handle, Handle, *mut Handle) -> HRESULT,
    end: unsafe extern "system" fn(Handle, Handle) -> HRESULT,
}
const INTEROP: GUID = GUID::from_u128(0x902d8115_59eb_4406_9518_fe00f991ee65);

/// `VkImageMemoryBarrier`.
#[repr(C)]
#[derive(Clone, Copy)]
struct ImageBarrier {
    kind: u32,
    next: *const c_void,
    access: [u32; 2],
    layouts: [i32; 2],
    families: [u32; 2],
    image: u64,
    /// Aspect, base mip, mips, base layer, layers.
    range: [u32; 5],
}
const _: () = assert!(size_of::<ImageBarrier>() == 72);

type PipelineBarrier =
    unsafe extern "system" fn(Handle, u32, u32, u32, u32, *const c_void, u32, *const c_void, u32, *const ImageBarrier);

struct Bridge {
    /// The interface, held for the process.
    interop: Handle,
    device: DeviceContext,
    barrier: PipelineBarrier,
    real: Api,
}
// SAFETY: vkd3d-proton's interface is free-threaded; the rest are plain handles.
unsafe impl Send for Bridge {}
// SAFETY: as above.
unsafe impl Sync for Bridge {}

static BRIDGE: OnceLock<Bridge> = OnceLock::new();

impl Bridge {
    fn vtbl(&self) -> &InteropVtbl {
        // SAFETY: an interface of this type, held.
        unsafe { &**self.interop.cast::<*const InteropVtbl>() }
    }

    /// `r` with its image in place, and the barrier that brings it from the
    /// layout vkd3d-proton keeps it in to the runtime's, if they differ.
    /// `None`: a resource with no image, which the runtime is not to be given.
    fn image(&self, r: &Resource) -> Option<(Resource, Option<ImageBarrier>)> {
        if r.resource.is_null() {
            return Some((*r, None));
        }
        let (mut image, mut offset, mut format, mut layout) = (0u64, 0u64, 0i32, 0i32);
        // SAFETY: a live resource of the device the interface is of.
        unsafe {
            (self.vtbl().info)(self.interop, r.resource, &mut image, &mut offset, &mut format).ok().ok()?;
            (self.vtbl().layout)(self.interop, r.resource, ffx::legacy_state(r.state), &mut layout);
        }
        let (surface, usage, aspect) = surface(format)?;
        if image == 0 || r.description.kind == 0 {
            return None;
        }
        let mut out = *r;
        out.resource = image as usize as Handle;
        out.description.format = surface;
        // The depth and stencil bits as the image has them, not the D3D12 description.
        out.description.usage = (out.description.usage & !(DEPTH_TARGET | STENCIL_TARGET)) | usage;
        let written = r.state & ffx::STATE_UNORDERED_ACCESS != 0;
        let wanted = if written { GENERAL } else { SHADER_READ_ONLY };
        let barrier = (layout != wanted).then_some(ImageBarrier {
            kind: 45, // VK_STRUCTURE_TYPE_IMAGE_MEMORY_BARRIER
            next: std::ptr::null(),
            access: [MEMORY_READ_WRITE; 2],
            layouts: [layout, wanted],
            families: [u32::MAX; 2],
            image,
            range: [aspect, 0, u32::MAX, 0, u32::MAX],
        });
        Some((out, barrier))
    }

    /// Records `barriers` on `commands`, or their way back.
    fn barriers(&self, commands: Handle, barriers: &[ImageBarrier], back: bool) {
        if barriers.is_empty() {
            return;
        }
        let turned: smallvec::SmallVec<[ImageBarrier; 8]> = barriers
            .iter()
            .map(|b| ImageBarrier { layouts: if back { [b.layouts[1], b.layouts[0]] } else { b.layouts }, ..*b })
            .collect();
        const ALL_COMMANDS: u32 = 0x1_0000;
        // SAFETY: an open command buffer and live images.
        unsafe {
            (self.barrier)(
                commands, ALL_COMMANDS, ALL_COMMANDS, 0, 0, std::ptr::null(), 0, std::ptr::null(),
                turned.len() as u32, turned.as_ptr(),
            );
        }
    }

    /// Passes on `words`, a copy of a dispatch's description, with the list
    /// at `list` and the resources at `resources` (byte offsets) replaced.
    fn dispatch<const N: usize>(
        &self,
        context: *mut ffx::Context,
        words: &mut [u64; N],
        list: usize,
        resources: impl IntoIterator<Item = usize>,
    ) -> u32 {
        let base = words.as_mut_ptr().cast::<u8>();
        // The images already moved: a resource can be named twice.
        let mut moved: smallvec::SmallVec<[ImageBarrier; 8]> = smallvec::SmallVec::new();
        for at in resources {
            debug_assert!(at + size_of::<Resource>() <= N * 8);
            // SAFETY: a resource of the description, inside the copy.
            let slot = unsafe { &mut *base.add(at).cast::<Resource>() };
            let Some((image, barrier)) = self.image(slot) else {
                said_no_image(slot);
                return ffx::PARAMETER;
            };
            *slot = image;
            if let Some(b) = barrier && !moved.iter().any(|m| m.image == b.image) {
                moved.push(b);
            }
        }
        // SAFETY: the list's place in the copy.
        let list = unsafe { &mut *base.add(list).cast::<Handle>() };
        let host = *list;
        let mut commands = std::ptr::null_mut();
        // SAFETY: an open host list; vkd3d-proton ends what it has open and
        // sets its state again behind this.
        if unsafe { (self.vtbl().begin)(self.interop, host, &mut commands) }.is_err() || commands.is_null() {
            return ffx::ERROR;
        }
        *list = commands;
        self.barriers(commands, &moved, false);
        // SAFETY: the runtime's context and the copy, alive for the call.
        let result = unsafe { (self.real.dispatch)(context, words.as_ptr().cast()) };
        self.barriers(commands, &moved, true);
        // SAFETY: the list opened above.
        let _ = unsafe { (self.vtbl().end)(self.interop, host) };
        result
    }
}

fn said_no_image(r: &Resource) {
    static SAID: std::sync::Once = std::sync::Once::new();
    SAID.call_once(|| {
        tracing::error!(format = r.description.format, state = r.state, "FSR for Vulkan: a resource has no image it can take (said once)");
    });
}

/// `VkImageLayout`.
const GENERAL: i32 = 1;
const SHADER_READ_ONLY: i32 = 5;
/// `VK_ACCESS_MEMORY_READ_BIT | VK_ACCESS_MEMORY_WRITE_BIT`.
const MEMORY_READ_WRITE: u32 = 0x1_8000;
/// `FfxApiResourceUsage`.
const DEPTH_TARGET: u32 = 1 << 2;
const STENCIL_TARGET: u32 = 1 << 5;

/// A `VkFormat` as the runtime names it, the usage it implies and the
/// aspects a barrier of the whole image names.
fn surface(format: i32) -> Option<(u32, u32, u32)> {
    const COLOUR: u32 = 1;
    let colour = |f| Some((f, 0, COLOUR));
    match format {
        9 => colour(25),    // R8_UNORM
        13 => colour(7),    // R8_UINT
        16 => colour(26),   // R8G8_UNORM
        37 => colour(10),   // R8G8B8A8_UNORM
        43 => colour(12),   // R8G8B8A8_SRGB
        44 => colour(14),   // B8G8R8A8_UNORM
        50 => colour(15),   // B8G8R8A8_SRGB
        64 => colour(17),   // A2B10G10R10_UNORM_PACK32
        70 => colour(23),   // R16_UNORM
        74 => colour(22),   // R16_UINT
        76 => colour(21),   // R16_SFLOAT
        81 => colour(19),   // R16G16_UINT
        83 => colour(18),   // R16G16_SFLOAT
        97 => colour(4),    // R16G16B16A16_SFLOAT
        98 => colour(8),    // R32_UINT
        100 => colour(28),  // R32_SFLOAT
        103 => colour(6),   // R32G32_SFLOAT
        109 => colour(3),   // R32G32B32A32_SFLOAT
        122 => colour(16),  // B10G11R11_UFLOAT_PACK32
        123 => colour(29),  // E5B9G9R9_UFLOAT_PACK32
        124 => Some((23, DEPTH_TARGET, 2)),                  // D16_UNORM
        126 => Some((28, DEPTH_TARGET, 2)),                  // D32_SFLOAT
        130 => Some((28, DEPTH_TARGET | STENCIL_TARGET, 6)), // D32_SFLOAT_S8_UINT
        _ => None,
    }
}

/// Copies a description of `N * 8` bytes.
///
/// # Safety
/// `desc` points to a description of that size.
unsafe fn copied<const N: usize>(desc: *const Header) -> [u64; N] {
    // SAFETY: by the caller.
    unsafe { desc.cast::<[u64; N]>().read_unaligned() }
}

unsafe extern "C" fn create(context: *mut ffx::Context, desc: *mut Header, callbacks: *const c_void) -> u32 {
    let Some(b) = BRIDGE.get() else { return ffx::ERROR };
    let mut backend = Backend { header: Header::new(CREATE_BACKEND_VK), device: b.device };
    // SAFETY: the caller's chain of descriptions, its own to write; put back
    // before the return. A chain has a handful.
    unsafe {
        let mut link = &raw mut (*desc).next;
        for _ in 0..8 {
            let next = *link;
            if next.is_null() {
                return ffx::PARAMETER;
            }
            if (*next).kind == ffx::CREATE_BACKEND_DX12 {
                backend.header.next = (*next).next;
                *link = &mut backend.header;
                let result = (b.real.create)(context, desc, callbacks);
                *link = next;
                return result;
            }
            link = &raw mut (*next).next;
        }
    }
    ffx::PARAMETER
}

unsafe extern "C" fn destroy(context: *mut ffx::Context, callbacks: *const c_void) -> u32 {
    let Some(b) = BRIDGE.get() else { return ffx::ERROR };
    // SAFETY: the caller's context, made by this runtime.
    unsafe { (b.real.destroy)(context, callbacks) }
}

unsafe extern "C" fn configure(context: *mut ffx::Context, desc: *const Header) -> u32 {
    let Some(b) = BRIDGE.get() else { return ffx::ERROR };
    // SAFETY: the caller's context and a description of the kind it names.
    unsafe {
        if (*desc).kind != ffx::CONFIGURE_FRAMEGENERATION {
            return (b.real.configure)(context, desc);
        }
        // `ffxConfigureDescFrameGeneration`: DXGI's swap chain means nothing
        // here, and the layer presents (`crate::fsrfg`).
        let mut words: [u64; 18] = copied(desc);
        words[2] = 0;
        (b.real.configure)(context, words.as_ptr().cast())
    }
}

unsafe extern "C" fn query(context: *mut ffx::Context, desc: *mut Header) -> u32 {
    let Some(b) = BRIDGE.get() else { return ffx::ERROR };
    // SAFETY: the caller's context and a description of the kind it names,
    // whose out pointers a copy keeps.
    unsafe {
        if (*desc).kind != ffx::QUERY_GET_VERSIONS {
            return (b.real.query)(context, desc);
        }
        let mut words: [u64; 7] = copied(desc);
        words[3] = std::ptr::from_ref(&b.device) as u64;
        (b.real.query)(context, words.as_mut_ptr().cast())
    }
}

unsafe extern "C" fn dispatch(context: *mut ffx::Context, desc: *const Header) -> u32 {
    let Some(b) = BRIDGE.get() else { return ffx::ERROR };
    let from = |first: usize, n: usize| (0..n).map(move |i| first + i * size_of::<Resource>());
    // SAFETY: the caller's context and a description of the kind it names;
    // the sizes and places are checked where the two are declared.
    unsafe {
        match (*desc).kind {
            ffx::DISPATCH_UPSCALE => b.dispatch(context, &mut copied::<54>(desc), 0x10, from(0x18, 7)),
            ffx::DISPATCH_FRAMEGENERATION_PREPARE_V2 => b.dispatch(context, &mut copied::<29>(desc), 0x20, from(0x58, 2)),
            ffx::DISPATCH_FRAMEGENERATION => b.dispatch(context, &mut copied::<39>(desc), 0x10, from(0x18, 5)),
            _ => ffx::UNKNOWN_DESCTYPE,
        }
    }
}

mod procedures;

/// The five calls, over the runtime in `real`, for `device`; or why its
/// Vulkan objects cannot be had.
pub(crate) fn bridge(device: &ID3D12Device, real: Api) -> Result<Api, String> {
    use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW};
    let mut interop: Handle = std::ptr::null_mut();
    // SAFETY: a live device; the interface it gives is held for good.
    unsafe { device.query(&INTEROP, &mut interop) }
        .ok()
        .map_err(|e| format!("the host device gives no Vulkan objects ({e})"))?;
    // SAFETY: the interface asked for, and the loader's exports by their types.
    let made = unsafe {
        let vtbl = &**interop.cast::<*const InteropVtbl>();
        let mut handles = [std::ptr::null_mut(); 3];
        let [instance, physical, logical] = &mut handles;
        (vtbl.handles)(interop, instance, physical, logical).ok().map_err(|e| format!("Vulkan's handles: {e}"))?;
        let name: Vec<u16> = "vulkan-1.dll".encode_utf16().chain([0]).collect();
        let loader = LoadLibraryExW(name.as_ptr(), std::ptr::null_mut(), LOAD_LIBRARY_SEARCH_SYSTEM32);
        if loader.is_null() {
            return Err("no vulkan-1.dll".to_owned());
        }
        let procedures = GetProcAddress(loader, c"vkGetDeviceProcAddr".as_ptr().cast()).ok_or("no vkGetDeviceProcAddr")?;
        let of_device: unsafe extern "system" fn(Handle, *const std::ffi::c_char) -> Option<unsafe extern "system" fn()> =
            std::mem::transmute(procedures);
        let mut memory = procedures::Memory::empty();
        if let Some(ask) = GetProcAddress(loader, c"vkGetPhysicalDeviceMemoryProperties".as_ptr().cast()) {
            std::mem::transmute::<unsafe extern "system" fn() -> isize, unsafe extern "system" fn(Handle, *mut procedures::Memory)>(ask)(
                handles[1], &mut memory,
            );
        }
        let barrier = of_device(handles[2], c"vkCmdPipelineBarrier".as_ptr()).ok_or("no vkCmdPipelineBarrier")?;
        Bridge {
            interop,
            device: DeviceContext { device: handles[2], physical: handles[1], procedures: procedures::given(of_device, &memory) },
            barrier: std::mem::transmute::<unsafe extern "system" fn(), PipelineBarrier>(barrier),
            real,
        }
    };
    BRIDGE.set(made).map_err(|_| "loaded twice")?;
    Ok(Api { create, destroy, configure, query, dispatch })
}
