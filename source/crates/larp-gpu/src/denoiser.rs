//! AMD FSR Ray Regeneration over the title's opaque reflections (`graphics.ray_regeneration`,
//! `LARP_RAY_REGENERATION`; off by default). It takes the place of the title's own reflection
//! denoiser where [`crate::rrdecode::frontdoor`] already can: that module resolves the rays of the frame
//! into the texture the title lights with, and this one denoises that texture where it lies.
//!
//! AMD's effect is `amd_fidelityfx_denoiser_dx12.dll`, called through the loader FSR is called through
//! ([`crate::ffx`], `LARP_FSR_PATH`) and not part of this program. The descriptions are those of the
//! FSR SDK 2.4.0 (`ffx_denoiser.h`, 1.2.1) and what they mean is its `denoising.md`. Without the file,
//! on a card that is not an RX 9000 or later, or after any error, [`denoising`] is false and the title
//! denoises as it always did.
//!
//! One signal is denoised, the indirect specular one, at a ray to each texel. The title's rays carry
//! the light that arrives and not the surface's colour, which its lighting multiplies later: that is
//! the demodulated radiance the denoiser asks for, so nothing is divided before or multiplied after.
//!
//! A frame is recorded where the title calls its own denoiser and not when its list is translated, as the
//! upscaler's is: whether AMD's took it is known before the title's is left out, and the frames of the
//! context follow in the order the title records them, one at a time under [`Denoiser::running`].

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::{Interface, s};

use crate::ffx::{self, Header, Resource};
use crate::framegen::View;
use crate::host::transition;

const EFFECT: u64 = 0x0005_0000;
const CREATE: u64 = EFFECT | 0x01;
const DISPATCH: u64 = EFFECT | 0x41;
const DISPATCH_DEBUG_VIEW: u64 = EFFECT | 0x42;
const DISPATCH_INDIRECT_SPECULAR: u64 = EFFECT | 0x48;
const QUERY_DEFAULT: u64 = EFFECT | 0x81;
const QUERY_MEMORY: u64 = EFFECT | 0x82;
const CONFIGURE_KEY: u64 = EFFECT | 0x21;
/// `FFX_API_CONFIGURE_DENOISER_KEY_DISOCCLUSION_THRESHOLD`.
const DISOCCLUSION_THRESHOLD: u64 = 6;
/// How far apart, against its depth, a surface may be from where it was expected and still be the same.
/// The runtime's own 0.01 is less than what a texel of a road covers a few metres ahead: history is
/// then half believed there and comes out over a third too bright at 30 m/s
/// (`noise_goes_only_with_the_motion_and_depths_we_give_on_the_card`); from 0.02 on it does not.
const SAME_SURFACE: f32 = 0.02;
const CONFIGURE_GLOBAL_DEBUG: u64 = 7;

/// `FFX_DENOISER_VERSION`: the headers these descriptions are from.
const HEADERS_VERSION: u32 = (1 << 22) | (2 << 12) | 1;
/// Whether the runtime of this name ("FSR Ray Regeneration - 1.2.1") takes these descriptions: that of
/// the headers, or a later correction of it. What another minor version changes in them is not known.
fn takes_ours(name: &str) -> bool {
    let number = name.rsplit([' ', 'v']).next().unwrap_or_default();
    let mut parts = number.split('.').map(|part| part.parse::<u32>().ok());
    let [major, minor, patch] = [(); 3].map(|()| parts.next().flatten());
    major == Some(HEADERS_VERSION >> 22)
        && minor == Some(HEADERS_VERSION >> 12 & 0x3ff)
        && patch.is_some_and(|patch| patch >= HEADERS_VERSION & 0xfff)
}

/// The first of the offered versions that takes these descriptions.
fn ours(offered: &[(u64, String)]) -> Option<&(u64, String)> {
    offered.iter().find(|(_, name)| takes_ours(name))
}

const SIGNAL_INDIRECT_SPECULAR: u32 = 1 << 5;
const ENABLE_DEBUGGING: u32 = 1 << 0;
const ENABLE_VALIDATION: u32 = 1 << 1;
const DISPATCH_RESET: u32 = 1 << 0;
const DISPATCH_NON_ENCODED_ALBEDO: u32 = 1 << 1;

/// `ffxCreateContextDescDenoiser`.
#[repr(C)]
struct Create {
    header: Header,
    version: u32,
    max_render: [u32; 2],
    signals: u32,
    checkerboard_signals: u32,
    flags: u32,
}

/// `ffxDispatchDescDenoiser`.
#[repr(C)]
struct Dispatch {
    header: Header,
    list: *mut c_void,
    linear_depth: Resource,
    motion_vectors: Resource,
    normals: Resource,
    specular_albedo: Resource,
    diffuse_albedo: Resource,
    motion_vector_scale: [f32; 3],
    jitter: [f32; 2],
    camera_position_delta: [f32; 3],
    view: [[f32; 4]; 4],
    projection: [[f32; 4]; 4],
    linear_depth_bounds: [f32; 2],
    render: [u32; 2],
    frame: u32,
    flags: u32,
}

/// `ffxDispatchDescDenoiserIndirectSpecular`, with its `FfxApiDenoiserSignal`.
#[repr(C)]
struct IndirectSpecular {
    header: Header,
    input: Resource,
    output: Resource,
    checkerboard_origin: u32,
}

/// `ffxDispatchDescDenoiserDebugView`.
#[repr(C)]
struct DebugView {
    header: Header,
    output: Resource,
    size: [u32; 2],
    mode: u32,
    viewport: u32,
}

/// `ffxConfigureDescDenoiserKeyValue` and `ffxQueryDescDenoiserGetDefaultKeyValue`.
#[repr(C)]
struct KeyValue {
    header: Header,
    key: u64,
    count: u64,
    data: *mut c_void,
}

/// `ffxConfigureDescGlobalDebug`.
#[repr(C)]
struct GlobalDebug {
    header: Header,
    effect: u64,
    message: Option<unsafe extern "C" fn(u32, *const u16)>,
    level: u32,
}

/// `ffxQueryDescDenoiserGetGPUMemoryUsage`.
#[repr(C)]
struct MemoryQuery {
    header: Header,
    device: *mut c_void,
    max_render: [u32; 2],
    signals: u32,
    checkerboard_signals: u32,
    flags: u32,
    usage: *mut ffx::EffectMemoryUsage,
}

// The headers' layouts on x64.
const _: () = {
    use std::mem::offset_of;
    assert!(size_of::<Create>() == 40);
    assert!(offset_of!(Dispatch, motion_vector_scale) == 264);
    assert!(offset_of!(Dispatch, view) == 296);
    assert!(offset_of!(Dispatch, linear_depth_bounds) == 424);
    assert!(offset_of!(Dispatch, frame) == 440);
    assert!(size_of::<Dispatch>() == 448);
    assert!(size_of::<IndirectSpecular>() == 120);
    assert!(size_of::<DebugView>() == 80);
    assert!(offset_of!(MemoryQuery, usage) == 48 && size_of::<MemoryQuery>() == 56);
};

fn held<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

/// Whether the setting asks for it, read once: it changes with a restart.
pub fn requested() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var("LARP_RAY_REGENERATION").ok().as_deref()))
}

/// What AMD's debug view is asked to show (`LARP_RAY_REGENERATION_DEBUG`): every input at once, or
/// one of its twelve in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Shown {
    Overview,
    Viewport(u32),
}

fn debug_view_from(value: Option<&str>) -> Option<Shown> {
    match value?.trim().to_ascii_lowercase().as_str() {
        "on" | "all" | "overview" => Some(Shown::Overview),
        number => number.parse().ok().filter(|&n| n < 12).map(Shown::Viewport),
    }
}

fn debug_view() -> Option<Shown> {
    static VIEW: OnceLock<Option<Shown>> = OnceLock::new();
    *VIEW.get_or_init(|| debug_view_from(std::env::var("LARP_RAY_REGENERATION_DEBUG").ok().as_deref()))
}

static BROKEN: AtomicBool = AtomicBool::new(false);
static DENOISED: AtomicU64 = AtomicU64::new(0);
/// The first frame of the title's that is no longer after one of AMD's ([`taking`]).
static TAKING_UNTIL: AtomicU64 = AtomicU64::new(0);

/// Gives up for the rest of the run: the title denoises from its next reflections on, and its next
/// frame reset takes back the rays that were asked for this.
pub fn give_up(why: std::fmt::Arguments<'_>) {
    if requested() && !BROKEN.swap(true, Relaxed) {
        #[cfg(test)]
        eprintln!("ray regeneration given up: {why}");
        tracing::warn!("ray regeneration: not used, the title's own reflection denoiser goes on: {why}");
        crate::upscaler::control::request_pt_reset();
    }
}

/// Asked for, with AMD's file there, and nothing has gone wrong yet.
pub fn denoising() -> bool {
    static THERE: OnceLock<bool> = OnceLock::new();
    requested()
        && !BROKEN.load(Relaxed)
        && *THERE.get_or_init(|| match ffx::beside_loader("amd_fidelityfx_denoiser_dx12.dll") {
            Ok(_) => true,
            Err(why) => {
                give_up(format_args!("{why}"));
                false
            }
        })
}

/// AMD's denoiser took the last reflections and nothing says it will not take the next: what the title
/// traces them with ([`crate::rrdecode::frontdoor::opaque_cut_active`]) follows this, so that at most
/// one frame is traced for the other denoiser when they change places.
pub(crate) fn taking() -> bool {
    denoising() && crate::frame::current() < TAKING_UNTIL.load(Relaxed)
}

#[cfg(test)]
pub(crate) fn ready() -> bool {
    denoising() && matches!(&*held(&MAKING), Making::Made(_))
}

/// The jitter of each of the title's two frames being made, as the upscaler is told it.
static JITTER: Mutex<[[f32; 2]; 2]> = Mutex::new([[0.0; 2]; 2]);

pub fn note_jitter(frame: usize, jitter: [f32; 2]) {
    if requested()
        && let Some(of) = held(&JITTER).get_mut(frame)
    {
        *of = jitter;
    }
}

pub(crate) fn jitter_of(frame: usize) -> Option<[f32; 2]> {
    held(&JITTER).get(frame).copied().filter(|jitter| jitter.iter().all(|v| v.is_finite() && v.abs() <= 1.0))
}

pub fn report_exit() {
    if requested() {
        tracing::info!(
            denoised = DENOISED.load(Relaxed),
            gave_up = BROKEN.load(Relaxed),
            "ray regeneration: frames denoised in this run"
        );
    }
}

pub(crate) struct Pass {
    pub(crate) root: ID3D12RootSignature,
    pub(crate) pso: ID3D12PipelineState,
}

struct Passes {
    prepare: Pass,
    finish: Pass,
    mirror: bool,
    show: Pass,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Passes {}
// SAFETY: as above.
unsafe impl Sync for Passes {}

const SOURCE: &str = include_str!("denoiser.hlsl");

fn compile(device: &ID3D12Device, pass: &str, entry: windows::core::PCSTR) -> Result<Pass, String> {
    compile_pass(device, pass, &format!("#define {pass}\n{SOURCE}"), entry)
}

pub(crate) fn compile_pass(device: &ID3D12Device, pass: &str, source: &str, entry: windows::core::PCSTR) -> Result<Pass, String> {
    let code = crate::host::compile(source, entry, s!("cs_5_1")).map_err(|e| format!("{pass}: {e}"))?;
    // SAFETY: the code's own bytes, the root signature inside it; plain creations.
    unsafe {
        let root = device.CreateRootSignature::<ID3D12RootSignature>(0, &code).map_err(|e| format!("{pass}: {e}"))?;
        let desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(&root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        };
        let pso = device.CreateComputePipelineState(&desc).map_err(|e| format!("{pass}: {e}"))?;
        Ok(Pass { root, pso })
    }
}

impl Passes {
    fn new(device: &ID3D12Device, mirror: bool) -> Result<Self, String> {
        Ok(Self {
            prepare: compile(device, "PASS_PREPARE", s!("prepare"))?,
            mirror,
            finish: compile(device, if mirror { "PASS_FINISH\n#define MIRROR_RAW" } else { "PASS_FINISH" }, s!("finish"))?,
            show: compile(device, "PASS_SHOW", s!("show"))?,
        })
    }
}

/// The runtime's messages, the first 50.
unsafe extern "C" fn message(kind: u32, text: *const u16) {
    static SAID: AtomicU64 = AtomicU64::new(0);
    if text.is_null() || SAID.fetch_add(1, Relaxed) >= 50 {
        return;
    }
    // SAFETY: the runtime passes a terminated string, valid for the call.
    let text = unsafe { windows::core::PCWSTR(text).to_string() }.unwrap_or_default();
    let kind = if kind == 0 { "error" } else { "warning" };
    #[cfg(test)]
    eprintln!("AMD's denoiser says ({kind}): {}", text.trim_end());
    tracing::warn!(kind, "ray regeneration: AMD's runtime says: {}", text.trim_end());
}

/// The state our textures are in between passes, which is the one the runtime is told.
const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

const PREPARE_READS: usize = 8;
const PREPARE_VIEWS: usize = PREPARE_READS + 6;
const FINISH_VIEWS: usize = 4;
const VIEWS: usize = PREPARE_VIEWS + FINISH_VIEWS;

/// A shader-visible heap of one recording's own, back in the pool once its list has run.
pub(crate) struct Heap(Option<ID3D12DescriptorHeap>, bool);
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Heap {}

// Only the mirror variant has a fourth SRV in finish.
static HEAPS: [Mutex<Vec<Heap>>; 2] = [const { Mutex::new(Vec::new()) }; 2];

impl Heap {
    pub(crate) fn new(device: &ID3D12Device, mirror: bool) -> Result<Self, String> {
        if let Some(heap) = held(&HEAPS[usize::from(mirror)]).pop() {
            return Ok(heap);
        }
        let desc = D3D12_DESCRIPTOR_HEAP_DESC {
            Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
            NumDescriptors: VIEWS as u32 + u32::from(mirror),
            Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
            NodeMask: 0,
        };
        // SAFETY: a plain creation.
        unsafe { device.CreateDescriptorHeap(&desc) }.map(|heap| Self(Some(heap), mirror)).map_err(|e| format!("no descriptor heap ({e})"))
    }

    pub(crate) fn heap(&self) -> &ID3D12DescriptorHeap {
        self.0.as_ref().expect("held until dropped")
    }
}

impl Drop for Heap {
    fn drop(&mut self) {
        let mut pool = held(&HEAPS[usize::from(self.1)]);
        if self.0.is_some() && pool.len() < 8 {
            pool.push(Self(self.0.take(), self.1));
        }
    }
}

/// A texture as a pass sees it.
#[derive(Clone, Copy)]
pub(crate) struct Seen<'a> {
    pub(crate) texture: &'a ID3D12Resource,
    pub(crate) format: DXGI_FORMAT,
    pub(crate) plane: u32,
}

impl<'a> Seen<'a> {
    pub(crate) fn new(texture: &'a ID3D12Resource, format: DXGI_FORMAT) -> Self {
        Self { texture, format, plane: 0 }
    }
}

/// The plane a view of `format` reads where no texture is bound. A stencil is
/// always the second one: Windows removes the device
/// (`DXGI_ERROR_INVALID_CALL`) for a view of it, even a null one, that names
/// the first.
fn unbound_plane(format: DXGI_FORMAT) -> u32 {
    u32::from(matches!(format, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT | DXGI_FORMAT_X24_TYPELESS_G8_UINT))
}

pub(crate) unsafe fn put_views(
    device: &ID3D12Device,
    heap: &ID3D12DescriptorHeap,
    first: usize,
    reads: &[(Option<Seen<'_>>, DXGI_FORMAT)],
    writes: &[Seen<'_>],
) -> D3D12_GPU_DESCRIPTOR_HANDLE {
    // SAFETY: a heap of this recording's own, with room for every view.
    unsafe {
        let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
        let start = heap.GetCPUDescriptorHandleForHeapStart();
        let at = |i: usize| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + (first + i) * step };
        for (i, &(seen, unbound)) in reads.iter().enumerate() {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: seen.map_or(unbound, |seen| seen.format),
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                    Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, PlaneSlice: seen.map_or_else(|| unbound_plane(unbound), |seen| seen.plane), ..Default::default() },
                },
            };
            device.CreateShaderResourceView(seen.map(|seen| seen.texture), Some(&desc), at(i));
        }
        for (i, seen) in writes.iter().enumerate() {
            let desc = D3D12_UNORDERED_ACCESS_VIEW_DESC {
                Format: seen.format,
                ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
                ..Default::default()
            };
            device.CreateUnorderedAccessView(seen.texture, None::<&ID3D12Resource>, Some(&desc), at(reads.len() + i));
        }
        D3D12_GPU_DESCRIPTOR_HANDLE { ptr: heap.GetGPUDescriptorHandleForHeapStart().ptr + (first * step) as u64 }
    }
}

struct Textures {
    signal: ID3D12Resource,
    denoised: ID3D12Resource,
    /// This frame's and the earlier one's, in turns.
    depth: [ID3D12Resource; 2],
    motion: ID3D12Resource,
    normals: ID3D12Resource,
    albedo: ID3D12Resource,
    debug: Option<ID3D12Resource>,
}

const COLOUR: DXGI_FORMAT = DXGI_FORMAT_R16G16B16A16_FLOAT;

pub(crate) fn texture(device: &ID3D12Device, [w, h]: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> Result<ID3D12Resource, String> {
    let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
        Width: u64::from(w),
        Height: h,
        DepthOrArraySize: 1,
        MipLevels: 1,
        Format: format,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: plain creation into our own out value.
    unsafe { device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made) }
        .map_err(|e| format!("a texture of {w}x{h} could not be made ({e})"))?;
    let made: ID3D12Resource = made.ok_or("a texture could not be made")?;
    crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &made);
    crate::residency::set_resource(device, &made, crate::residency::Priority::Critical);
    Ok(made)
}

/// What was written in unordered access is there for the next to read or write it so.
pub(crate) fn settled() -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_UAV,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 { UAV: Default::default() },
    }
}

/// What the runtime is called for, one frame after another.
struct Running {
    context: ffx::Context,
    frame: u32,
    /// The last frame recorded whole, if the title has denoised none since.
    last: Option<Last>,
    /// What the context was made from, which the runtime may look at until it is destroyed
    /// (`ffx_api.h`, `ffxCreateContext`).
    _made_from: Box<(Create, ffx::BackendDx12, ffx::OverrideVersion)>,
}
// SAFETY: the runtime's handle, used under its lock.
unsafe impl Send for Running {}

struct Last {
    view: View,
    frame: u64,
}

/// AMD's denoiser at a size. Each list that recorded with it holds a share until it has run.
pub(crate) struct Denoiser {
    size: [u32; 2],
    device: ID3D12Device,
    passes: Passes,
    textures: Textures,
    running: Mutex<Running>,
    side: f32,
    /// Let go only after [`Drop::drop`] has destroyed the context: with no
    /// share of it left, the runtime has nothing of this one.
    there: Arc<()>,
}
// SAFETY: D3D12 objects are free-threaded; the runtime's handle is under its lock.
unsafe impl Send for Denoiser {}
// SAFETY: as above.
unsafe impl Sync for Denoiser {}

impl Drop for Denoiser {
    fn drop(&mut self) {
        let Some(api) = ffx::api(ffx::Library::Amd) else { return };
        let running = self.running.get_mut().unwrap_or_else(|e| e.into_inner());
        // SAFETY: a context the runtime made; every list that named it has run.
        let result = unsafe { (api.destroy)(&mut running.context, std::ptr::null()) };
        if result != ffx::OK {
            tracing::warn!(result, "ray regeneration: the context could not be destroyed");
        }
    }
}

/// One frame's inputs. Every texture that is read is in a state for a shader's read outside the pixel
/// stage; the reflections are in unordered access, and are left there.
pub(crate) struct Inputs<'a> {
    /// The resolved radiance, packed as the title packs it: read, and written denoised.
    pub(crate) reflections: &'a ID3D12Resource,
    /// The rays' lengths as the bits of floats, 0 where there is no ray: what `reflections` has there is
    /// not read, and stays.
    pub(crate) metres: Seen<'a>,
    pub(crate) depth: Seen<'a>,
    pub(crate) normal: Seen<'a>,
    pub(crate) stencil: Option<Seen<'a>>,
    pub(crate) specular: Option<Seen<'a>>,
    pub(crate) coat: Option<Seen<'a>>,
    /// From the texel to where it was, in pixels.
    pub(crate) vectors: Option<Seen<'a>>,
}

/// The cameras of a frame and of the one denoised before it.
#[derive(Clone, Copy)]
pub(crate) struct Cameras {
    pub(crate) now: View,
    /// None: history starts anew.
    pub(crate) earlier: Option<View>,
    pub(crate) jitter: [f32; 2],
}

#[repr(C)]
struct Constants {
    clip_to_prev: [[f32; 4]; 4],
    rays: [[f32; 4]; 3],
    size: [f32; 2],
    jitter: [f32; 2],
    vectors_scale: [f32; 2],
    flags: u32,
    sky: f32,
}
const _: () = assert!(size_of::<Constants>() == 36 * 4);

/// The runtime is given the title's own right-handed view space, whose surfaces are at negative depths
/// (`denoising.md`: "signed linear depth"; AMD's sample is right-handed too).
const RIGHT_HANDED: f32 = -1.0;

impl Constants {
    fn new(size: [u32; 2], side: f32, cameras: &Cameras, inputs: &Inputs<'_>) -> Self {
        let view = &cameras.now;
        let ray = |axis: usize, by: f64, last: f32| {
            let [x, y, z] = [0, 1, 2].map(|i| (view.to_world[axis][i] / by) as f32);
            [x, y, z, last]
        };
        let has = |on: bool, bit: u32| u32::from(on) << bit;
        Self {
            clip_to_prev: cameras
                .earlier
                .map_or([[0.0; 4]; 4], |earlier| crate::framegen::single(&view.clip_to_clip_of(&earlier))),
            rays: [
                ray(0, view.to_clip[0][0], view.to_clip[2][2] as f32),
                ray(1, view.to_clip[1][1], view.to_clip[3][2] as f32),
                ray(2, 1.0, side),
            ],
            size: size.map(|n| n as f32),
            jitter: cameras.jitter,
            vectors_scale: [1.0; 2],
            flags: has(inputs.specular.is_some(), 0)
                | has(inputs.coat.is_some(), 1)
                | has(inputs.vectors.is_some(), 2)
                | has(cameras.earlier.is_some(), 3),
            sky: view.far,
        }
    }
}

/// The world to the title's right-handed view space, and that to clip space without jitter: row vectors,
/// rows stored one after another (`ffx_denoiser.h`, `view` and `projection`).
fn matrices(view: &View, side: f32) -> [[[f32; 4]; 4]; 2] {
    let side = f64::from(side);
    let mut world_to_view = view.from_world;
    for row in &mut world_to_view {
        row[2] *= side;
    }
    let mut to_clip = view.to_clip;
    to_clip[2] = to_clip[2].map(|v| v * side);
    [crate::framegen::single(&world_to_view), crate::framegen::single(&to_clip)]
}

impl Denoiser {
    fn set(&self, key: u64, mut value: f32) -> Result<(), String> {
        let api = ffx::api(ffx::Library::Amd).ok_or("no FidelityFX runtime")?;
        let configure = KeyValue { header: Header::new(CONFIGURE_KEY), key, count: 1, data: (&raw mut value).cast() };
        // SAFETY: a context the runtime made and one float, read before the call returns.
        match unsafe { (api.configure)(&mut held(&self.running).context, &configure.header) } {
            ffx::OK => Ok(()),
            code => Err(format!("AMD's denoiser did not take {value} for its setting {key} (FidelityFX {code})")),
        }
    }

    pub(crate) fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Self, String> {
        Self::with(device, size, debug_view().is_some(), false)
    }

    fn with(device: &ID3D12Device, size: [u32; 2], debugging: bool, validation: bool) -> Result<Self, String> {
        let mirror = asked(std::env::var("LARP_RR_MIRROR_RAW").ok().as_deref());
        Self::with_mirror(device, size, debugging, validation, mirror)
    }

    fn with_mirror(device: &ID3D12Device, size: [u32; 2], debugging: bool, validation: bool, mirror: bool) -> Result<Self, String> {
        let api = ffx::load_api(ffx::Library::Amd)?;
        let offered = ffx::versions_for_device(ffx::Library::Amd, CREATE, device);
        if offered.is_empty() {
            return Err("AMD's runtime offers no Ray Regeneration: it needs amd_fidelityfx_denoiser_dx12.dll beside \
                amd_fidelityfx_loader_dx12.dll and a Radeon RX 9000 or later"
                .to_owned());
        }
        let Some((version_id, offer)) = ours(&offered) else {
            return Err(format!("amd_fidelityfx_denoiser_dx12.dll offers {offered:?} and this program is made for 1.2.1"));
        };
        let debug = GlobalDebug {
            header: Header::new(CONFIGURE_GLOBAL_DEBUG),
            effect: EFFECT,
            message: Some(message),
            level: 2 | 1,
        };
        // SAFETY: a description that lives until the call returns; said for the effect, with no context.
        let _ = unsafe { (api.configure)(std::ptr::null_mut(), &debug.header) };
        let passes = Passes::new(device, mirror)?;
        let made = |format, state| texture(device, size, format, state);
        let textures = Textures {
            signal: made(COLOUR, READ)?,
            denoised: made(COLOUR, WRITE)?,
            depth: [made(DXGI_FORMAT_R32_FLOAT, READ)?, made(DXGI_FORMAT_R32_FLOAT, READ)?],
            motion: made(COLOUR, READ)?,
            normals: made(COLOUR, READ)?,
            albedo: made(COLOUR, READ)?,
            debug: if debugging { Some(texture(device, size.map(|n| 2 * n), COLOUR, WRITE)?) } else { None },
        };
        let flags = if debugging { ENABLE_DEBUGGING } else { 0 } | if validation { ENABLE_VALIDATION } else { 0 };
        let create = Create {
            header: Header::new(CREATE),
            version: HEADERS_VERSION,
            max_render: size,
            signals: SIGNAL_INDIRECT_SPECULAR,
            checkerboard_signals: 0,
            flags,
        };
        // Named, or the runtime might make another than the one that was looked at.
        let version = ffx::OverrideVersion { header: Header::new(ffx::OVERRIDE_VERSION), version_id: *version_id };
        let mut made_from = Box::new((create, ffx::backend_for_device(device), version));
        made_from.0.header.next = &raw mut made_from.1.header;
        made_from.1.header.next = &raw mut made_from.2.header;
        let mut context: ffx::Context = std::ptr::null_mut();
        // SAFETY: a chain of descriptions that live until the call returns; no allocation callbacks.
        let result = unsafe { (api.create)(&mut context, &mut made_from.0.header, std::ptr::null()) };
        if result != ffx::OK || context.is_null() {
            return Err(format!("AMD's runtime did not make the denoiser (FidelityFX {result}; it offers {offered:?})"));
        }
        static DEFAULTS: std::sync::Once = std::sync::Once::new();
        DEFAULTS.call_once(|| {
            for (key, name) in [(3, "MAX_RADIANCE"), (4, "RADIANCE_CLIP_STD_K")] {
                let mut value = f32::NAN;
                let mut query = KeyValue { header: Header::new(QUERY_DEFAULT), key, count: 1, data: (&raw mut value).cast() };
                // SAFETY: both keys return one float into caller-owned storage.
                let code = unsafe { (api.query)(&mut context, &mut query.header) };
                if code == ffx::OK && value.is_finite() {
                    tracing::info!("ray regeneration: AMD default {name}={value}");
                } else {
                    tracing::warn!("ray regeneration: AMD default {name} unavailable (FidelityFX {code})");
                }
            }
        });
        let mut usage = ffx::EffectMemoryUsage::default();
        let mut query = MemoryQuery {
            header: Header::new(QUERY_MEMORY),
            device: device.as_raw(),
            max_render: size,
            signals: SIGNAL_INDIRECT_SPECULAR,
            checkerboard_signals: 0,
            flags,
            usage: &mut usage,
        };
        // SAFETY: a context the runtime made; it writes the usage.
        let known = unsafe { (api.query)(&mut context, &mut query.header) } == ffx::OK;
        tracing::info!(
            version = ffx::provider(ffx::Library::Amd, &mut context).as_deref().unwrap_or(offer),
            ?size,
            card_memory_mb = known.then_some(usage.total >> 20),
            "ray regeneration: AMD's denoiser is made"
        );
        let denoiser = Self {
            size,
            device: device.clone(),
            passes,
            textures,
            running: Mutex::new(Running { context, frame: 0, last: None, _made_from: made_from }),
            side: RIGHT_HANDED,
            there: Arc::new(()),
        };
        denoiser.set(DISOCCLUSION_THRESHOLD, SAME_SURFACE)?;
        Ok(denoiser)
    }

    /// Records the denoising of a frame. An error leaves the reflections as they were resolved.
    ///
    /// # Safety
    /// `inputs` are live, of this denoiser's size and in the states [`Inputs`] names; `cmd` is an open
    /// graphics list whose heaps, root signature and pipeline are set again after the call, and `heap`
    /// and this denoiser live until it has run, also after an error.
    unsafe fn record(
        &self,
        running: &mut Running,
        cmd: &ID3D12GraphicsCommandList,
        heap: &Heap,
        inputs: &Inputs<'_>,
        cameras: &Cameras,
    ) -> Result<(), String> {
        let api = ffx::api(ffx::Library::Amd).ok_or("no FidelityFX runtime")?;
        let t = &self.textures;
        let frame = running.frame;
        let [now, earlier] = [frame, frame + 1].map(|n| &t.depth[n as usize % 2]);
        let reset = cameras.earlier.is_none();
        running.frame = frame.wrapping_add(1);
        let constants = Constants::new(self.size, self.side, cameras, inputs);
        let groups = self.size.map(|n| n.div_ceil(8));
        let own = |texture| Seen::new(texture, COLOUR);
        let stencil_format = DXGI_FORMAT_X32_TYPELESS_G8X24_UINT;
        let written = [&t.signal, now, &t.motion, &t.normals, &t.albedo];
        // SAFETY: the caller's textures and our own, each in the state named; a heap of this recording's.
        unsafe {
            let reads = [
                (Some(inputs.metres), DXGI_FORMAT_R32_UINT),
                (Some(inputs.depth), DXGI_FORMAT_R32_FLOAT),
                (Some(inputs.normal), DXGI_FORMAT_R8G8B8A8_UNORM),
                (inputs.stencil, stencil_format),
                (inputs.specular, DXGI_FORMAT_R8G8B8A8_UNORM),
                (inputs.coat, DXGI_FORMAT_B8G8R8A8_UNORM),
                (inputs.vectors, DXGI_FORMAT_R16G16_FLOAT),
                (Some(Seen::new(earlier, DXGI_FORMAT_R32_FLOAT)), DXGI_FORMAT_R32_FLOAT),
            ];
            let reflections = Seen::new(inputs.reflections, DXGI_FORMAT_R32_UINT);
            let writes = [
                reflections,
                own(&t.signal),
                Seen::new(now, DXGI_FORMAT_R32_FLOAT),
                own(&t.motion),
                own(&t.normals),
                own(&t.albedo),
            ];
            let table = put_views(&self.device, heap.heap(), 0, &reads, &writes);
            cmd.ResourceBarrier(&[settled()]);
            cmd.ResourceBarrier(&written.map(|texture| transition(texture, READ, WRITE)));
            cmd.SetDescriptorHeaps(&[Some(heap.heap().clone())]);
            cmd.SetComputeRootSignature(&self.passes.prepare.root);
            cmd.SetPipelineState(&self.passes.prepare.pso);
            cmd.SetComputeRoot32BitConstants(0, (size_of::<Constants>() / 4) as u32, std::ptr::from_ref(&constants).cast(), 0);
            cmd.SetComputeRootDescriptorTable(1, table);
            cmd.Dispatch(groups[0], groups[1], 1);
            cmd.ResourceBarrier(&written.map(|texture| transition(texture, WRITE, READ)));
        }
        let read = |texture| ffx::resource(texture, ffx::STATE_COMPUTE_READ);
        let [view, projection] = matrices(&cameras.now, self.side);
        let position = |view: &View| [0, 1, 2].map(|i| view.to_world[3][i]);
        let moved = cameras.earlier.map_or([0.0; 3], |earlier| {
            let (was, is) = (position(&earlier), position(&cameras.now));
            std::array::from_fn(|i| (was[i] - is[i]) as f32)
        });
        let mut shown = t.debug.as_ref().map(|texture| {
            let (mode, viewport) = match debug_view() {
                Some(Shown::Viewport(n)) => (1, n),
                _ => (0, 0),
            };
            let output = ffx::resource(texture, ffx::STATE_UNORDERED_ACCESS);
            DebugView { header: Header::new(DISPATCH_DEBUG_VIEW), output, size: self.size.map(|n| 2 * n), mode, viewport }
        });
        let mut specular = IndirectSpecular {
            header: Header {
                kind: DISPATCH_INDIRECT_SPECULAR,
                next: shown.as_mut().map_or(std::ptr::null_mut(), |shown| &mut shown.header),
            },
            input: read(&t.signal),
            output: ffx::resource(&t.denoised, ffx::STATE_UNORDERED_ACCESS),
            checkerboard_origin: 0,
        };
        #[cfg_attr(not(test), expect(unused_mut))]
        let mut dispatch = Dispatch {
            header: Header { kind: DISPATCH, next: &mut specular.header },
            list: cmd.as_raw(),
            linear_depth: read(now),
            motion_vectors: read(&t.motion),
            normals: read(&t.normals),
            specular_albedo: read(&t.albedo),
            diffuse_albedo: Resource::NONE,
            motion_vector_scale: [1.0; 3],
            jitter: cameras.jitter,
            camera_position_delta: moved,
            view,
            projection,
            linear_depth_bounds: [0.0, cameras.now.far],
            render: self.size,
            frame,
            flags: DISPATCH_NON_ENCODED_ALBEDO | if reset { DISPATCH_RESET } else { 0 },
        };
        #[cfg(test)]
        tests::CHANGED.with_borrow(|change| change(&mut dispatch));
        // SAFETY: a context the runtime made and a chain of descriptions that live until the call returns.
        let result = unsafe { (api.dispatch)(&mut running.context, &dispatch.header) };
        if result != ffx::OK {
            return Err(format!("AMD's denoiser refused a frame (FidelityFX {result})"));
        }
        // SAFETY: as above.
        unsafe {
            let reads = [
                (Some(own(&t.denoised)), COLOUR),
                (inputs.stencil, stencil_format),
                (Some(inputs.metres), DXGI_FORMAT_R32_UINT),
                (Some(own(&t.normals)), COLOUR),
            ];
            let count = 3 + usize::from(self.passes.mirror);
            let writes = [Seen::new(inputs.reflections, DXGI_FORMAT_R32_UINT)];
            let table = put_views(&self.device, heap.heap(), PREPARE_VIEWS, &reads[..count], &writes);
            cmd.ResourceBarrier(&[transition(&t.denoised, WRITE, READ)]);
            cmd.SetDescriptorHeaps(&[Some(heap.heap().clone())]);
            cmd.SetComputeRootSignature(&self.passes.finish.root);
            cmd.SetPipelineState(&self.passes.finish.pso);
            let constants = [self.size[0], self.size[1], u32::from(self.passes.mirror)];
            cmd.SetComputeRoot32BitConstants(0, if self.passes.mirror { 3 } else { 2 }, constants.as_ptr().cast(), 0);
            cmd.SetComputeRootDescriptorTable(1, table);
            cmd.Dispatch(groups[0], groups[1], 1);
            cmd.ResourceBarrier(&[transition(&t.denoised, READ, WRITE), settled()]);
        }
        static ACTIVE: std::sync::Once = std::sync::Once::new();
        ACTIVE.call_once(|| {
            if self.passes.mirror {
                tracing::info!("ray regeneration: raw mirrors active (LARP_RR_MIRROR_RAW=1)");
            } else {
                tracing::info!("ray regeneration: raw mirrors off");
            }
        });
        Ok(())
    }

    /// Lays AMD's debug view over a picture in unordered access.
    unsafe fn show(&self, cmd: &ID3D12GraphicsCommandList, picture: Seen<'_>, size: [u32; 2]) -> Result<Option<Heap>, String> {
        let Some(debug) = &self.textures.debug else { return Ok(None) };
        let heap = Heap::new(&self.device, false)?;
        // SAFETY: as [`Self::record`].
        unsafe {
            let reads = [
                (Some(Seen::new(debug, COLOUR)), COLOUR),
                (None, DXGI_FORMAT_X32_TYPELESS_G8X24_UINT),
                (None, DXGI_FORMAT_R32_UINT),
            ];
            let table = put_views(&self.device, heap.heap(), 0, &reads, &[picture]);
            cmd.ResourceBarrier(&[settled(), transition(debug, WRITE, READ)]);
            cmd.SetDescriptorHeaps(&[Some(heap.heap().clone())]);
            cmd.SetComputeRootSignature(&self.passes.show.root);
            cmd.SetPipelineState(&self.passes.show.pso);
            cmd.SetComputeRoot32BitConstants(0, 2, size.as_ptr().cast(), 0);
            cmd.SetComputeRootDescriptorTable(1, table);
            cmd.Dispatch(size[0].div_ceil(8), size[1].div_ceil(8), 1);
            cmd.ResourceBarrier(&[transition(debug, READ, WRITE), settled()]);
        }
        Ok(Some(heap))
    }
}

enum Making {
    Nothing,
    Being,
    Made(Arc<Denoiser>),
}

static MAKING: Mutex<Making> = Mutex::new(Making::Nothing);

/// Begins the denoiser for `size` if there is none, with the passes of the resolve before it.
pub(crate) fn warm(size: [u32; 2]) {
    let _ = made_for(size);
}

/// How long a new denoiser waits for the one before it to go.
const MOST_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// Waits until what `there` was a share of is destroyed, `most` at most.
fn gone(there: &std::sync::Weak<()>, most: std::time::Duration) -> bool {
    let started = std::time::Instant::now();
    while there.strong_count() > 0 {
        if started.elapsed() >= most {
            return false;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    true
}

/// The denoiser for `size`; while none is made one is being made aside, and the title denoises.
fn made_for(size: [u32; 2]) -> Option<Arc<Denoiser>> {
    if !denoising() || ffx::device_removed() {
        return None;
    }
    let mut making = held(&MAKING);
    match &*making {
        Making::Made(denoiser) if denoiser.size == size => return Some(denoiser.clone()),
        Making::Being => return None,
        _ => {}
    }
    let device = crate::host::host()?.device.clone();
    let mut before = None;
    if let Making::Made(old) = std::mem::replace(&mut *making, Making::Being) {
        before = Some(Arc::downgrade(&old.there));
        crate::host::retire(old);
    }
    let spawned = std::thread::Builder::new().name("larp-ray-regeneration".into()).spawn(move || {
        // The old one is destroyed on the thread that sees its last list
        // finish. Not while this one is made: two calls into the runtime at
        // once are not promised to be safe, and the card would hold both.
        if let Some(there) = before
            && !gone(&there, MOST_WAIT)
        {
            tracing::warn!("ray regeneration: the denoiser of the earlier size is still in use; the new one is made beside it");
        }
        // The resolve before it and the history's clearing are made here too.
        crate::rrdecode::frontdoor::prewarm_pipelines(&device);
        let made = if crate::rrdecode::frontdoor::pipelines_made() {
            Denoiser::new(&device, size)
        } else {
            Err("the passes that resolve the rays could not be made".to_owned())
        };
        let mut making = held(&MAKING);
        *making = match made {
            // Given up meanwhile: no list has named it.
            Ok(_) if BROKEN.load(Relaxed) => Making::Nothing,
            Ok(denoiser) => Making::Made(Arc::new(denoiser)),
            Err(why) => {
                give_up(format_args!("{why}"));
                Making::Nothing
            }
        };
    });
    if let Err(error) = spawned {
        *making = Making::Nothing;
        give_up(format_args!("no thread to make it on ({error})"));
    }
    None
}

/// History starts anew at the next frame: the title denoised one itself, cleared its own or made its
/// textures again. After giving up, what AMD's took of the card goes back too.
pub fn forget() {
    if !requested() {
        return;
    }
    let made = {
        let mut making = held(&MAKING);
        match &*making {
            Making::Made(denoiser) => {
                let denoiser = denoiser.clone();
                if BROKEN.load(Relaxed) {
                    *making = Making::Nothing;
                }
                Some(denoiser)
            }
            _ => None,
        }
    };
    let Some(denoiser) = made else {
        TAKING_UNTIL.store(0, Relaxed);
        return;
    };
    {
        // Together, or a frame being recorded would say again that it was ours.
        let mut running = held(&denoiser.running);
        running.last = None;
        TAKING_UNTIL.store(0, Relaxed);
    }
    if BROKEN.load(Relaxed) {
        crate::host::retire(denoiser);
    }
}

/// What a frame of the title's needs to be denoised, all of it there before anything is recorded.
pub(crate) struct Job {
    denoiser: Arc<Denoiser>,
    heap: Heap,
    view: View,
    jitter: [f32; 2],
}

/// Readies a frame for the denoiser; None: the title denoises this one.
pub(crate) fn take(size: [u32; 2], view: View, jitter: [f32; 2]) -> Option<Job> {
    let denoiser = made_for(size)?;
    let heap = Heap::new(&denoiser.device, denoiser.passes.mirror).inspect_err(|why| give_up(format_args!("{why}"))).ok()?;
    Some(Job { denoiser, heap, view, jitter })
}

/// A frame being recorded: until it is dropped no other is, so the one it follows is the one the
/// context recorded last.
pub(crate) struct Frame<'a> {
    job: &'a Job,
    running: MutexGuard<'a, Running>,
    earlier: Option<View>,
    number: u64,
}

impl Job {
    /// None: another frame was refused since this one was readied, and the context is not used again.
    pub(crate) fn begin(&self) -> Option<Frame<'_>> {
        let mut running = held(&self.denoiser.running);
        if !denoising() {
            return None;
        }
        let number = crate::frame::current();
        let earlier = running
            .last
            .take()
            .filter(|last| number.wrapping_sub(last.frame) <= 2)
            .map(|last| last.view)
            .filter(|earlier| self.view.continues(earlier));
        Some(Frame { job: self, running, earlier, number })
    }

    /// What the list that recorded the frame, whole or not, holds until it has run, and what it says
    /// when it is sent to the card.
    pub(crate) fn hold(self) -> (Held, impl FnOnce(crate::host::QueueFence) + Send + 'static) {
        let sent = Arc::new(AtomicBool::new(false));
        let held = Held { denoiser: self.denoiser, _heap: self.heap, sent: sent.clone() };
        (held, move |signal| sent.store(signal.value != 0, Relaxed))
    }
}

pub(crate) struct Held {
    denoiser: Arc<Denoiser>,
    _heap: Heap,
    sent: Arc<AtomicBool>,
}

impl Drop for Held {
    /// A list the title threw away: the context counted a frame the card never saw.
    fn drop(&mut self) {
        if !self.sent.load(Relaxed) {
            held(&self.denoiser.running).last = None;
        }
    }
}

impl Frame<'_> {
    /// Nothing of an earlier frame belongs in this one: a cut, or the first of ours.
    pub(crate) fn starts_anew(&self) -> bool {
        self.earlier.is_none()
    }

    /// Records the frame. After an error, said here, the title's own denoiser is to be run, for good.
    ///
    /// # Safety
    /// As [`Denoiser::record`]; the list holds [`Job::hold`] whatever the result.
    pub(crate) unsafe fn record(mut self, cmd: &ID3D12GraphicsCommandList, inputs: &Inputs<'_>) -> Result<(), String> {
        let Job { denoiser, heap, view, jitter } = self.job;
        let cameras = Cameras { now: *view, earlier: self.earlier, jitter: *jitter };
        // SAFETY: the caller's.
        let recorded = unsafe { denoiser.record(&mut self.running, cmd, heap, inputs, &cameras) };
        #[cfg(test)]
        let recorded = if tests::REFUSES.get() { Err("a test's refusal".to_owned()) } else { recorded };
        // Before another frame can begin.
        recorded.inspect_err(|why| give_up(format_args!("{why}")))?;
        self.running.last = Some(Last { view: *view, frame: self.number });
        TAKING_UNTIL.store(self.number + 3, Relaxed);
        DENOISED.fetch_add(1, Relaxed);
        Ok(())
    }
}

/// Whether AMD's debug view is asked for, which goes over the upscaled picture.
pub(crate) fn shows_debug_view() -> bool {
    denoising() && debug_view().is_some()
}

/// Lays the debug view over `picture`, in unordered access; the returned hold lives until the list has run.
///
/// # Safety
/// As [`Denoiser::record`].
pub(crate) unsafe fn show_debug_view(
    cmd: &ID3D12GraphicsCommandList,
    picture: &ID3D12Resource,
    size: [u32; 2],
) -> Option<Box<dyn std::any::Any + Send>> {
    let denoiser = match &*held(&MAKING) {
        Making::Made(denoiser) => denoiser.clone(),
        _ => return None,
    };
    // Its texture holds nothing before the first frame.
    if held(&denoiser.running).frame == 0 {
        return None;
    }
    // SAFETY: the caller's live texture.
    let format = match unsafe { picture.GetDesc() }.Format {
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        DXGI_FORMAT_R10G10B10A2_TYPELESS => DXGI_FORMAT_R10G10B10A2_UNORM,
        other => other,
    };
    // SAFETY: the caller's.
    let heap = unsafe { denoiser.show(cmd, Seen::new(picture, format), size) }.ok()??;
    Some(Box::new((heap, denoiser)))
}

/// Asked for, whatever the environment says, with a denoiser made for `size`.
#[cfg(test)]
pub(crate) fn made_for_test(device: &ID3D12Device, size: [u32; 2]) {
    let denoiser = Denoiser::with(device, size, false, true).unwrap();
    *held(&MAKING) = Making::Made(Arc::new(denoiser));
}

#[cfg(test)]
#[path = "denoiser_tests.rs"]
pub(crate) mod tests;
