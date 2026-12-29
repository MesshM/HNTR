//! AMD's runtime on the card itself: textures filled from the processor, one list at a time, and what
//! the runtime wrote read back. Only for the tests that need the runtime (`--ignored`), which are given
//! its folder in `LARP_FSR_PATH`.

use windows::Win32::Foundation::HANDLE;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::*;

pub(crate) const READ: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
pub(crate) const WRITE: D3D12_RESOURCE_STATES = D3D12_RESOURCE_STATE_UNORDERED_ACCESS;

thread_local! {
    /// The start of the only provider's name this thread's contexts are made with.
    pub(crate) static PINNED: std::cell::Cell<Option<&'static str>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn pinned(offered: &[(u64, String)]) -> Option<Vec<Option<u64>>> {
    let only = PINNED.get()?;
    Some(offered.iter().filter(|(_, name)| name.starts_with(only)).map(|(id, _)| Some(*id)).collect())
}

pub(crate) struct Card {
    pub(crate) device: ID3D12Device,
    pub(crate) queue: ID3D12CommandQueue,
    allocator: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    fence: ID3D12Fence,
    value: std::cell::Cell<u64>,
}

/// D3D12's debug layer for the devices made from now on, with `LARP_TEST_DEBUG_LAYER` set.
pub(crate) fn debug_layer() {
    if std::env::var_os("LARP_TEST_DEBUG_LAYER").is_some() {
        let mut debug: Option<ID3D12Debug> = None;
        unsafe {
            D3D12GetDebugInterface(&mut debug).expect("the debug layer of the D3D12Core.dll in use");
            debug.expect("the debug layer").EnableDebugLayer();
        }
    }
}

/// Prints what the debug layer has against the device's use; how many errors it is.
pub(crate) fn said_by_debug_layer(device: &ID3D12Device) -> usize {
    let Ok(queue) = windows::core::Interface::cast::<ID3D12InfoQueue>(device) else {
        assert!(std::env::var_os("LARP_TEST_DEBUG_LAYER").is_none(), "the device has no debug layer");
        return 0;
    };
    let mut errors = 0;
    unsafe {
        for i in 0..queue.GetNumStoredMessages() {
            let mut bytes = 0;
            let _ = queue.GetMessage(i, None, &mut bytes);
            let mut room = vec![0u64; bytes.div_ceil(8)];
            let message = room.as_mut_ptr().cast::<D3D12_MESSAGE>();
            if queue.GetMessage(i, Some(message), &mut bytes).is_err() {
                continue;
            }
            let said = &*message;
            if matches!(said.Severity, D3D12_MESSAGE_SEVERITY_ERROR | D3D12_MESSAGE_SEVERITY_CORRUPTION) {
                errors += 1;
                if errors <= 12 {
                    eprintln!("debug layer: {}", std::ffi::CStr::from_ptr(said.pDescription.cast()).to_string_lossy());
                }
            }
        }
        queue.ClearStoredMessages();
    }
    errors
}

impl Card {
    pub(crate) fn new() -> Card {
        debug_layer();
        let host = crate::host::host().expect("a D3D12 device: D3D12Core.dll of the test's SDK version beside it");
        crate::ffx::load_api(crate::ffx::Library::Amd).expect("LARP_FSR_PATH");
        let device = host.device.clone();
        unsafe {
            let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC::default()).unwrap();
            let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            list.Close().unwrap();
            let fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            Card { device, queue, allocator, list, fence, value: Default::default() }
        }
    }

    /// Records one list, runs it and waits for it.
    pub(crate) fn run<R>(&self, record: impl FnOnce(&ID3D12GraphicsCommandList) -> R) -> R {
        unsafe {
            self.allocator.Reset().unwrap();
            self.list.Reset(&self.allocator, None).unwrap();
            let result = record(&self.list);
            self.list.Close().unwrap();
            self.queue.ExecuteCommandLists(&[Some(windows::core::Interface::cast(&self.list).unwrap())]);
            let value = self.value.get() + 1;
            self.value.set(value);
            self.queue.Signal(&self.fence, value).unwrap();
            self.fence.SetEventOnCompletion(value, HANDLE::default()).unwrap();
            self.device.GetDeviceRemovedReason().expect("the device lives");
            assert_eq!(said_by_debug_layer(&self.device), 0);
            result
        }
    }

    /// The card's milliseconds for what `record` puts in one list of its own.
    pub(crate) fn time<R>(&self, record: impl FnOnce(&ID3D12GraphicsCommandList) -> R) -> (R, f64) {
        let back = self.buffer(16, D3D12_HEAP_TYPE_READBACK);
        unsafe {
            let mut heap: Option<ID3D12QueryHeap> = None;
            let desc = D3D12_QUERY_HEAP_DESC { Type: D3D12_QUERY_HEAP_TYPE_TIMESTAMP, Count: 2, NodeMask: 0 };
            self.device.CreateQueryHeap(&desc, &mut heap).unwrap();
            let heap = heap.unwrap();
            let result = self.run(|list| {
                list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0);
                let result = record(list);
                list.EndQuery(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 1);
                list.ResolveQueryData(&heap, D3D12_QUERY_TYPE_TIMESTAMP, 0, 2, &back, 0);
                result
            });
            let mut mapped = std::ptr::null_mut();
            back.Map(0, None, Some(&mut mapped)).unwrap();
            let [from, to] = *mapped.cast::<[u64; 2]>();
            back.Unmap(0, None);
            (result, to.saturating_sub(from) as f64 * 1000.0 / self.queue.GetTimestampFrequency().unwrap() as f64)
        }
    }

    fn buffer(&self, bytes: u64, heap: D3D12_HEAP_TYPE) -> ID3D12Resource {
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            ..Default::default()
        };
        let state = if heap == D3D12_HEAP_TYPE_READBACK { D3D12_RESOURCE_STATE_COPY_DEST } else { D3D12_RESOURCE_STATE_GENERIC_READ };
        let mut made = None;
        unsafe {
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: heap, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    state,
                    None,
                    &mut made,
                )
                .unwrap();
        }
        made.unwrap()
    }

    pub(crate) fn texture(&self, [w, h]: [u32; 2], format: DXGI_FORMAT, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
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
        unsafe {
            self.device
                .CreateCommittedResource(
                    &D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() },
                    D3D12_HEAP_FLAG_NONE,
                    &desc,
                    state,
                    None,
                    &mut made,
                )
                .unwrap();
        }
        made.unwrap()
    }

    fn footprint(&self, texture: &ID3D12Resource) -> (D3D12_PLACED_SUBRESOURCE_FOOTPRINT, usize, usize, u64) {
        let (mut at, mut rows, mut row, mut total) = (Default::default(), 0u32, 0u64, 0u64);
        unsafe {
            let desc = texture.GetDesc();
            self.device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut at), Some(&mut rows), Some(&mut row), Some(&mut total));
        }
        (at, rows as usize, row as usize, total)
    }

    fn ends(texture: &ID3D12Resource, buffer: &ID3D12Resource, at: D3D12_PLACED_SUBRESOURCE_FOOTPRINT) -> [D3D12_TEXTURE_COPY_LOCATION; 2] {
        unsafe {
            [
                D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(texture),
                    Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
                },
                D3D12_TEXTURE_COPY_LOCATION {
                    pResource: std::mem::transmute_copy(buffer),
                    Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                    Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: at },
                },
            ]
        }
    }

    /// Fills `texture`, which is in `state` before and after, with tightly packed texels.
    pub(crate) fn fill(&self, texture: &ID3D12Resource, state: D3D12_RESOURCE_STATES, texels: &[u8]) {
        let (at, rows, row, total) = self.footprint(texture);
        assert_eq!(texels.len(), rows * row);
        let upload = self.buffer(total, D3D12_HEAP_TYPE_UPLOAD);
        unsafe {
            let mut mapped = std::ptr::null_mut();
            upload.Map(0, None, Some(&mut mapped)).unwrap();
            for (y, line) in texels.chunks_exact(row).enumerate() {
                std::ptr::copy_nonoverlapping(line.as_ptr(), mapped.cast::<u8>().add(y * at.Footprint.RowPitch as usize), row);
            }
        }
        let [there, here] = Self::ends(texture, &upload, at);
        self.run(|list| unsafe {
            list.ResourceBarrier(&[crate::host::transition(texture, state, D3D12_RESOURCE_STATE_COPY_DEST)]);
            list.CopyTextureRegion(&there, 0, 0, 0, &here, None);
            list.ResourceBarrier(&[crate::host::transition(texture, D3D12_RESOURCE_STATE_COPY_DEST, state)]);
        });
    }

    /// The tightly packed texels of `texture`, which is in `state` before and after.
    pub(crate) fn read(&self, texture: &ID3D12Resource, state: D3D12_RESOURCE_STATES) -> Vec<u8> {
        let (at, rows, row, total) = self.footprint(texture);
        let back = self.buffer(total, D3D12_HEAP_TYPE_READBACK);
        let [here, there] = Self::ends(texture, &back, at);
        self.run(|list| unsafe {
            list.ResourceBarrier(&[crate::host::transition(texture, state, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            list.CopyTextureRegion(&there, 0, 0, 0, &here, None);
            list.ResourceBarrier(&[crate::host::transition(texture, D3D12_RESOURCE_STATE_COPY_SOURCE, state)]);
        });
        let mut texels = vec![0; rows * row];
        unsafe {
            let mut mapped = std::ptr::null_mut();
            back.Map(0, None, Some(&mut mapped)).unwrap();
            for (y, line) in texels.chunks_exact_mut(row).enumerate() {
                std::ptr::copy_nonoverlapping(mapped.cast::<u8>().add(y * at.Footprint.RowPitch as usize), line.as_mut_ptr(), row);
            }
        }
        texels
    }
}

pub(crate) fn half(v: f32) -> u16 {
    let bits = v.to_bits();
    let sign = (bits >> 16 & 0x8000) as u16;
    let magnitude = v.abs();
    if magnitude >= 65504.0 {
        return sign | 0x7bff;
    }
    if magnitude < 6.103_515_6e-5 {
        return sign | (magnitude * 16_777_216.0).round() as u16;
    }
    let rounded = (bits & 0x7fff_ffff) + 0x1000;
    sign | ((rounded >> 13) - (112 << 10)) as u16
}

pub(crate) fn unhalf(h: u16) -> f32 {
    let (sign, exponent, mantissa) = (if h & 0x8000 != 0 { -1.0 } else { 1.0 }, i32::from(h >> 10 & 31), f32::from(h & 1023));
    match exponent {
        0 => sign * mantissa / 16_777_216.0,
        31 => if mantissa == 0.0 { sign * f32::INFINITY } else { f32::NAN },
        e => sign * (1.0 + mantissa / 1024.0) * 2f32.powi(e - 15),
    }
}

pub(crate) fn halves(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(|v| half(v).to_le_bytes()).collect()
}

pub(crate) fn floats(values: impl IntoIterator<Item = f32>) -> Vec<u8> {
    values.into_iter().flat_map(f32::to_le_bytes).collect()
}

pub(crate) fn of_halves(texels: &[u8]) -> Vec<f32> {
    texels.chunks_exact(2).map(|b| unhalf(u16::from_le_bytes([b[0], b[1]]))).collect()
}

/// White noise in 0..1, with nothing in common between places or frames (SplitMix64).
pub(crate) fn noise(x: u32, y: u32, z: u32) -> f32 {
    let mut v = (u64::from(z) << 40 ^ u64::from(y) << 20 ^ u64::from(x)).wrapping_add(0x9e37_79b9_7f4a_7c15);
    for _ in 0..2 {
        v = (v ^ v >> 30).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        v = (v ^ v >> 27).wrapping_mul(0x94d0_49bb_1331_11eb);
        v ^= v >> 31;
    }
    (v >> 40) as f32 / (1u32 << 24) as f32
}

#[test]
fn halves_go_there_and_back() {
    for v in [0.0, 1.0, -2.5, 0.333_251_95, 65504.0, 5.960_464_5e-8] {
        assert_eq!(unhalf(half(v)), v);
    }
}
