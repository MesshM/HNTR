//! AMD FSR on Vulkan: the one upscaler and the one frame generation of this
//! host. The libraries are AMD's signed `amd_fidelityfx_*_vk.dll`, loaded
//! by function pointer from the folder D3D12's are in. Here only which
//! versions the card is offered; `experiments/vk-probe` runs both.

use std::ffi::{CStr, c_void};
use std::path::Path;

use anyhow::{Context as _, Result, ensure};
use ash::vk;
use windows_sys::Win32::System::LibraryLoader::{GetProcAddress, LOAD_WITH_ALTERED_SEARCH_PATH, LoadLibraryExW};

use crate::Device;

/// What the libraries offer on a device, newest first.
#[derive(Debug)]
pub struct Offer {
    pub upscaling: Vec<String>,
    pub frame_generation: Vec<String>,
}

const QUERY_VERSIONS: u64 = 4;
const CREATE_UPSCALE: u64 = 0x1_0000;
const CREATE_FRAME_GENERATION: u64 = 0x2_0001;

#[repr(C)]
struct DeviceContext {
    device: vk::Device,
    phys: vk::PhysicalDevice,
    procedures: vk::PFN_vkGetDeviceProcAddr,
}
/// `ffxQueryDescGetVersions`.
#[repr(C)]
struct Versions {
    kind: u64,
    next: *mut c_void,
    of: u64,
    device: *const DeviceContext,
    count: *mut u64,
    ids: *mut u64,
    names: *mut *const std::ffi::c_char,
}
type Query = unsafe extern "C" fn(*mut c_void, *mut Versions) -> u32;

/// Loads the libraries in `folder` and asks them. They stay loaded.
pub fn offer(device: &Device, folder: &Path) -> Result<Offer> {
    ensure!(device.fits_fsr(), "the card or its driver lacks what FSR for Vulkan needs");
    let path = folder.join("amd_fidelityfx_loader_vk.dll");
    ensure!(path.is_absolute(), "the FSR folder must be a full path");
    ensure!(path.is_file(), "FSR for Vulkan is not installed ({})", path.display());
    let wide: Vec<u16> = path.to_string_lossy().encode_utf16().chain([0]).collect();
    // SAFETY: a terminated full path; the export has the SDK's signature.
    let query = unsafe {
        let module = LoadLibraryExW(wide.as_ptr(), std::ptr::null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        ensure!(!module.is_null(), "loading {}: {}", path.display(), std::io::Error::last_os_error());
        let f = GetProcAddress(module, c"ffxQuery".as_ptr().cast()).context("the FSR loader has no ffxQuery")?;
        std::mem::transmute::<unsafe extern "system" fn() -> isize, Query>(f)
    };
    let upscaling = versions(device, query, CREATE_UPSCALE).context("FSR upscaling")?;
    let frame_generation = versions(device, query, CREATE_FRAME_GENERATION).context("FSR frame generation")?;
    Ok(Offer { upscaling, frame_generation })
}

fn versions(device: &Device, query: Query, of: u64) -> Result<Vec<String>> {
    let context =
        DeviceContext { device: device.d.handle(), phys: device.phys, procedures: device.instance.fp_v1_0().get_device_proc_addr };
    let mut count = 0u64;
    let null = std::ptr::null_mut();
    let mut q = Versions { kind: QUERY_VERSIONS, next: null, of, device: &context, count: &mut count, ids: null.cast(), names: null.cast() };
    // SAFETY: first the count alone, then arrays of that many entries; the
    // names are the library's constants.
    unsafe {
        let code = query(null, &mut q);
        ensure!(code == 0, "the library answered {code}");
        let mut ids = vec![0u64; count as usize];
        let mut names = vec![std::ptr::null(); count as usize];
        (q.ids, q.names) = (ids.as_mut_ptr(), names.as_mut_ptr());
        let code = query(null, &mut q);
        ensure!(code == 0, "the library answered {code}");
        Ok(names.into_iter().filter(|n| !n.is_null()).map(|n| CStr::from_ptr(n).to_string_lossy().into_owned()).collect())
    }
}
