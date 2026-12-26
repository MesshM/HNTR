//! Vulkan under the layer: vkd3d-proton (D3D12 on Vulkan) with DXVK's DXGI,
//! in place of the system's `d3d12.dll` and `dxgi.dll`.
//!
//! The layer makes the same D3D12 calls. Which libraries take them is
//! settled once, by [`load`], before anything touches the GPU: `vodka.exe`
//! delay-loads both names (`apps/larp/build.rs`), and a module already
//! loaded under a name answers for it. Without [`load`] the system's are
//! used, as ever.
//!
//! Under Wine the host is vkd3d-proton too, but Wine and the D3D12 library
//! are two questions: [`on_vkd3d`] is the library's, `crate::host::on_wine`
//! the system's.

use std::path::Path;
use std::sync::OnceLock;

/// The libraries in the folder, in the order they are loaded: the ones
/// before are what the ones behind ask for by name.
pub const LIBRARIES: [&str; 3] = ["dxgi.dll", "d3d12core.dll", "d3d12.dll"];

static ACTIVE: OnceLock<()> = OnceLock::new();

/// Whether this run's D3D12 is vkd3d-proton on Windows ([`load`]).
pub fn active() -> bool {
    // A test's executable takes the libraries beside it, with no choice made.
    #[cfg(test)]
    if std::env::var_os("LARP_TEST_VKD3D").is_some() {
        return true;
    }
    ACTIVE.get().is_some()
}

/// Whether the host's D3D12 is vkd3d-proton: under Wine, or by [`load`].
pub(crate) fn on_vkd3d() -> bool {
    active() || crate::vendor::runs_under_wine()
}

/// The system's two, loaded here as the program's import table did before
/// they were delay-loaded, so that what hooks them finds them as early.
pub fn load_system() {
    use windows_sys::Win32::System::LibraryLoader::LoadLibraryA;
    for name in [c"dxgi.dll", c"d3d12.dll"] {
        // SAFETY: a terminated name; kept loaded.
        unsafe { LoadLibraryA(name.as_ptr().cast()) };
    }
}

/// Loads the libraries in `folder` (a full path) under their names.
/// `cache` takes what vkd3d-proton keeps, `log` is its log's file.
///
/// An error leaves the process unfit to go on: some of the names may be
/// taken by then. The caller ends the run and never plays on another API.
pub fn load(folder: &Path, cache: &Path, log: Option<&Path>) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt;
    use windows_sys::Win32::System::LibraryLoader::{
        GetModuleHandleW, LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
    };
    let wide = |s: &std::ffi::OsStr| s.encode_wide().chain([0]).collect::<Vec<u16>>();
    if active() {
        return Ok(());
    }
    if crate::vendor::runs_under_wine() {
        return Err("under Wine the prefix chooses the D3D12 library, and it is Vulkan already".into());
    }
    if !folder.is_absolute() {
        return Err(format!("the folder of the Vulkan libraries must be a full path ({})", folder.display()));
    }
    for name in LIBRARIES {
        if !folder.join(name).is_file() {
            return Err(format!("{name} is missing in {}", folder.display()));
        }
        // SAFETY: a terminated name.
        if !unsafe { GetModuleHandleW(wide(name.as_ref()).as_ptr()) }.is_null() {
            return Err(format!("another {name} is loaded already (an overlay or a mod), so Vulkan cannot take its place"));
        }
    }
    let set = |name: &str, value: &std::ffi::OsStr| {
        if std::env::var_os(name).is_none() {
            // SAFETY: SetEnvironmentVariableW, safe beside other threads.
            unsafe { std::env::set_var(name, value) };
        }
    };
    // Read by the libraries as they start, a value of the player's own wins.
    set("DXVK_HDR", "1".as_ref());
    set("DXVK_LOG_PATH", "none".as_ref());
    // As under Wine (`crate::pipeline`): its translator recurses on the workers' stacks.
    set("LARP_WORKER_STACK_MB", "64".as_ref());
    // AMD's Vulkan compiler takes seconds of a processor for a pipeline, and
    // the title creates some 90,000, of which it draws with a few thousand:
    // those drawn before are made at the start and the rest once drawn, on
    // more threads than AMD's D3D12 driver takes.
    set("LARP_PIPELINE_WORKERS", "high".as_ref());
    if std::env::var_os("LARP_VULKAN_ALL_PIPELINES").is_none() {
        // SAFETY: as above. Over the launcher's, which always sets it.
        unsafe { std::env::set_var("LARP_LAZY_PIPELINES", "1") };
    }
    set("VKD3D_SHADER_CACHE_PATH", cache.as_os_str());
    if let Some(log) = log {
        set("VKD3D_LOG_FILE", log.as_os_str());
    }
    for name in LIBRARIES {
        let path = folder.join(name);
        // SAFETY: a terminated full path. What it imports comes from its own folder or the system's.
        let module = unsafe {
            LoadLibraryExW(
                wide(path.as_os_str()).as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            )
        };
        if module.is_null() {
            return Err(format!("loading {}: {}", path.display(), std::io::Error::last_os_error()));
        }
        // SAFETY: a terminated name.
        if unsafe { GetModuleHandleW(wide(name.as_ref()).as_ptr()) } != module {
            return Err(format!("{name} is not the one in {}", folder.display()));
        }
    }
    let _ = ACTIVE.set(());
    tracing::info!(folder = %folder.display(), "graphics API: Vulkan (vkd3d-proton and DXVK's DXGI)");
    Ok(())
}

#[cfg(test)]
mod tests {
    use windows::Win32::Graphics::{Direct3D12::*, Dxgi::Common::*, Dxgi::*};
    use windows::core::Interface;

    /// The tests' one graphics queue on the host's device.
    fn queue() -> ID3D12CommandQueue {
        static QUEUE: std::sync::OnceLock<ID3D12CommandQueue> = std::sync::OnceLock::new();
        QUEUE
            .get_or_init(|| {
                let desc = D3D12_COMMAND_QUEUE_DESC { Type: D3D12_COMMAND_LIST_TYPE_DIRECT, ..Default::default() };
                // SAFETY: a valid description.
                unsafe { crate::host::host().unwrap().device.CreateCommandQueue(&desc).unwrap() }
            })
            .clone()
    }

    /// Runs `record` on a list of that queue and waits.
    fn run(record: impl FnOnce(&ID3D12GraphicsCommandList)) {
        let host = crate::host::host().unwrap();
        // SAFETY: plain objects of the device, alive until the fence.
        unsafe {
            let allocator: ID3D12CommandAllocator = host.device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT).unwrap();
            let list: ID3D12GraphicsCommandList =
                host.device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &allocator, None).unwrap();
            record(&list);
            list.Close().unwrap();
            let queue = queue();
            queue.ExecuteCommandLists(&[Some(list.cast().unwrap())]);
            wait(&queue);
        }
    }

    fn wait(queue: &ID3D12CommandQueue) {
        let host = crate::host::host().unwrap();
        // SAFETY: a fence of the device; a null event blocks until it is there.
        unsafe {
            let fence: ID3D12Fence = host.device.CreateFence(0, D3D12_FENCE_FLAG_NONE).unwrap();
            queue.Signal(&fence, 1).unwrap();
            fence.SetEventOnCompletion(1, windows::Win32::Foundation::HANDLE::default()).unwrap();
            assert_eq!(fence.GetCompletedValue(), 1, "device removed: {:?}", host.device.GetDeviceRemovedReason());
        }
    }

    fn texture(size: [u32; 2], format: DXGI_FORMAT, flags: D3D12_RESOURCE_FLAGS, state: D3D12_RESOURCE_STATES) -> ID3D12Resource {
        let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_TEXTURE2D,
            Width: size[0].into(),
            Height: size[1],
            DepthOrArraySize: 1,
            MipLevels: 1,
            Format: format,
            SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
            Flags: flags,
            ..Default::default()
        };
        let mut made = None;
        // SAFETY: a valid description.
        unsafe {
            crate::host::host().unwrap().device.CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, state, None, &mut made).unwrap();
        }
        made.unwrap()
    }

    /// The first `bytes` of each texel of `from`, which is in `state`.
    fn read(from: &ID3D12Resource, state: D3D12_RESOURCE_STATES, size: [u32; 2]) -> Vec<[u8; 4]> {
        let host = crate::host::host().unwrap();
        // SAFETY: a readback buffer of the size the footprint asks.
        unsafe {
            let (mut footprint, mut total) = (D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default(), 0u64);
            host.device.GetCopyableFootprints(&from.GetDesc(), 0, 1, 0, Some(&mut footprint), None, None, Some(&mut total));
            let heap = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let desc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: total,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut back: Option<ID3D12Resource> = None;
            host.device
                .CreateCommittedResource(&heap, D3D12_HEAP_FLAG_NONE, &desc, D3D12_RESOURCE_STATE_COPY_DEST, None, &mut back)
                .unwrap();
            let back = back.unwrap();
            let place = |r: &ID3D12Resource, kind, at| D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(r),
                Type: kind,
                Anonymous: at,
            };
            run(|list| {
                list.ResourceBarrier(&[crate::host::transition(from, state, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
                list.CopyTextureRegion(
                    &place(&back, D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT, D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: footprint }),
                    0, 0, 0,
                    &place(from, D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX, D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 }),
                    None,
                );
                list.ResourceBarrier(&[crate::host::transition(from, D3D12_RESOURCE_STATE_COPY_SOURCE, state)]);
            });
            let mut data = std::ptr::null_mut();
            back.Map(0, None, Some(&mut data)).unwrap();
            let row = footprint.Footprint.RowPitch as usize;
            (0..size[1] as usize)
                .flat_map(|y| (0..size[0] as usize).map(move |x| (x, y)))
                .map(|(x, y)| data.cast::<u8>().add(y * row + x * 4).cast::<[u8; 4]>().read())
                .collect()
        }
    }

    fn heap(count: u32, kind: D3D12_DESCRIPTOR_HEAP_TYPE) -> ID3D12DescriptorHeap {
        let desc = D3D12_DESCRIPTOR_HEAP_DESC { Type: kind, NumDescriptors: count, ..Default::default() };
        // SAFETY: a valid description.
        unsafe { crate::host::host().unwrap().device.CreateDescriptorHeap(&desc).unwrap() }
    }

    /// The swap chain the layer asks for (`Host::presenter`): each format,
    /// its colour space, the pictures as drawn, and buffers made again.
    #[test]
    #[ignore = "opens a window; needs a D3D12 device"]
    fn swap_chains_take_every_format_and_size() {
        use windows::Win32::UI::WindowsAndMessaging::*;
        let host = crate::host::host().unwrap();
        let queue = &queue();
        // SAFETY: a window of this thread and objects used on it, idle when let go.
        unsafe {
            let window = CreateWindowExW(
                WINDOW_EX_STYLE(0), windows::core::w!("STATIC"), windows::core::w!("HNTR"), WS_OVERLAPPEDWINDOW | WS_VISIBLE,
                100, 100, 640, 400, None, None, None, None,
            )
            .unwrap();
            let factory: IDXGIFactory5 = CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)).unwrap();
            let mut tearing = windows::core::BOOL(0);
            let asked = factory.CheckFeatureSupport(DXGI_FEATURE_PRESENT_ALLOW_TEARING, (&raw mut tearing).cast(), 4);
            println!("tearing {:?} {}", asked.is_ok(), tearing.as_bool());
            for (format, space) in [
                (DXGI_FORMAT_R8G8B8A8_UNORM, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709),
                (DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_COLOR_SPACE_RGB_FULL_G22_NONE_P709),
                (DXGI_FORMAT_R10G10B10A2_UNORM, DXGI_COLOR_SPACE_RGB_FULL_G2084_NONE_P2020),
                (DXGI_FORMAT_R16G16B16A16_FLOAT, DXGI_COLOR_SPACE_RGB_FULL_G10_NONE_P709),
            ] {
                let desc = DXGI_SWAP_CHAIN_DESC1 {
                    Width: 640,
                    Height: 360,
                    Format: format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                    BufferCount: 3,
                    SwapEffect: DXGI_SWAP_EFFECT_FLIP_DISCARD,
                    Flags: DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING.0 as u32,
                    ..Default::default()
                };
                let chain: IDXGISwapChain3 =
                    factory.CreateSwapChainForHwnd(queue, window, &desc, None, None).unwrap().cast().unwrap();
                let support = chain.CheckColorSpaceSupport(space).unwrap();
                let set = chain.SetColorSpace1(space);
                println!("format {} space {}: support {support}, set {:?}", format.0, space.0, set.is_ok());
                let views = heap(1, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
                let view = views.GetCPUDescriptorHandleForHeapStart();
                for size in [[640u32, 360u32], [801, 455], [320, 200]] {
                    chain.ResizeBuffers(3, size[0], size[1], format, DXGI_SWAP_CHAIN_FLAG_ALLOW_TEARING).unwrap();
                    for frame in 0..6u32 {
                        let buffer: ID3D12Resource = chain.GetBuffer(chain.GetCurrentBackBufferIndex()).unwrap();
                        host.device.CreateRenderTargetView(&buffer, None, view);
                        run(|list| {
                            use crate::host::transition;
                            list.ResourceBarrier(&[transition(&buffer, D3D12_RESOURCE_STATE_PRESENT, D3D12_RESOURCE_STATE_RENDER_TARGET)]);
                            list.ClearRenderTargetView(view, &[1.0, 0.0, 1.0, 1.0], None);
                            list.ResourceBarrier(&[transition(&buffer, D3D12_RESOURCE_STATE_RENDER_TARGET, D3D12_RESOURCE_STATE_PRESENT)]);
                        });
                        if format == DXGI_FORMAT_R8G8B8A8_UNORM && frame == 0 {
                            let seen = read(&buffer, D3D12_RESOURCE_STATE_PRESENT, size);
                            assert!(seen.iter().all(|p| *p == [255, 0, 255, 255]), "{:?}", seen[0]);
                        }
                        let (interval, flags) = if frame % 2 == 0 { (0, DXGI_PRESENT_ALLOW_TEARING) } else { (1, DXGI_PRESENT(0)) };
                        chain.Present(interval, flags).ok().unwrap();
                        let mut message = MSG::default();
                        while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                            DispatchMessageW(&message);
                        }
                    }
                    wait(queue);
                }
            }
            DestroyWindow(window).unwrap();
        }
    }

    /// FSR frame generation as the layer drives it, with a depth target's
    /// own texture: two pictures a square moves across by its motion
    /// vectors, and the one between them.
    #[test]
    #[ignore = "requires a D3D12 device and signed FidelityFX binaries under LARP_FSR_PATH"]
    fn a_frame_is_generated_between_two() {
        use crate::fsrfg::{Context, Frame};
        println!("{}", crate::ffx::prepare().unwrap());
        let host = crate::host::host().unwrap();
        let size = [1280u32, 720];
        let read_state = D3D12_RESOURCE_STATE_NON_PIXEL_SHADER_RESOURCE;
        let rt = D3D12_RESOURCE_STATE_RENDER_TARGET;
        let picture = texture(size, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, read_state);
        let vectors = texture(size, DXGI_FORMAT_R16G16_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_RENDER_TARGET, read_state);
        let depth = texture(size, DXGI_FORMAT_D32_FLOAT, D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL, read_state);
        let output = texture(size, DXGI_FORMAT_R8G8B8A8_UNORM, D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS, D3D12_RESOURCE_STATE_UNORDERED_ACCESS);
        let targets = heap(2, D3D12_DESCRIPTOR_HEAP_TYPE_RTV);
        let depths = heap(1, D3D12_DESCRIPTOR_HEAP_TYPE_DSV);
        let context = Context::make(size, DXGI_FORMAT_R8G8B8A8_UNORM, size, crate::fsrfg::flags(false, false, false, DXGI_FORMAT_R8G8B8A8_UNORM)).unwrap();
        println!("frame generation {}, {} MiB", context.provider, context.memory >> 20);
        // SAFETY: views of live textures on this device.
        let [colour_view, vector_view, depth_view] = unsafe {
            let base = targets.GetCPUDescriptorHandleForHeapStart();
            let next = D3D12_CPU_DESCRIPTOR_HANDLE { ptr: base.ptr + host.device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_RTV) as usize };
            let below = depths.GetCPUDescriptorHandleForHeapStart();
            host.device.CreateRenderTargetView(&picture, None, base);
            host.device.CreateRenderTargetView(&vectors, None, next);
            host.device.CreateDepthStencilView(&depth, None, below);
            [base, next, below]
        };
        const STEP: i32 = 24;
        const FRAMES: i32 = 12;
        let left = |frame: i32| 300 + frame * STEP;
        for frame in 0..FRAMES {
            run(|list| {
                use crate::host::transition;
                use windows::Win32::Foundation::RECT;
                let square = RECT { left: left(frame), top: 200, right: left(frame) + 240, bottom: 440 };
                let write = D3D12_RESOURCE_STATE_DEPTH_WRITE;
                // SAFETY: an open list and live views; the runtime's calls go to it too.
                unsafe {
                    list.ResourceBarrier(&[transition(&picture, read_state, rt), transition(&vectors, read_state, rt), transition(&depth, read_state, write)]);
                    list.ClearRenderTargetView(colour_view, &[0.1, 0.1, 0.4, 1.0], None);
                    list.ClearRenderTargetView(colour_view, &[0.9, 0.7, 0.1, 1.0], Some(&[square]));
                    list.ClearRenderTargetView(vector_view, &[0.0; 4], None);
                    list.ClearRenderTargetView(vector_view, &[-STEP as f32, 0.0, 0.0, 0.0], Some(&[square]));
                    list.ClearDepthStencilView(depth_view, D3D12_CLEAR_FLAG_DEPTH, 0.99, 0, None);
                    list.ClearDepthStencilView(depth_view, D3D12_CLEAR_FLAG_DEPTH, 0.5, 0, Some(&[square]));
                    list.ResourceBarrier(&[transition(&picture, rt, read_state), transition(&vectors, rt, read_state), transition(&depth, write, read_state)]);
                }
                context
                    .generate(list, &Frame {
                        swap_chain: std::ptr::null_mut(),
                        depth: &depth,
                        vectors: &vectors,
                        picture: &picture,
                        output: &output,
                        size,
                        format: DXGI_FORMAT_R8G8B8A8_UNORM,
                        render: size,
                        jitter: [0.0; 2],
                        vectors_scale: [1.0; 2],
                        planes: [0.1, 1000.0],
                        fov: 1.0,
                        frame_ms: 16.6,
                        reset: frame == 0,
                        position: [0.0; 3],
                        up: [0.0, 1.0, 0.0],
                        right: [1.0, 0.0, 0.0],
                        forward: [0.0, 0.0, 1.0],
                    })
                    .unwrap();
            });
        }
        let made = read(&output, D3D12_RESOURCE_STATE_UNORDERED_ACCESS, size);
        let yellow = |p: &[u8; 4]| p[0] > 128 && p[2] < 90;
        println!("picture {:016x}", made.iter().flatten().fold(0xcbf2_9ce4_8422_2325u64, |h, b| (h ^ u64::from(*b)).wrapping_mul(0x100_0000_01b3)));
        let row = &made[320 * size[0] as usize..][..size[0] as usize];
        let first = row.iter().position(yellow).expect("no square in the generated picture") as i32;
        let wide = row.iter().filter(|p| yellow(p)).count();
        println!("square from {first}, {wide} wide; the two pictures' are at {} and {}", left(FRAMES - 2), left(FRAMES - 1));
        assert!((first - (left(FRAMES - 1) - STEP / 2)).abs() <= 6, "not halfway: {first}");
        assert!((wide as i32 - 240).abs() <= 12, "{wide} wide");
    }
}
