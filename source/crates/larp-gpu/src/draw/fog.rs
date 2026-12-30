//! Darner's D3D12 port of PengVIn fog, adapted to HNTR's bindless lists.
use std::sync::{Arc, Mutex, Once, OnceLock};

use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;
use windows::core::s;

use super::{HostList, HostPipeline, State};
use crate::denoiser::{self, Heap, Pass, Seen};
use crate::{barriers, descriptor, resource::HostTexture};

const LIGHT: DXGI_FORMAT = DXGI_FORMAT_R32_UINT;
const CLEAR: DXGI_FORMAT = DXGI_FORMAT_R10G10B10A2_UNORM;
const DEPTH: DXGI_FORMAT = DXGI_FORMAT_R32_FLOAT;

#[inline]
pub(super) fn when_enabled(on: bool, record: impl FnOnce()) {
    if on {
        record();
    }
}

#[inline]
pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| crate::perf_flags::flag_on_default_off(std::env::var_os("LARP_FOG_SMOOTH").as_deref()))
}

// Only the current picture. The last tile pass has one extra entry before it.
fn rows(hash: &str) -> Option<[u32; 3]> {
    match hash {
        "db967f7b25eba39a" | "e1a4af1d3785a7ab" => Some([21, 24, 14]),
        "982f3cccd5c04294" => Some([22, 25, 15]),
        _ => None,
    }
}

struct Picture {
    textures: [Arc<HostTexture>; 3],
    layouts: [u32; 2],
    size: [u32; 2],
}

impl State {
    fn fog_picture(&self, list: &HostList, p: &HostPipeline, rows: [u32; 3]) -> Option<Picture> {
        let meta = p.pc_meta.as_deref()?;
        let get = |row: u32, format: DXGI_FORMAT, write: bool| {
            let view = self.compute_view(meta, 1, row)?;
            let resolved = descriptor::host::texture_use(&view)?;
            let words = match resolved.placed.as_deref().unwrap_or(&view) {
                descriptor::View::Unordered(_, _, Some(w)) if write && w[1] == D3D12_UAV_DIMENSION_TEXTURE2D.0 as u32 && w[2] == 0 => w,
                descriptor::View::Shader(_, Some(w)) if !write && w[1] == D3D12_SRV_DIMENSION_TEXTURE2D.0 as u32 && w[4] == 0 => w,
                _ => return None,
            };
            let copy = resolved.side.copy?;
            let d = copy.desc();
            let typeless = match format {
                DXGI_FORMAT_R10G10B10A2_UNORM => DXGI_FORMAT_R10G10B10A2_TYPELESS,
                _ => DXGI_FORMAT_R32_TYPELESS,
            };
            if words[0] != format.0 as u32 || (d.Format != format && d.Format != typeless)
                || d.Dimension != D3D12_RESOURCE_DIMENSION_TEXTURE2D || d.DepthOrArraySize != 1 || d.SampleDesc.Count != 1
                || d.Flags.contains(D3D12_RESOURCE_FLAG_DENY_SHADER_RESOURCE)
                || (write && !d.Flags.contains(D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS))
                || resolved.side.twin.is_some() || !list.names(&copy.texture)
            {
                return None;
            }
            Some(copy)
        };
        let textures = [get(rows[0], LIGHT, true)?, get(rows[1], CLEAR, true)?, get(rows[2], DEPTH, false)?];
        let size = |t: &Arc<HostTexture>| [t.desc().Width as u32, t.desc().Height];
        let extent = size(&textures[0]);
        if textures.iter().any(|t| size(t) != extent) || textures[0].texture == textures[2].texture {
            return None;
        }
        // The producer just used these views. Respect queue-specific layouts in this list.
        let layout = |i: usize, initial, access| {
            list.layout_from(&textures[i], 0, Some(initial)).filter(|&l| barriers::holds_on_queue(l, access, list.is_compute()))
        };
        layout(2usize, barriers::LAYOUT_SHADER_RESOURCE, barriers::ACCESS_SHADER_RESOURCE)?;
        let uav = |i| layout(i, barriers::LAYOUT_UNORDERED_ACCESS, barriers::ACCESS_UNORDERED_ACCESS);
        let layouts = [uav(0)?, uav(1)?];
        Some(Picture { textures, layouts, size: extent })
    }

    pub(super) fn after_fog(&mut self, list: &HostList, p: &HostPipeline) {
        let Some(rows) = p.stages.first().and_then(|stage| rows(&stage.shader.hash)) else { return };
        let Some(picture) = self.fog_picture(list, p, rows) else {
            static MISSED: Once = Once::new();
            MISSED.call_once(|| tracing::warn!("fog smoothing skipped: unexpected views or layouts"));
            return;
        };
        let Some(host) = crate::host::host() else { return };
        let device = &host.device;
        let job = match Job::new(device, picture.size) {
            Ok(job) => job,
            Err(why) => {
                static FAILED: Once = Once::new();
                FAILED.call_once(|| tracing::warn!("fog smoothing skipped: {why}"));
                return;
            }
        };
        crate::cardzones::own(list, "layer: fog smoothing");
        job.record(device, list.list(), picture.textures.each_ref().map(|t| &t.texture), picture.layouts, list.is_compute());
        list.hold(Box::new(job));
        self.after_foreign(list);
        static ACTIVE: Once = Once::new();
        ACTIVE.call_once(|| tracing::info!("fog smoothing active (LARP_FOG_SMOOTH=1)"));
    }
}

struct Scratch {
    size: [u32; 2],
    pair: [ID3D12Resource; 2],
}

struct Program(Pass);
// SAFETY: immutable D3D12 objects are free-threaded.
unsafe impl Send for Program {}
unsafe impl Sync for Program {}
unsafe impl Send for Scratch {}

static FREE: Mutex<Vec<Scratch>> = Mutex::new(Vec::new());

struct Job {
    heap: Heap,
    scratch: Option<Scratch>,
    program: &'static Program,
}

impl Drop for Job {
    fn drop(&mut self) {
        let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
        if free.len() < 8 && let Some(pair) = self.scratch.take() {
            free.push(pair);
        }
    }
}

impl Job {
    fn new(device: &ID3D12Device, size: [u32; 2]) -> Result<Self, String> {
        static PROGRAM: OnceLock<Result<Program, String>> = OnceLock::new();
        let program = PROGRAM.get_or_init(|| {
            denoiser::compile_pass(device, "fog", include_str!("fog_even.hlsl"), s!("main")).map(Program)
        }).as_ref().map_err(Clone::clone)?;
        let heap = Heap::new(device, false)?;
        let cached = {
            let mut free = FREE.lock().unwrap_or_else(|e| e.into_inner());
            free.retain(|s| s.size == size);
            free.pop()
        };
        let scratch = match cached {
            Some(s) => s,
            None => {
                let make = |format| denoiser::texture(device, size, format, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
                Scratch { size, pair: [make(LIGHT)?, make(CLEAR)?] }
            }
        };
        Ok(Self { heap, scratch: Some(scratch), program })
    }

    fn record(&self, device: &ID3D12Device, cmd: &ID3D12GraphicsCommandList, [light, clear, depth]: [&ID3D12Resource; 3], layouts: [u32; 2], compute: bool) {
        let scratch = self.scratch.as_ref().unwrap();
        let pass = &self.program.0;
        let [x, y] = scratch.size.map(|n| n.div_ceil(8));
        let heap = self.heap.heap();
        let current = [Seen::new(light, LIGHT), Seen::new(clear, CLEAR)];
        let temp = [Seen::new(&scratch.pair[0], LIGHT), Seen::new(&scratch.pair[1], CLEAR)];
        let [a, b] = [0, 1].map(|i| barriers::around_on_queue(
            current[i].texture, [0, 1, 0, 1, 0, 1], layouts[i], barriers::ACCESS_SHADER_RESOURCE, compute, barriers::SYNC_COMPUTE_SHADING,
        ));
        let [a_in, a_out] = a;
        let [b_in, b_out] = b;
        let write = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let turn = |from, to| scratch.pair.each_ref().map(|t| crate::host::transition(t, from, to));
        // SAFETY: independent descriptor ranges for both passes. The list pins the job and title resources.
        unsafe {
            let run = |first, along: [u32; 2], input: [Seen<'_>; 2], output: [Seen<'_>; 2]| {
                let reads = [(Some(input[0]), LIGHT), (Some(input[1]), CLEAR), (Some(Seen::new(depth, DEPTH)), DEPTH)];
                let table = denoiser::put_views(device, heap, first, &reads, &output);
                cmd.SetComputeRoot32BitConstants(0, 2, along.as_ptr().cast(), 0);
                cmd.SetComputeRootDescriptorTable(1, table);
                cmd.Dispatch(x, y, 1);
            };
            barriers::record_textures_q(cmd, &[a_in, b_in], compute);
            cmd.SetDescriptorHeaps(&[Some(heap.clone())]);
            cmd.SetComputeRootSignature(&pass.root);
            cmd.SetPipelineState(&pass.pso);
            run(0, [1, 0], current, temp);
            cmd.ResourceBarrier(&turn(write, read));
            barriers::record_textures_q(cmd, &[a_out, b_out], compute);
            run(5, [0, 1], temp, current);
            cmd.ResourceBarrier(&turn(read, write));
            cmd.ResourceBarrier(&[denoiser::settled()]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn off_never_enters_resource_creation() {
        for value in [None, Some("0"), Some("off"), Some("false")] {
            let on = crate::perf_flags::flag_on_default_off(value.map(std::ffi::OsStr::new));
            when_enabled(on, || panic!("entered the fog pass"));
        }
    }

    #[test]
    fn only_the_final_reconstruction_writes_the_current_pair() {
        assert_eq!(rows("db967f7b25eba39a"), Some([21, 24, 14]));
        assert_eq!(rows("e1a4af1d3785a7ab"), Some([21, 24, 14]));
        assert_eq!(rows("982f3cccd5c04294"), Some([22, 25, 15]));
        assert_eq!(rows("9a33a94e28209a2f"), None);
    }

    #[test]
    #[ignore = "needs D3D12 and LARP_FSR_PATH for the card harness"]
    fn fog_filters_both_axes_without_crossing_depth_or_moving_confidence_on_the_card() {
        let card = crate::ffx_card::Card::new();
        let size = [13, 11];
        let write = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;
        let read = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let light = card.texture(size, LIGHT, write);
        let clear = card.texture(size, CLEAR, write);
        let depth = card.texture(size, DEPTH, read);
        let bytes = |pixel: fn(u32, u32) -> u32| {
            (0..143).flat_map(|i| pixel(i % 13, i / 13).to_le_bytes()).collect::<Vec<_>>()
        };
        // A red impulse of 16 in R9G9B9E5. The second impulse borders a depth step.
        card.fill(&light, write, &bytes(|x, y| if (x == 4 || x == 10) && y == 5 { (20 << 27) | 256 } else { 0 }));
        card.fill(&clear, write, &bytes(|x, y| if x == 4 && y == 5 { 1023 | (3 << 30) } else { 0 }));
        let depths = bytes(|x, _| (if x < 11 { 1f32 } else { 5f32 }).to_bits());
        card.fill(&depth, read, &depths);
        let job = Job::new(&card.device, size).unwrap();
        card.run(|cmd| job.record(&card.device, cmd, [&light, &clear, &depth], [barriers::LAYOUT_UNORDERED_ACCESS; 2], false));
        let at = |data: &[u8], x: usize, y: usize| {
            let start = (13 * y + x) * 4;
            u32::from_le_bytes(data[start..start + 4].try_into().unwrap())
        };
        let lit = card.read(&light, write);
        let through = card.read(&clear, write);
        assert_eq!(at(&lit, 4, 5), (16 << 27) | 256);
        assert_eq!(at(&lit, 6, 7), (14 << 27) | 256);
        assert_eq!(at(&lit, 11, 5), 0);
        assert_eq!(at(&through, 4, 5), (3 << 30) | 64);
        assert_eq!(at(&through, 6, 7), 16);
        assert_eq!(card.read(&depth, read), depths);
    }
}
