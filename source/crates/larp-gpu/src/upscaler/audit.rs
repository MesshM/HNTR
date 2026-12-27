//! What the title really gives its upscaler, measured on the card (`LARP_FSR_AUDIT=1`; off, nothing
//! is made or recorded). Everything still in the world moves on the screen by the camera alone, so the
//! depth and the cameras of two frames say what its motion vectors have to be: from the texel to where
//! it was, in render pixels (`super-resolution-upscaler.md`, "Providing motion vectors"). One line in
//! two seconds says how many of the vectors are that, how many would be with another sign or unit, and
//! the rest of what the dispatch names.

use std::sync::{Arc, Mutex, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{ObjectConfig, TitleFrame, held};
use crate::framegen::View;
use crate::host::{HostList, QueueFence};

const EVERY: u32 = 80;
const WORDS: usize = 16;
const BYTES: u64 = (WORDS * 4) as u64;
const SLOTS: usize = 4;

const SOURCE: &str = r#"
#define RS "RootConstants(num32BitConstants=22, b0), UAV(u0), DescriptorTable(SRV(t0, numDescriptors=2))"
cbuffer Constants : register(b0) {
    row_major float4x4 clip_to_prev;
    float2 size;
    float2 jitter;
    float2 scale;
};
Texture2D<float> depth_in : register(t0);
Texture2D<float2> vectors_in : register(t1);
RWByteAddressBuffer sums : register(u0);

void add(uint word, int value) { sums.InterlockedAdd(word * 4u, asuint(value)); }

bool same(float2 vector_px, float2 camera_px) {
    return length(vector_px - camera_px) <= max(0.35, 0.05 * length(camera_px));
}

[RootSignature(RS)]
[numthreads(8, 8, 1)]
void audit(uint3 id : SV_DispatchThreadID) {
    uint2 p = id.xy * 8u + 4u;
    if (any(p >= uint2(size))) return;
    float depth = depth_in[p];
    float2 stored = vectors_in[p];
    if (!isfinite(depth) || !all(isfinite(stored))) { add(12, 1); return; }
    if (depth <= 0.0) { add(11, 1); return; }
    uint ignored;
    sums.InterlockedMin(13 * 4, asuint(depth), ignored);
    sums.InterlockedMax(14 * 4, asuint(depth), ignored);
    float2 ndc = ((float2(p) + 0.5 - jitter) / size * 2.0 - 1.0) * float2(1.0, -1.0);
    float4 before = mul(float4(ndc, depth, 1.0), clip_to_prev);
    if (!all(isfinite(before)) || before.w <= 1e-6) return;
    float2 camera = (before.xy / before.w - ndc) * size * float2(0.5, -0.5);
    float2 given = stored * scale;
    add(0, 1);
    if (all(given == 0.0)) add(10, 1);
    if (length(camera) < 0.5 || any(abs(camera) > 32.0)) return;
    add(15, 1);
    float2 held = clamp(given, -32.0, 32.0);
    add(1, int(round(camera.x * camera.x * 8.0)));
    add(2, int(round(camera.x * held.x * 8.0)));
    add(3, int(round(camera.y * camera.y * 8.0)));
    add(4, int(round(camera.y * held.y * 8.0)));
    if (same(given, camera)) add(5, 1);
    if (same(-given, camera)) add(6, 1);
    if (same(given * size, camera)) add(7, 1);
    if (same(-given * size, camera)) add(8, 1);
    if (same(given * size * float2(0.5, -0.5), camera)) add(9, 1);
}
"#;

pub(crate) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| asked(std::env::var("LARP_FSR_AUDIT").ok().as_deref()))
}

fn asked(value: Option<&str>) -> bool {
    value.is_some_and(|v| matches!(v.trim().to_ascii_lowercase().as_str(), "1" | "on" | "true" | "yes"))
}

#[derive(Clone, Copy, Debug, PartialEq)]
struct Sums([u32; WORDS]);

const EMPTY: Sums = Sums({
    let mut words = [0; WORDS];
    words[13] = u32::MAX;
    words
});

impl Sums {
    fn share(self, word: usize) -> f32 {
        100.0 * self.0[word] as f32 / self.0[15].max(1) as f32
    }

    /// How long the vectors are against the camera's, each way: 1 where they are right.
    fn fit(self) -> [f32; 2] {
        [1, 3].map(|at| {
            let [square, product] = [at, at + 1].map(|i| self.0[i].cast_signed() as f32);
            if square > 0.0 { product / square } else { f32::NAN }
        })
    }

    fn verdict(self) -> &'static str {
        const ENOUGH: f32 = 60.0;
        if self.0[15] < 256 {
            return "the camera hardly moves; nothing to compare";
        }
        let names = [
            (5, "the motion vectors are the camera's: right sign and unit"),
            (6, "WRONG: the motion vectors have the other sign"),
            (7, "WRONG: the motion vectors are in UV, not in pixels"),
            (8, "WRONG: the motion vectors are in UV with the other sign"),
            (9, "WRONG: the motion vectors are in NDC, not in pixels"),
        ];
        names
            .into_iter()
            .find(|&(word, _)| self.share(word) >= ENOUGH)
            .map_or("most motion vectors are none of the camera's (a scene that moves, or a wrong input)", |(_, name)| name)
    }
}

struct Pass {
    root: ID3D12RootSignature,
    pso: ID3D12PipelineState,
    step: usize,
    zeros: ID3D12Resource,
}
// SAFETY: D3D12 objects are free-threaded.
unsafe impl Send for Pass {}
// SAFETY: as above.
unsafe impl Sync for Pass {}

struct Slot {
    heap: ID3D12DescriptorHeap,
    sums: ID3D12Resource,
    back: ID3D12Resource,
    signal: OnceLock<QueueFence>,
}
// SAFETY: as above; the readback is mapped only once its list has run.
unsafe impl Send for Slot {}
// SAFETY: as above.
unsafe impl Sync for Slot {}

fn buffer(device: &ID3D12Device, heap: D3D12_HEAP_TYPE, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
    let own = heap == D3D12_HEAP_TYPE_DEFAULT;
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: BYTES,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if own { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: plain creation into our own out value.
    unsafe {
        device.CreateCommittedResource(
            &D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() },
            D3D12_HEAP_FLAG_NONE,
            &desc,
            state,
            None,
            &mut made,
        )?;
    }
    made.ok_or_else(|| windows::core::Error::from(windows::Win32::Foundation::E_FAIL))
}

impl Pass {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        let code = crate::host::compile(SOURCE, s!("audit"), s!("cs_5_1"))?;
        // SAFETY: the code's own bytes, the root signature inside it; plain creations.
        unsafe {
            let root = device.CreateRootSignature::<ID3D12RootSignature>(0, &code)?;
            let pso = device.CreateComputePipelineState(&D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: std::mem::transmute_copy(&root),
                CS: D3D12_SHADER_BYTECODE { pShaderBytecode: code.as_ptr().cast(), BytecodeLength: code.len() },
                ..Default::default()
            })?;
            let zeros = buffer(device, D3D12_HEAP_TYPE_UPLOAD, D3D12_RESOURCE_STATE_GENERIC_READ)?;
            let mut mapped = std::ptr::null_mut();
            zeros.Map(0, None, Some(&mut mapped))?;
            mapped.cast::<[u32; WORDS]>().write_unaligned(EMPTY.0);
            zeros.Unmap(0, None);
            let step = device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV) as usize;
            Ok(Self { root, pso, step, zeros })
        }
    }
}

impl Slot {
    fn new(device: &ID3D12Device) -> windows::core::Result<Self> {
        // SAFETY: a plain creation.
        let heap = unsafe {
            device.CreateDescriptorHeap(&D3D12_DESCRIPTOR_HEAP_DESC {
                Type: D3D12_DESCRIPTOR_HEAP_TYPE_CBV_SRV_UAV,
                NumDescriptors: 2,
                Flags: D3D12_DESCRIPTOR_HEAP_FLAG_SHADER_VISIBLE,
                NodeMask: 0,
            })?
        };
        Ok(Self {
            heap,
            sums: buffer(device, D3D12_HEAP_TYPE_DEFAULT, D3D12_RESOURCE_STATE_COMMON)?,
            back: buffer(device, D3D12_HEAP_TYPE_READBACK, D3D12_RESOURCE_STATE_COPY_DEST)?,
            signal: OnceLock::new(),
        })
    }

    fn sums(&self) -> Option<Sums> {
        let mut mapped = std::ptr::null_mut();
        // SAFETY: the copy into the readback has run.
        unsafe {
            self.back.Map(0, None, Some(&mut mapped)).ok()?;
            let words = mapped.cast::<[u32; WORDS]>().read_unaligned();
            self.back.Unmap(0, Some(&D3D12_RANGE::default()));
            Some(Sums(words))
        }
    }
}

fn read_format(format: DXGI_FORMAT) -> DXGI_FORMAT {
    match format {
        DXGI_FORMAT_R32G8X24_TYPELESS | DXGI_FORMAT_D32_FLOAT_S8X24_UINT => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
        DXGI_FORMAT_R32_TYPELESS | DXGI_FORMAT_D32_FLOAT => DXGI_FORMAT_R32_FLOAT,
        DXGI_FORMAT_R24G8_TYPELESS | DXGI_FORMAT_D24_UNORM_S8_UINT => DXGI_FORMAT_R24_UNORM_X8_TYPELESS,
        DXGI_FORMAT_R16_TYPELESS | DXGI_FORMAT_D16_UNORM => DXGI_FORMAT_R16_UNORM,
        DXGI_FORMAT_R16G16_TYPELESS => DXGI_FORMAT_R16G16_FLOAT,
        DXGI_FORMAT_R16G16B16A16_TYPELESS => DXGI_FORMAT_R16G16B16A16_FLOAT,
        other => other,
    }
}

#[repr(C)]
struct Constants {
    clip_to_prev: [[f32; 4]; 4],
    size: [f32; 2],
    jitter: [f32; 2],
    scale: [f32; 2],
}

/// Both textures are read in the state of a shader's read outside the pixel stage.
fn record(
    device: &ID3D12Device,
    cmd: &ID3D12GraphicsCommandList,
    pass: &Pass,
    slot: &Slot,
    [depth, vectors]: [&ID3D12Resource; 2],
    constants: &Constants,
) {
    use crate::host::transition;
    // SAFETY: a slot no list still to run names, and textures the caller keeps.
    unsafe {
        let start = slot.heap.GetCPUDescriptorHandleForHeapStart();
        for (i, texture) in [depth, vectors].into_iter().enumerate() {
            let desc = D3D12_SHADER_RESOURCE_VIEW_DESC {
                Format: read_format(texture.GetDesc().Format),
                ViewDimension: D3D12_SRV_DIMENSION_TEXTURE2D,
                Shader4ComponentMapping: D3D12_DEFAULT_SHADER_4_COMPONENT_MAPPING,
                Anonymous: D3D12_SHADER_RESOURCE_VIEW_DESC_0 { Texture2D: D3D12_TEX2D_SRV { MipLevels: 1, ..Default::default() } },
            };
            device.CreateShaderResourceView(texture, Some(&desc), D3D12_CPU_DESCRIPTOR_HANDLE { ptr: start.ptr + i * pass.step });
        }
        let (common, to, uav, from) = (
            D3D12_RESOURCE_STATE_COMMON,
            D3D12_RESOURCE_STATE_COPY_DEST,
            D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            D3D12_RESOURCE_STATE_COPY_SOURCE,
        );
        cmd.ResourceBarrier(&[transition(&slot.sums, common, to)]);
        cmd.CopyBufferRegion(&slot.sums, 0, &pass.zeros, 0, BYTES);
        cmd.ResourceBarrier(&[transition(&slot.sums, to, uav)]);
        cmd.SetDescriptorHeaps(&[Some(slot.heap.clone())]);
        cmd.SetComputeRootSignature(&pass.root);
        cmd.SetPipelineState(&pass.pso);
        cmd.SetComputeRoot32BitConstants(0, (size_of::<Constants>() / 4) as u32, std::ptr::from_ref(constants).cast(), 0);
        cmd.SetComputeRootUnorderedAccessView(1, slot.sums.GetGPUVirtualAddress());
        cmd.SetComputeRootDescriptorTable(2, slot.heap.GetGPUDescriptorHandleForHeapStart());
        let [w, h] = constants.size.map(|v| (v as u32).div_ceil(64));
        cmd.Dispatch(w, h, 1);
        cmd.ResourceBarrier(&[transition(&slot.sums, uav, from)]);
        cmd.CopyBufferRegion(&slot.back, 0, &slot.sums, 0, BYTES);
        cmd.ResourceBarrier(&[transition(&slot.sums, from, common)]);
    }
}

struct Audit {
    pass: Pass,
    slots: [Arc<Slot>; SLOTS],
    earlier: Option<View>,
    frames: u32,
    resets: u32,
    jitter: [f32; 4],
}

fn made() -> Option<&'static Mutex<Audit>> {
    static AUDIT: OnceLock<Option<Mutex<Audit>>> = OnceLock::new();
    AUDIT
        .get_or_init(|| {
            let device = &crate::host::host()?.device;
            let make = || -> windows::core::Result<Audit> {
                let slots = [Slot::new(device)?, Slot::new(device)?, Slot::new(device)?, Slot::new(device)?].map(Arc::new);
                Ok(Audit { pass: Pass::new(device)?, slots, earlier: None, frames: 0, resets: 0, jitter: NO_JITTER })
            };
            make().inspect_err(|error| tracing::warn!(%error, "FSR audit: not made")).ok().map(Mutex::new)
        })
        .as_ref()
}

const NO_JITTER: [f32; 4] = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];

/// Measures one frame's inputs on the title's list, after its upscaler, and logs what an earlier one was.
pub(super) fn frame(list: &HostList, [depth, vectors]: [&ID3D12Resource; 2], frame: &TitleFrame, config: &ObjectConfig) {
    let (Some(host), Some(audit)) = (crate::host::host(), made()) else { return };
    let mut audit = held(audit);
    let view = frame
        .camera
        .as_ref()
        .and_then(|camera| View::of_parts(camera, [frame.near, frame.far], frame.vfov_rad, config.depth_inverted));
    let [x, y] = frame.jitter;
    let [least_x, least_y, most_x, most_y] = audit.jitter;
    audit.jitter = [least_x.min(x), least_y.min(y), most_x.max(x), most_y.max(y)];
    audit.resets += u32::from(frame.reset);
    audit.frames += 1;
    for slot in &mut audit.slots {
        let Some(slot) = Arc::get_mut(slot) else { continue };
        if slot.signal.get().is_some_and(|signal| signal.is_complete()) {
            slot.signal.take();
            if let Some(sums) = slot.sums() {
                said(sums);
            }
        }
    }
    let earlier = std::mem::replace(&mut audit.earlier, view);
    if !audit.frames.is_multiple_of(EVERY) {
        return;
    }
    // SAFETY: live textures.
    let formats = [depth, vectors].map(|t| unsafe { t.GetDesc() }.Format.0);
    tracing::info!(
        jitter_from_to = ?audit.jitter,
        resets = audit.resets,
        frame_ms = frame.frame_ms,
        pre_exposure = frame.pre_exposure,
        exposure_texture = frame.exposure != 0,
        sharpness = crate::sharpen::strength(),
        planes = ?[frame.near, frame.far],
        vfov_rad = frame.vfov_rad,
        depth_and_vectors_formats = ?formats,
        camera = view.is_some(),
        hdr10_nits = ?crate::hdr::display_info(),
        ?config,
        "FSR audit: the dispatch, over the last {EVERY} frames"
    );
    audit.jitter = NO_JITTER;
    audit.resets = 0;
    let (Some(view), Some(earlier), false) = (view, earlier, frame.reset) else { return };
    let Some(slot) = audit.slots.iter().find(|slot| Arc::strong_count(slot) == 1 && slot.signal.get().is_none()).cloned() else {
        return;
    };
    let constants = Constants {
        clip_to_prev: crate::framegen::single(&view.clip_to_clip_of(&earlier)),
        size: frame.render.map(|n| n as f32),
        jitter: frame.jitter,
        scale: frame.vectors_scale,
    };
    record(&host.device, list.list(), &audit.pass, &slot, [depth, vectors], &constants);
    list.after_signal(move |signal| {
        if signal.value != 0 {
            let _ = slot.signal.set(signal);
        }
    });
}

fn said(sums: Sums) {
    let words = sums.0;
    let verdict = sums.verdict();
    tracing::info!(
        fit = ?sums.fit(),
        same_percent = sums.share(5),
        other_sign_percent = sums.share(6),
        uv_percent = sums.share(7),
        ndc_percent = sums.share(9),
        compared = words[15],
        texels = words[0],
        at_rest = words[10],
        sky = words[11],
        not_finite = words[12],
        depth_from_to = ?[words[13], words[14]].map(f32::from_bits),
        "FSR audit: {verdict}"
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sums(words: [(usize, u32); 2]) -> Sums {
        let mut sums = EMPTY;
        sums.0[15] = 1000;
        for (at, value) in words {
            sums.0[at] = value;
        }
        sums
    }

    #[test]
    fn the_verdict_names_the_unit_and_sign_most_vectors_have() {
        assert!(sums([(5, 900), (6, 0)]).verdict().contains("right sign and unit"));
        assert!(sums([(5, 10), (6, 900)]).verdict().contains("other sign"));
        assert!(sums([(5, 10), (7, 900)]).verdict().contains("in UV, not in pixels"));
        assert!(sums([(5, 10), (9, 900)]).verdict().contains("NDC"));
        assert!(sums([(5, 300), (6, 200)]).verdict().contains("none of the camera's"));
        assert!(sums([(5, 200), (15, 200)]).verdict().contains("hardly moves"));
        let backwards = sums([(1, 800), (2, (-800i32).cast_unsigned())]);
        assert_eq!(backwards.fit()[0], -1.0);
        assert!(backwards.fit()[1].is_nan());
        assert!(asked(Some(" ON ")) && !asked(Some("0")) && !asked(None));
    }

    #[test]
    #[ignore = "needs AMD's runtime in LARP_FSR_PATH"]
    fn the_camera_s_own_motion_is_told_from_every_other_on_the_card() {
        use crate::ffx_card::{READ, floats, halves};
        const SIZE: [u32; 2] = [320, 180];
        let card = crate::ffx_card::Card::new();
        let camera = |yaw: f32, x: f32| {
            let (s, c) = yaw.sin_cos();
            crate::framegen::Camera {
                matrix: [[c, 0.0, -s, 0.0], [0.0, 1.0, 0.0, 0.0], [s, 0.0, c, 0.0], [x, 3.0, -7.0, 1.0]],
                near: 0.15,
                far: 10000.0,
                fov_degrees: 50.0,
                aspect: 16.0 / 9.0,
            }
        };
        let view = |camera: crate::framegen::Camera| View::of_parts(&camera, [0.15, 10000.0], 50f32.to_radians(), true).unwrap();
        let (now, before) = (view(camera(0.31, 5000.2)), view(camera(0.30, 5000.0)));
        let to_prev = now.clip_to_clip_of(&before);
        let jitter = [0.25, -0.4];
        let metres = |x: u32, y: u32| 5.0 + f64::from(x % 40) + 0.2 * f64::from(y);
        let texels = || (0..SIZE[1]).flat_map(|y| (0..SIZE[0]).map(move |x| (x, y)));
        let depth_of = |x, y| now.to_clip[2][2] + now.to_clip[3][2] / metres(x, y);
        let pixels = |x: u32, y: u32| {
            let [w, h] = SIZE.map(f64::from);
            let ndc = [
                (f64::from(x) + 0.5 - f64::from(jitter[0])) / w * 2.0 - 1.0,
                1.0 - (f64::from(y) + 0.5 - f64::from(jitter[1])) / h * 2.0,
            ];
            let at = [ndc[0], ndc[1], depth_of(x, y), 1.0];
            let clip: [f64; 4] = std::array::from_fn(|j| (0..4).map(|i| at[i] * to_prev[i][j]).sum());
            [(clip[0] / clip[3] - ndc[0]) * w * 0.5, -(clip[1] / clip[3] - ndc[1]) * h * 0.5].map(|v| v as f32)
        };
        let depth = card.texture(SIZE, DXGI_FORMAT_R32_FLOAT, READ);
        card.fill(&depth, READ, &floats(texels().map(|(x, y)| depth_of(x, y) as f32)));
        let pass = Pass::new(&card.device).unwrap();
        let measured = |change: fn([f32; 2]) -> [f32; 2]| {
            let vectors = card.texture(SIZE, DXGI_FORMAT_R16G16_FLOAT, READ);
            card.fill(&vectors, READ, &halves(texels().flat_map(|(x, y)| change(pixels(x, y)))));
            let slot = Slot::new(&card.device).unwrap();
            let constants = Constants {
                clip_to_prev: crate::framegen::single(&to_prev),
                size: SIZE.map(|n| n as f32),
                jitter,
                scale: [1.0; 2],
            };
            card.run(|cmd| record(&card.device, cmd, &pass, &slot, [&depth, &vectors], &constants));
            slot.sums().unwrap()
        };
        let right = measured(|v| v);
        assert!(right.verdict().contains("right sign and unit"), "{right:?}");
        assert!(right.fit().iter().all(|fit| (fit - 1.0).abs() < 0.02), "{:?}", right.fit());
        assert!(measured(|[x, y]| [-x, -y]).verdict().contains("other sign"));
        assert!(measured(|[x, y]| [x / 320.0, y / 180.0]).verdict().contains("in UV, not in pixels"));
        assert!(measured(|[x, y]| [x / 160.0, -y / 90.0]).verdict().contains("NDC"));
        assert_eq!(measured(|_| [0.0; 2]).0[10], right.0[0]);
    }
}
