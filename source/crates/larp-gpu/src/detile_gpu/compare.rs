//! The detile as cases another host can run, with the CPU's answer and this
//! host's. Built with the `vulkan` feature only.

use larp_formats::texture::Desc;
use windows::Win32::Foundation::CloseHandle;
use windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC;
use windows::Win32::System::Threading::{CreateEventW, WaitForSingleObject};

use super::*;

/// The HLSL both hosts compile.
pub const HLSL: &str = SHADER;

pub struct Case {
    pub name: String,
    pub parameters: [u32; 24],
    pub tiled: Vec<u8>,
    /// The CPU's detile; the padding of each row is `guard`.
    pub expected: Vec<u8>,
}

/// Every element size and swizzle the detile takes, square and not.
pub fn cases(guard: u32) -> Result<Vec<Case>, String> {
    let mut seed = 0x9e37_79b9u32;
    [
        (512, 512, 8, Swizzle::SW_256B_S),
        (512, 512, 16, Swizzle::SW_256B_D),
        (512, 512, 8, Swizzle::SW_64KB_S),
        (512, 512, 16, Swizzle::SW_64KB_S),
        (1024, 1024, 8, Swizzle::SW_64KB_D),
        (2048, 1024, 16, Swizzle::SW_64KB_S),
        (384, 256, 16, Swizzle::SW_4KB_S),
        (512, 512, 8, Swizzle::SW_4KB_D),
        // Rows whose bytes are no multiple of the pitch's 256.
        (1000, 600, 8, Swizzle::SW_64KB_S),
    ]
    .into_iter()
    .map(|(width, height, element_bytes, swizzle)| {
        let name = format!("{width}x{height}, {element_bytes} bytes, {swizzle:?}");
        let desc =
            Desc { dimension: Dimension::Tex2d, width, height, depth: 1, mips: 1, element_bytes, block: 4, samples: 1, swizzle };
        let layout = Layout::new(&desc).map_err(|e| format!("{name}: {e:?}"))?;
        let m = &layout.mips[0];
        let row = m.width as usize * element_bytes as usize;
        let pitch = row.next_multiple_of(256);
        let parameters = parameters(&layout, 0, pitch as u32).ok_or_else(|| format!("{name}: not a layout the GPU detiles"))?;
        let tiled: Vec<u8> = (0..layout.size)
            .map(|_| {
                seed ^= seed << 13;
                seed ^= seed >> 17;
                seed ^= seed << 5;
                seed as u8
            })
            .collect();
        let mut plain = vec![0; row * m.height as usize];
        layout.detile(&tiled, 0, 0, &mut plain, row, 0).map_err(|e| format!("{name}: {e:?}"))?;
        let mut expected: Vec<u8> = guard.to_le_bytes().repeat(pitch / 4 * m.height as usize);
        for (to, from) in expected.chunks_exact_mut(pitch).zip(plain.chunks_exact(row)) {
            to[..row].copy_from_slice(from);
        }
        Ok(Case { name, parameters, tiled, expected })
    })
    .collect()
}

/// The cases on the host device, and the device's LUID.
pub fn d3d12(cases: &[Case], guard: u32) -> Result<([u8; 8], Vec<Vec<u8>>), String> {
    let device = &crate::host::offline_host()?.device;
    let run = || -> windows::core::Result<_> {
        let pass = make_pass_for(device)?;
        // SAFETY: a live device.
        let luid = unsafe { device.GetAdapterLuid() };
        let mut id = [0; 8];
        id[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
        id[4..].copy_from_slice(&luid.HighPart.to_le_bytes());
        Ok((id, cases.iter().map(|c| one(device, &pass, c, guard)).collect::<windows::core::Result<_>>()?))
    };
    run().map_err(|e| format!("D3D12: {e}"))
}

fn buffer(device: &ID3D12Device, kind: D3D12_HEAP_TYPE, size: usize, state: D3D12_RESOURCE_STATES) -> windows::core::Result<ID3D12Resource> {
    let desc = D3D12_RESOURCE_DESC {
        Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
        Width: size as u64,
        Height: 1,
        DepthOrArraySize: 1,
        MipLevels: 1,
        SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
        Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
        Flags: if kind == D3D12_HEAP_TYPE_DEFAULT { D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS } else { D3D12_RESOURCE_FLAG_NONE },
        ..Default::default()
    };
    let mut made = None;
    // SAFETY: live descriptions and an output slot.
    unsafe {
        device.CreateCommittedResource(&D3D12_HEAP_PROPERTIES { Type: kind, ..Default::default() }, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made)?;
    }
    made.ok_or_else(windows::core::Error::empty)
}

fn one(device: &ID3D12Device, pass: &Pass, case: &Case, guard: u32) -> windows::core::Result<Vec<u8>> {
    let size = case.expected.len();
    let upload = |bytes: &[u8]| -> windows::core::Result<ID3D12Resource> {
        let b = buffer(device, D3D12_HEAP_TYPE_UPLOAD, bytes.len(), D3D12_RESOURCE_STATE_GENERIC_READ)?;
        let mut to = std::ptr::null_mut();
        // SAFETY: the mapping holds the bytes.
        unsafe {
            b.Map(0, None, Some(&mut to))?;
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), to.cast(), bytes.len());
            b.Unmap(0, None);
        }
        Ok(b)
    };
    let (tiled, blank) = (upload(&case.tiled)?, upload(&guard.to_le_bytes().repeat(size / 4))?);
    let output = buffer(device, D3D12_HEAP_TYPE_DEFAULT, size, D3D12_RESOURCE_STATE_COPY_DEST)?;
    let back = buffer(device, D3D12_HEAP_TYPE_READBACK, size, D3D12_RESOURCE_STATE_COPY_DEST)?;
    let (uav, source) = (D3D12_RESOURCE_STATE_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_COPY_SOURCE);
    // SAFETY: everything recorded lives until the fence has passed.
    unsafe {
        let direct = D3D12_COMMAND_LIST_TYPE_DIRECT;
        let queue: ID3D12CommandQueue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC { Type: direct, ..Default::default() })?;
        let allocator: ID3D12CommandAllocator = device.CreateCommandAllocator(direct)?;
        let list: ID3D12GraphicsCommandList = device.CreateCommandList(0, direct, &allocator, &pass.pipeline)?;
        list.CopyBufferRegion(&output, 0, &blank, 0, size as u64);
        list.ResourceBarrier(&[crate::host::transition(&output, D3D12_RESOURCE_STATE_COPY_DEST, uav)]);
        list.SetComputeRootSignature(&pass.root);
        list.SetComputeRoot32BitConstants(0, 24, case.parameters.as_ptr().cast(), 0);
        list.SetComputeRootShaderResourceView(1, tiled.GetGPUVirtualAddress());
        list.SetComputeRootUnorderedAccessView(2, output.GetGPUVirtualAddress());
        list.Dispatch(case.parameters[0].div_ceil(64), case.parameters[1], 1);
        list.ResourceBarrier(&[crate::host::transition(&output, uav, source)]);
        list.CopyBufferRegion(&back, 0, &output, 0, size as u64);
        list.Close()?;
        let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
        let event = CreateEventW(None, false, false, None)?;
        queue.ExecuteCommandLists(&[Some(list.cast()?)]);
        queue.Signal(&fence, 1)?;
        fence.SetEventOnCompletion(1, event)?;
        let waited = WaitForSingleObject(event, 10_000);
        let _ = CloseHandle(event);
        if waited.0 != 0 {
            // The card may still use them: never released.
            std::mem::forget((tiled, blank, output, back, queue, allocator, list, fence));
            return Err(windows::core::Error::new(windows::Win32::Foundation::E_FAIL, "the card did not finish in 10 seconds"));
        }
        let mut from = std::ptr::null_mut();
        back.Map(0, None, Some(&mut from))?;
        let bytes = std::slice::from_raw_parts(from.cast::<u8>(), size).to_vec();
        back.Unmap(0, None);
        Ok(bytes)
    }
}
