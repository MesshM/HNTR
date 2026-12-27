//! Sharpening of the upscaled picture, one strength for whichever upscaler
//! answers the title's (the layer's settings, [`ask`]). FSR sharpens with its
//! own RCAS, given the strength in its dispatch (`crate::fsr`); XeSS has none
//! of its own, so a FidelityFX CAS pass of ours (`cas/CAS_Main.hlsl`) runs on
//! its output, in the title's list where the dispatch stands. With the
//! title's own upscaler nothing is sharpened. Off by default.
//!
//! CAS reads one texture and writes another: the output's first subresource
//! is copied into a texture of ours and written back from it. A failure is
//! said once and gives the pass up for the run.

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::Interface;

use crate::barriers::{ACCESS_COPY_DEST, ACCESS_COPY_SOURCE, LAYOUT_COMMON, LAYOUT_UNORDERED_ACCESS};
use crate::host::HostList;

/// The strength asked for, 0 (off) to 1, as an `f32`'s bits.
static ASKED: AtomicU32 = AtomicU32::new(0);

/// Asks for a strength, 0 (off) to 1; taken at the next dispatch.
pub fn ask(strength: f64) {
    let s = if strength.is_finite() { strength.clamp(0.0, 1.0) as f32 } else { 0.0 };
    ASKED.store(s.to_bits(), Relaxed);
}

/// The strength asked for, 0 (off) to 1.
pub fn strength() -> f32 {
    f32::from_bits(ASKED.load(Relaxed))
}

fn enabled_strength(strength: f32) -> Option<f32> {
    (strength.is_finite() && strength > 0.0).then(|| strength.min(1.0))
}

/// Which post-upscale compute sharpener runs when `strength() > 0.0`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum Mode {
    /// AMD FidelityFX Contrast Adaptive Sharpening (CAS; default).
    Cas = 0,
}

impl Mode {
    fn label(self) -> &'static str {
        match self {
            Mode::Cas => "FidelityFX CAS",
        }
    }
}

/// Sentinel for `MODE_STATE` before startup environment variables are resolved.
const MODE_UNSET: u8 = u8::MAX;
static MODE_STATE: AtomicU8 = AtomicU8::new(MODE_UNSET);
static DEFAULT_MODE: OnceLock<Mode> = OnceLock::new();

fn parse_mode_name(value: &str) -> Option<Mode> {
    match value.trim().to_ascii_lowercase().as_str() {
        "cas" | "fidelityfx" | "ffx" | "default" | "auto" => Some(Mode::Cas),
        _ => None,
    }
}

#[doc(hidden)]
pub fn resolve_mode(sharpen_mode: Option<&str>) -> Mode {
    sharpen_mode.and_then(parse_mode_name).unwrap_or(Mode::Cas)
}

fn default_mode() -> Mode {
    *DEFAULT_MODE.get_or_init(|| {
        resolve_mode(std::env::var("LARP_SHARPEN_MODE").ok().as_deref())
    })
}

/// Current post-upscale sharpening mode (`Mode::Cas` by default unless `LARP_SHARPEN_MODE` names another
/// or it is switched via [`set_mode`]).
pub fn mode() -> Mode {
    let raw = MODE_STATE.load(Relaxed);
    match raw {
        0 => Mode::Cas,
        _ => {
            let def = default_mode();
            let _ = MODE_STATE.compare_exchange(MODE_UNSET, def as u8, Relaxed, Relaxed);
            def
        }
    }
}

/// Switches the post-upscale sharpening backend at runtime; taken at the next dispatch.
pub fn set_mode(mode: Mode) {
    let _ = default_mode();
    MODE_STATE.store(mode as u8, Relaxed);
}

/// Sets the post-upscale sharpening backend by name (`"cas"`), or resets to startup default on `None`.
pub fn ask_mode(name: Option<&str>) {
    let def = default_mode();
    let next = match name {
        Some(n) => parse_mode_name(n).unwrap_or(def),
        None => def,
    };
    MODE_STATE.store(next as u8, Relaxed);
}

const CAS_MAIN: &str = include_str!("cas/CAS_Main.hlsl");

/// FidelityFX CAS compute thread-group size (`[numthreads(8, 8, 1)]`).
const CAS_BLOCK: u32 = 8;

/// Views in our heap, used as a ring: a pass writes two (our texture's
/// shader view, the output's unordered access view), which last until its
/// list has run.
const VIEWS: u32 = 64;

/// The first subresource, as a barrier's range.
const FIRST: [u32; 6] = [0; 6];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Scope {
    Shared,
    Backend(Mode),
}

struct Failures {
    shared: OnceLock<String>,
    backends: [OnceLock<String>; 1],
}

impl Failures {
    const fn new() -> Self {
        Self { shared: OnceLock::new(), backends: [OnceLock::new()] }
    }

    fn give_up(&self, scope: Scope, why: String) -> bool {
        match scope {
            Scope::Shared => self.shared.set(why).is_ok(),
            Scope::Backend(mode) => self.backends[mode as usize].set(why).is_ok(),
        }
    }

    fn blocking(&self, mode: Mode) -> Option<&str> {
        self.shared.get().or_else(|| self.backends[mode as usize].get()).map(String::as_str)
    }
}

static FAILURES: Failures = Failures::new();
/// The frame of the last upscaler evaluation ([`record`]; 0: none yet) and
/// whether it was HDR.
static LAST_PASS: AtomicU64 = AtomicU64::new(0);
static HDR: AtomicBool = AtomicBool::new(false);
/// Passes recorded since the last report; copies of the output made since
/// the start.
static PASSES: AtomicU64 = AtomicU64::new(0);
static MADE: AtomicU64 = AtomicU64::new(0);

fn give_up(scope: Scope, why: String) {
    if FAILURES.give_up(scope, why.clone()) {
        match scope {
            Scope::Shared => {
                tracing::warn!("sharpening: given up for the run; the picture is not sharpened: {why}");
            }
            Scope::Backend(mode) => tracing::warn!(
                "sharpening: {} given up for the run; the picture is not sharpened by it: {why}",
                mode.label()
            ),
        }
    }
}

/// `CasConfig` root constants for `cas/CAS_Main.hlsl` (`register(b0)`).
#[repr(C)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct CasConfig {
    width: u32,
    height: u32,
    sharpness: f32,
    hdr_mode: u32,
}

const CAS_CONSTANTS: u32 = (size_of::<CasConfig>() / 4) as u32;
const _: () = assert!(CAS_CONSTANTS == 4);

fn cas_config(sharpness: f32, width: u32, height: u32, hdr: bool) -> CasConfig {
    CasConfig {
        width,
        height,
        sharpness: if sharpness.is_finite() { sharpness.clamp(0.0, 1.0) } else { 0.0 },
        hdr_mode: u32::from(hdr),
    }
}

fn cas_source(hdr: bool) -> String {
    format!("#define CAS_HDR_MODE {}\n{CAS_MAIN}", u8::from(hdr))
}

/// What the pass records with: the heap of its views, the root signature,
/// a pipeline for each mode (SDR, linear HDR; made at its first pass, None
/// if it could not be), and our texture.
struct Pass {
    views: ID3D12DescriptorHeap,
    cpu: usize,
    gpu: u64,
    step: u32,
    next: AtomicU32,
    backends: [Backend; 1],
    copy: Mutex<Option<Scratch>>,
}

#[derive(Clone)]
struct Scratch {
    texture: ID3D12Resource,
    desc: D3D12_RESOURCE_DESC,
}

pub(crate) fn prewarm(hdr: bool) -> bool {
    let mode = mode();
    if strength() <= 0.0 || FAILURES.blocking(mode).is_some() {
        return false;
    }
    let Some(host) = crate::host::host_if_initialized() else { return false };
    pass(&host.device).and_then(|p| p.backends[mode as usize].ready(&host.device, mode, hdr)).is_some()
}

pub(crate) fn prewarm_in_background(hdr: bool) {
    static STARTED: [AtomicBool; 2] = [AtomicBool::new(false), AtomicBool::new(false)];
    if strength() <= 0.0 || STARTED[usize::from(hdr)].swap(true, Relaxed) {
        return;
    }
    let spawned = std::thread::Builder::new().name("larp-sharpen-prewarm".into()).spawn(move || {
        let began = std::time::Instant::now();
        let ready = prewarm(hdr);
        tracing::info!(ready, hdr, ms = began.elapsed().as_millis() as u64, "sharpening: pipeline prepared ahead of the first pass");
    });
    if spawned.is_err() {
        STARTED[usize::from(hdr)].store(false, Relaxed);
    }
}

// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

fn pass(device: &ID3D12Device) -> Option<&'static Pass> {
    static PASS: OnceLock<Option<Pass>> = OnceLock::new();
    PASS.get_or_init(|| Pass::new(device).map_err(|e| give_up(Scope::Shared, format!("its heap ({e})"))).ok())
        .as_ref()
}

struct Backend {
    root: OnceLock<Option<ID3D12RootSignature>>,
    pipelines: [OnceLock<Option<ID3D12PipelineState>>; 2],
}

impl Backend {
    const fn new() -> Self {
        Self { root: OnceLock::new(), pipelines: [OnceLock::new(), OnceLock::new()] }
    }

    fn ready(
        &self,
        device: &ID3D12Device,
        mode: Mode,
        hdr: bool,
    ) -> Option<(&ID3D12RootSignature, &ID3D12PipelineState)> {
        let root = self
            .root
            .get_or_init(|| {
                let made = root_signature(device, mode);
                made.map_err(|e| give_up(Scope::Backend(mode), format!("its root signature ({e})"))).ok()
            })
            .as_ref()?;
        let pipeline = self.pipelines[usize::from(hdr)]
            .get_or_init(|| {
                let made = make(device, root, mode, hdr);
                made.map_err(|e| give_up(Scope::Backend(mode), format!("its pipeline, HDR {hdr} ({e})"))).ok()
            })
            .as_ref()?;
        Some((root, pipeline))
    }
}

fn root_signature_blob(mode: Mode) -> windows::core::Result<windows::Win32::Graphics::Direct3D::ID3DBlob> {
    let range = |kind, at| D3D12_DESCRIPTOR_RANGE {
        RangeType: kind,
        NumDescriptors: 1,
        BaseShaderRegister: 0,
        RegisterSpace: 0,
        OffsetInDescriptorsFromTableStart: at,
    };
    // t0, then u0.
    let ranges = [range(D3D12_DESCRIPTOR_RANGE_TYPE_SRV, 0), range(D3D12_DESCRIPTOR_RANGE_TYPE_UAV, 1)];
    let constants = match mode {
        Mode::Cas => CAS_CONSTANTS,
    };
    let params = [
        crate::host::root_param_constants(0, constants),
        D3D12_ROOT_PARAMETER {
            ParameterType: D3D12_ROOT_PARAMETER_TYPE_DESCRIPTOR_TABLE,
            Anonymous: D3D12_ROOT_PARAMETER_0 {
                DescriptorTable: D3D12_ROOT_DESCRIPTOR_TABLE {
                    NumDescriptorRanges: ranges.len() as u32,
                    pDescriptorRanges: ranges.as_ptr(),
                },
            },
            ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
        },
    ];
    let desc = D3D12_ROOT_SIGNATURE_DESC {
        NumParameters: params.len() as u32,
        pParameters: params.as_ptr(),
        NumStaticSamplers: 0,
        pStaticSamplers: std::ptr::null(),
        Flags: D3D12_ROOT_SIGNATURE_FLAG_NONE,
    };
    let mut blob: Option<windows::Win32::Graphics::Direct3D::ID3DBlob> = None;
    // SAFETY: the description points at the live parameters, ranges and
    // sampler; the blob's bytes are used before it is dropped; plain
    // heap creation and queries.
    unsafe { D3D12SerializeRootSignature(&desc, D3D_ROOT_SIGNATURE_VERSION_1, &mut blob, None)? };
    blob.ok_or_else(windows::core::Error::empty)
}

fn root_signature(device: &ID3D12Device, mode: Mode) -> windows::core::Result<ID3D12RootSignature> {
    let blob = root_signature_blob(mode)?;
    unsafe {
        let bytes = std::slice::from_raw_parts(blob.GetBufferPointer().cast::<u8>(), blob.GetBufferSize());
        device.CreateRootSignature(0, bytes)
    }
}

fn make(
    device: &ID3D12Device,
    root: &ID3D12RootSignature,
    mode: Mode,
    hdr: bool,
) -> windows::core::Result<ID3D12PipelineState> {
    use windows::core::s;
    let text = match mode {
        Mode::Cas => cas_source(hdr),
    };
    let code = crate::host::compile(&text, s!("main"), s!("cs_5_1"))?;
    // SAFETY: the description points at the live code and root
    // signature through the call.
    unsafe {
        device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
            pRootSignature: std::mem::transmute_copy(root),
            CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
            ..Default::default()
        })
    }
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Pass> {
        let kind = D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV;
        unsafe {
            let views: ID3D12DescriptorHeap = device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: kind,
                NumDescriptors: VIEWS,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?;
            Ok(Pass {
                cpu: views.GetCPUDescriptorHandleForHeapStart().ptr,
                gpu: views.GetGPUDescriptorHandleForHeapStart().ptr,
                step: device.GetDescriptorHandleIncrementSize(kind),
                views,
                next: AtomicU32::new(0),
                backends: [Backend::new()],
                copy: Mutex::new(None),
            })
        }
    }

    fn write_views(
        &self,
        device: &ID3D12Device,
        slot: u32,
        input: &ID3D12Resource,
        output: &ID3D12Resource,
        format: DXGI_FORMAT,
    ) {
        let cpu = |at: u32| D3D12_CPU_DESCRIPTOR_HANDLE { ptr: self.cpu + ((slot + at) * self.step) as usize };
        let read = D3D12_SHADER_RESOURCE_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
            Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
            Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 {
                Texture2D: D3D12_TEX2D_SRV { MostDetailedMip: 0, MipLevels: 1, ..Default::default() },
            },
        };
        let write = D3D12_UNORDERED_ACCESS_VIEW_DESC {
            Format: format,
            ViewDimension: D3D12_UAV_DIMENSION_TEXTURE2D,
            Anonymous: D3D12_UNORDERED_ACCESS_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_UAV { MipSlice: 0, PlaneSlice: 0 } },
        };
        unsafe {
            device.CreateShaderResourceView(input, Some(&read), cpu(0));
            device.CreateUnorderedAccessView(output, None::<&ID3D12Resource>, Some(&write), cpu(1));
        }
        crate::shows::wrote(cpu(0), Some(input), "as sharpener's view of its input");
        crate::shows::wrote(cpu(1), Some(output), "as sharpener's view of the upscaled picture");
    }

    fn input(&self, device: &ID3D12Device, desc: &D3D12_RESOURCE_DESC, hdr: bool, mode: Mode) -> Option<Scratch> {
        let mut copy = self.copy.lock().unwrap_or_else(|e| e.into_inner());
        if desc.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || desc.DepthOrArraySize != 1 || desc.SampleDesc.Count != 1 {
            give_up(Scope::Shared, format!("the output is no plain 2D texture ({desc:?})"));
            return None;
        }
        if let Some(c) = copy.as_ref() {
            let d = c.desc;
            if (d.Width, d.Height, d.Format) == (desc.Width, desc.Height, desc.Format) {
                return Some(c.clone());
            }
        }
        if !usable(device, desc.Format) {
            give_up(
                Scope::Shared,
                format!("the output's format {} cannot be sampled and stored by shaders on this host", desc.Format.0),
            );
            return None;
        }
        let made_desc = D3D12_RESOURCE_DESC {
            MipLevels: 1,
            Alignment: 0,
            Layout: D3D12_TEXTURE_LAYOUT_UNKNOWN,
            Flags: D3D12_RESOURCE_FLAG_NONE,
            ..*desc
        };
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let mut made: Option<ID3D12Resource> = None;
        // SAFETY: plain creation of a texture with a valid description.
        let created = unsafe {
            device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &made_desc, D3D12_RESOURCE_STATE_COMMON, None, &mut made)
        };
        let made = match created.and_then(|()| made.ok_or_else(windows::core::Error::empty)) {
            Ok(made) => made,
            Err(result) => {
                give_up(
                    Scope::Shared,
                    format!("a copy of the output ({}x{}, format {}: {result:?})", desc.Width, desc.Height, desc.Format.0),
                );
                return None;
            }
        };
        crate::hostmem::committed(crate::hostmem::Pool::Sharpen, &heap, &made);
        crate::residency::set_resource(device, &made, crate::residency::Priority::Critical);
        MADE.fetch_add(1, Relaxed);
        tracing::info!(
            size = format_args!("{}x{}", desc.Width, desc.Height),
            format = desc.Format.0,
            mode = if hdr { "linear HDR" } else { "SDR" },
            strength = strength(),
            "sharpening: {} on the picture; its input made for the output's size and format",
            mode.label()
        );
        let input = Scratch { texture: made, desc: made_desc };
        *copy = Some(input.clone());
        Some(input)
    }
}

/// Whether shaders on the host can sample `format` and store to it through
/// a typed unordered access view.
fn usable(device: &ID3D12Device, format: DXGI_FORMAT) -> bool {
    let mut support = D3D12_FEATURE_DATA_FORMAT_SUPPORT { Format: format, ..Default::default() };
    // SAFETY: a plain query into a struct of its size.
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_FORMAT_SUPPORT, (&raw mut support).cast(), size_of_val(&support) as u32)
    };
    asked.is_ok()
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_SHADER_SAMPLE.0 != 0
        && support.Support1.0 & D3D12_FORMAT_SUPPORT1_TYPED_UNORDERED_ACCESS_VIEW.0 != 0
        && support.Support2.0 & D3D12_FORMAT_SUPPORT2_UAV_TYPED_STORE.0 != 0
}

struct Prepared {
    device: &'static ID3D12Device,
    pass: &'static Pass,
    mode: Mode,
    root: &'static ID3D12RootSignature,
    pipeline: &'static ID3D12PipelineState,
    input: Scratch,
    desc: D3D12_RESOURCE_DESC,
    strength: f32,
}

pub(crate) struct Output {
    title: *mut c_void,
    hdr: bool,
    prepared: Option<Prepared>,
}

pub(crate) fn prepare(list: &HostList, title: *mut c_void, hdr: bool) -> Output {
    prepare_with_strength(list, title, hdr, strength())
}

/// Prepares post-upscale sharpening with the explicit strength from a PC frame.
pub(crate) fn prepare_with_strength(
    list: &HostList,
    title: *mut c_void,
    hdr: bool,
    strength: f32,
) -> Output {
    let prepared = (|| {
        let strength = enabled_strength(strength)?;
        let mode = mode();
        if FAILURES.blocking(mode).is_some() {
            return None;
        }
        let output = unsafe { ID3D12Resource::from_raw_borrowed(&title) }?;
        let host = crate::host::host()?;
        let device = &host.device;
        let pass = pass(device)?;
        let (root, pipeline) = pass.backends[mode as usize].ready(device, mode, hdr)?;
        // SAFETY: a live resource.
        let desc = unsafe { output.GetDesc() };
        let input = pass.input(device, &desc, hdr, mode)?;
        list.keep(&input.texture);
        Some(Prepared { device, pass, mode, root, pipeline, input, desc, strength })
    })();
    Output { title, hdr, prepared }
}

pub(crate) fn record(list: &HostList, state: &mut crate::draw::State, target: Output) {
    LAST_PASS.store(crate::frame::current().max(1), Relaxed);
    HDR.store(target.hdr, Relaxed);
    let Output { title, hdr, prepared } = target;
    let Some(Prepared { device, pass, mode, root, pipeline, input, desc, strength }) = prepared else { return };
    let Some(output) = (unsafe { ID3D12Resource::from_raw_borrowed(&title) }) else { return };
    let copy = input.texture;
    let (width, height) = (desc.Width as u32, desc.Height);
    let cas_constants = cas_config(strength, width, height, hdr);
    let slot = pass.next.fetch_add(1, Relaxed) % (VIEWS / 2) * 2;
    let location = |texture: &ID3D12Resource| D3D12_TEXTURE_COPY_LOCATION {
        // SAFETY: a borrowed pointer the location never releases.
        pResource: unsafe { std::mem::transmute_copy(texture) },
        Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
        Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
    };
    match mode {
        Mode::Cas => crate::cardzones::own(list, "layer: FidelityFX CAS sharpening of the picture"),
    }
    #[cfg(feature = "diagnostics")]
    list.note_op(|| match mode {
        Mode::Nis => format!("NIS sharpening (ours)").to_owned(),
        Mode::Cas => "FidelityFX CAS sharpening (ours)".to_owned(),
    });
    let l = list.list();
    // SAFETY: an open list; slots of our heap; the output, live, and our
    // texture, which the list keeps; our heap, root signature and pipeline,
    // live as long as the process; constants of the root signature's count.
    list.foreign(|| unsafe {
        pass.write_views(device, slot, &copy, output, desc.Format);
            let [output_there, output_back] =
                crate::barriers::around(output, FIRST, LAYOUT_UNORDERED_ACCESS, ACCESS_COPY_SOURCE);
            let [copy_there, copy_back] = crate::barriers::around(&copy, FIRST, LAYOUT_COMMON, ACCESS_COPY_DEST);
            crate::barriers::record_textures_q(l, &[output_there, copy_there], list.is_compute());
            l.CopyTextureRegion(&location(&copy), 0, 0, 0, &location(output), None);
            crate::barriers::record_textures_q(l, &[output_back, copy_back], list.is_compute());
        l.SetDescriptorHeaps(&[Some(pass.views.clone())]);
        let table = D3D12_GPU_DESCRIPTOR_HANDLE { ptr: pass.gpu + u64::from(slot * pass.step) };
        l.SetComputeRootSignature(root);
        l.SetPipelineState(pipeline);
        let (backend, block) = match mode {
            Mode::Cas => {
                l.SetComputeRoot32BitConstants(0, CAS_CONSTANTS, (&raw const cas_constants).cast(), 0);
                ("cas", CAS_BLOCK)
            }
        };
        l.SetComputeRootDescriptorTable(1, table);
        let dims = [width, height];
        crate::mini_pix::record_upscaler(list, backend, dims, dims, || {
            l.Dispatch(width.div_ceil(block), height.div_ceil(block), 1);
        });
    });
    state.after_foreign(list);
    PASSES.fetch_add(1, Relaxed);
}

/// For the settings menu: which sharpener runs, or why none.
pub fn status() -> String {
    if strength() <= 0.0 {
        return larp_core::i18n::text("status.sharpen_off").to_owned();
    }
    let active_mode = mode();
    if let Some(why) = FAILURES.blocking(active_mode) {
        return match active_mode {
            Mode::Cas => format!("FidelityFX CAS failed ({why})"),
        };
    }
    match crate::upscaling::upscaler() {
        crate::upscaling::XESS if LAST_PASS.load(Relaxed) != 0 => {
            let range = if HDR.load(Relaxed) {
                larp_core::i18n::text("status.sharpen_mode_hdr")
            } else {
                "SDR"
            };
            match active_mode {
                Mode::Cas => format!("FidelityFX CAS ({range})"),
            }
        }
        crate::upscaling::XESS => "FidelityFX CAS (XeSS)".to_owned(),
        crate::upscaling::FSR => larp_core::i18n::text("status.sharpen_fsr").to_owned(),
        _ => larp_core::i18n::text("status.sharpen_title_unsupported").to_owned(),
    }
}

/// The report's line (diagnostics builds), once a pass was recorded.
#[cfg(feature = "diagnostics")]
pub(crate) fn report(frames: f64) {
    if LAST_PASS.load(Relaxed) == 0 {
        return;
    }
    tracing::debug!(
        "  sharpening ({} on the picture) per frame: {:.2} passes, strength {:.2}; \
         since the start {} inputs made{}",
        mode().label(),
        PASSES.swap(0, Relaxed) as f64 / frames,
        strength(),
        MADE.load(Relaxed),
        FAILURES.blocking(mode()).map_or(String::new(), |why| format!("; given up: {why}")),
    );
}

#[cfg(test)]
mod tests {
    use windows::core::s;

    #[test]
    fn post_upscale_sharpening_skips_disabled_strength() {
        for disabled in [0.0, -0.0, -0.25, f32::NAN, f32::INFINITY] {
            assert_eq!(super::enabled_strength(disabled), None);
        }
        assert_eq!(super::enabled_strength(0.5), Some(0.5));
        assert_eq!(super::enabled_strength(2.0), Some(1.0));
    }

    const FP16_MAX: f32 = 65504.0;

    #[test]
    fn sharpen_views_do_not_hold_the_output() {
        use super::Pass;
        use windows::Win32::Graphics::Direct3D12::*;
        use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_SAMPLE_DESC};

        let device = crate::fsr::test_pc_device().expect("D3D12 adapter for the sharpening refcount probe");
        let pass = Pass::new(&device).unwrap();
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: 32,
            Height: 32,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: DXGI_FORMAT_R16G16B16A16_FLOAT,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS,
            ..Default::default()
        };
        let make_texture = || {
            let mut texture: Option<ID3D12Resource> = None;
            unsafe {
                device.CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    D3D12_RESOURCE_STATE_COMMON,
                    None,
                    &mut texture,
                )
            }.unwrap();
            texture.unwrap()
        };

        let input = make_texture();
        let output = make_texture();
        assert_eq!(crate::host::references(&output), 1);
        pass.write_views(&device, 0, &input, &output, desc.Format);
        assert_eq!(crate::host::references(&output), 1, "sharpening retained the title output");
    }

    #[test]
    fn cas_shaders_compile_for_sdr_and_hdr() {
        for hdr in [false, true] {
            let src = super::cas_source(hdr);
            let bytecode = crate::host::compile(&src, s!("main"), s!("cs_5_1"))
                .unwrap_or_else(|e| panic!("CAS cs_5_1 compile failed (hdr={hdr}): {e}"));
            assert!(!bytecode.is_empty(), "empty CAS bytecode (hdr={hdr})");
        }
    }

    #[test]
    fn cas_runtime_mode_switch_and_config_packing() {
        use super::{Mode, ask_mode, cas_config, mode, set_mode};
        let prev = mode();
        set_mode(Mode::Cas);
        assert_eq!(mode(), Mode::Cas);
        ask_mode(Some("cas"));
        assert_eq!(mode(), Mode::Cas);
        ask_mode(None);
        assert_eq!(mode(), super::default_mode());
        set_mode(prev);

        let cfg = cas_config(0.65, 3840, 2160, true);
        assert_eq!((cfg.width, cfg.height, cfg.hdr_mode), (3840, 2160, 1));
        assert!((cfg.sharpness - 0.65).abs() < 1e-6);
        assert_eq!(cas_config(f32::NAN, 1920, 1080, false).sharpness, 0.0);
        assert_eq!(cas_config(2.5, 1920, 1080, false).sharpness, 1.0);
    }

    #[test]
    fn cas_hdr_compress_expand_is_monotonic_finite_and_invertible() {
        const CAS_HDR_U_MAX: f32 = 0.9961081;
        let compress = |c: f32| -> f32 {
            let s = c.max(0.0).sqrt();
            s / (1.0 + s)
        };
        let expand = |u: f32| -> f32 {
            let cl = u.clamp(0.0, CAS_HDR_U_MAX);
            let s = cl / (1.0 - cl).max(1e-4);
            (s * s).min(FP16_MAX)
        };
        let mut last_u = -1.0_f32;
        for &c in &[0.0_f32, 0.01, 0.18, 1.0, 10.0, 100.0, 1000.0, 10000.0, FP16_MAX] {
            let u = compress(c);
            assert!(u.is_finite() && (0.0..=1.0).contains(&u), "c={c} u={u}");
            assert!(u > last_u, "non-monotonic at c={c}: {u} <= {last_u}");
            last_u = u;
            let back = expand(u);
            assert!(back.is_finite() && (0.0..=FP16_MAX).contains(&back));
            let rel_err = if c > 1.0 { (back - c).abs() / c } else { (back - c).abs() };
            assert!(rel_err < 1e-3, "round-trip mismatch c={c} -> u={u} -> back={back}");
        }
        assert_eq!(expand(1.5), FP16_MAX);
        assert_eq!(expand(-0.5), 0.0);
    }
}
