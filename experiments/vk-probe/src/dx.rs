//! D3D12 control for the VK-01 integer kernel. No swapchain or application state.
use anyhow::{Context, Result, bail, ensure};
use std::{
    mem::ManuallyDrop,
    time::{Duration, Instant},
};
use windows::{
    Win32::Graphics::{
        Direct3D::D3D_FEATURE_LEVEL_12_0,
        Direct3D12::*,
        Dxgi::{Common::DXGI_SAMPLE_DESC, *},
    },
    core::Interface,
};

pub struct Dx {
    device: ID3D12Device,
    queue: ID3D12CommandQueue,
    root: ID3D12RootSignature,
    pipeline: ID3D12PipelineState,
}

impl Dx {
    pub fn new() -> Result<(Self, [u8; 8])> {
        // SAFETY: DXGI supplies the adapter and descriptor. Descriptors and
        // bytecode remain alive until creation of the corresponding object.
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1()?;
            let mut index = 0;
            let (adapter, luid) = loop {
                let adapter = match factory.EnumAdapters1(index) {
                    Ok(a) => a,
                    Err(e) if e.code() == DXGI_ERROR_NOT_FOUND => {
                        bail!("DXGI: RX 9060 XT not found")
                    }
                    Err(e) => return Err(e.into()),
                };
                let d = adapter.GetDesc1()?;
                let end = d
                    .Description
                    .iter()
                    .position(|&x| x == 0)
                    .unwrap_or(d.Description.len());
                let name = String::from_utf16_lossy(&d.Description[..end]);
                if d.VendorId == 0x1002 && name.contains("RX 9060 XT") {
                    println!("D3D12 adapter: {name}");
                    break (adapter, d.AdapterLuid);
                }
                index += 1;
            };
            let mut id = [0u8; 8];
            id[..4].copy_from_slice(&luid.LowPart.to_le_bytes());
            id[4..].copy_from_slice(&luid.HighPart.to_le_bytes());

            let mut device = None;
            D3D12CreateDevice(&adapter, D3D_FEATURE_LEVEL_12_0, &mut device)?;
            let device: ID3D12Device = device.context("null D3D12 device")?;
            let queue = device.CreateCommandQueue(&D3D12_COMMAND_QUEUE_DESC {
                Type: D3D12_COMMAND_LIST_TYPE_DIRECT,
                ..Default::default()
            })?;
            let params = [
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_UAV,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        Descriptor: Default::default(),
                    },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
                D3D12_ROOT_PARAMETER {
                    ParameterType: D3D12_ROOT_PARAMETER_TYPE_32BIT_CONSTANTS,
                    Anonymous: D3D12_ROOT_PARAMETER_0 {
                        Constants: D3D12_ROOT_CONSTANTS {
                            Num32BitValues: 1,
                            ..Default::default()
                        },
                    },
                    ShaderVisibility: D3D12_SHADER_VISIBILITY_ALL,
                },
            ];
            let mut blob = None;
            D3D12SerializeRootSignature(
                &D3D12_ROOT_SIGNATURE_DESC {
                    NumParameters: params.len() as u32,
                    pParameters: params.as_ptr(),
                    ..Default::default()
                },
                D3D_ROOT_SIGNATURE_VERSION_1,
                &mut blob,
                None,
            )?;
            let blob = blob.context("empty root signature")?;
            let bytes = std::slice::from_raw_parts(
                blob.GetBufferPointer().cast::<u8>(),
                blob.GetBufferSize(),
            );
            let root: ID3D12RootSignature = device.CreateRootSignature(0, bytes)?;
            let code = include_bytes!("../kernel.dxil");
            let mut desc = D3D12_COMPUTE_PIPELINE_STATE_DESC {
                pRootSignature: ManuallyDrop::new(Some(root.clone())),
                CS: D3D12_SHADER_BYTECODE {
                    pShaderBytecode: code.as_ptr().cast(),
                    BytecodeLength: code.len(),
                },
                ..Default::default()
            };
            let pipeline = device.CreateComputePipelineState(&desc);
            ManuallyDrop::drop(&mut desc.pRootSignature);
            Ok((
                Self {
                    device,
                    queue,
                    root,
                    pipeline: pipeline.context("D3D12 compute PSO")?,
                },
                id,
            ))
        }
    }

    fn buffer(
        &self,
        bytes: u64,
        heap: D3D12_HEAP_TYPE,
        initial: D3D12_RESOURCE_STATES,
    ) -> Result<ID3D12Resource> {
        let properties = D3D12_HEAP_PROPERTIES {
            Type: heap,
            CreationNodeMask: 1,
            VisibleNodeMask: 1,
            ..Default::default()
        };
        let desc = D3D12_RESOURCE_DESC {
            Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
            Width: bytes,
            Height: 1,
            DepthOrArraySize: 1,
            MipLevels: 1,
            Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Flags: if heap == D3D12_HEAP_TYPE_DEFAULT {
                D3D12_RESOURCE_FLAG_ALLOW_UNORDERED_ACCESS
            } else {
                D3D12_RESOURCE_FLAG_NONE
            },
            ..Default::default()
        };
        let mut buffer = None;
        // SAFETY: output slot and descriptors remain valid throughout creation.
        unsafe {
            self.device.CreateCommittedResource(
                &properties,
                D3D12_HEAP_FLAG_NONE,
                &desc,
                initial,
                None,
                &mut buffer,
            )?;
        }
        buffer.context("null D3D12 buffer")
    }

    pub fn run(&self, input: &[u32], n: u32) -> Result<Vec<u32>> {
        ensure!(
            n > 0 && n.div_ceil(64) <= 65535 && input.len() >= n as usize + 2,
            "bad dispatch or missing guards"
        );
        let bytes = std::mem::size_of_val(input) as u64;
        let src = self.buffer(
            bytes,
            D3D12_HEAP_TYPE_UPLOAD,
            D3D12_RESOURCE_STATE_GENERIC_READ,
        )?;
        let gpu = self.buffer(
            bytes,
            D3D12_HEAP_TYPE_DEFAULT,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        let dst = self.buffer(
            bytes,
            D3D12_HEAP_TYPE_READBACK,
            D3D12_RESOURCE_STATE_COPY_DEST,
        )?;
        let empty = D3D12_RANGE::default();
        // SAFETY: byte counts cover the whole allocation including guard words.
        // The CPU writes before submission and reads only after fence completion.
        unsafe {
            let mut ptr = std::ptr::null_mut();
            src.Map(0, Some(&empty), Some(&mut ptr))?;
            std::ptr::copy_nonoverlapping(input.as_ptr(), ptr.cast::<u32>(), input.len());
            src.Unmap(0, None);
            let ty = D3D12_COMMAND_LIST_TYPE_DIRECT;
            let allocator: ID3D12CommandAllocator = self.device.CreateCommandAllocator(ty)?;
            let list: ID3D12GraphicsCommandList =
                self.device
                    .CreateCommandList(0, ty, &allocator, &self.pipeline)?;
            let transition = |before, after| {
                let mut barrier = D3D12_RESOURCE_BARRIER {
                    Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
                    Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
                    Anonymous: D3D12_RESOURCE_BARRIER_0 {
                        Transition: ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                            pResource: ManuallyDrop::new(Some(gpu.clone())),
                            Subresource: 0,
                            StateBefore: before,
                            StateAfter: after,
                        }),
                    },
                };
                list.ResourceBarrier(std::slice::from_ref(&barrier));
                ManuallyDrop::drop(&mut (*barrier.Anonymous.Transition).pResource);
            };

            list.CopyBufferRegion(&gpu, 0, &src, 0, bytes);
            transition(
                D3D12_RESOURCE_STATE_COPY_DEST,
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
            );
            list.SetComputeRootSignature(&self.root);
            list.SetComputeRootUnorderedAccessView(0, gpu.GetGPUVirtualAddress());
            list.SetComputeRoot32BitConstant(1, n, 0);
            list.Dispatch(n.div_ceil(64), 1, 1);
            transition(
                D3D12_RESOURCE_STATE_UNORDERED_ACCESS,
                D3D12_RESOURCE_STATE_COPY_SOURCE,
            );
            list.CopyBufferRegion(&dst, 0, &gpu, 0, bytes);
            list.Close()?;

            let fence: ID3D12Fence = self.device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            self.queue.ExecuteCommandLists(&[Some(list.cast()?)]);
            let wait = || -> Result<()> {
                self.queue.Signal(&fence, 1)?;
                let start = Instant::now();
                loop {
                    match fence.GetCompletedValue() {
                        u64::MAX => {
                            self.device.GetDeviceRemovedReason()?;
                            bail!("D3D12 device removed");
                        }
                        0 => {
                            ensure!(
                                start.elapsed() < Duration::from_secs(10),
                                "D3D12 fence timeout"
                            );
                            std::thread::sleep(Duration::from_millis(1));
                        }
                        _ => return Ok(()),
                    }
                }
            };
            if let Err(error) = wait() {
                // Terminal probe failure. Never release memory that may still
                // be referenced by an incomplete command list before exit.
                std::mem::forget((
                    self.queue.clone(),
                    self.pipeline.clone(),
                    self.root.clone(),
                    src,
                    dst,
                    gpu,
                    allocator,
                    list,
                    fence,
                ));
                return Err(error);
            }
            let mut output = vec![0u32; input.len()];
            let mut ptr = std::ptr::null_mut();
            dst.Map(0, None, Some(&mut ptr))?;
            std::ptr::copy_nonoverlapping(ptr.cast::<u32>(), output.as_mut_ptr(), output.len());
            dst.Unmap(0, Some(&empty));
            Ok(output)
        }
    }
}
