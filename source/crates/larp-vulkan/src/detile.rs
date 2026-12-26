//! The layer's own texture detile (`larp-gpu` `detile_gpu.rs`) on Vulkan:
//! the same HLSL (`shaders/detile.hlsl`), the same parameters.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};

use crate::{Access, Batch, Binding, Buffer, Device, Kernel, Place, Queue};

/// The source `detile.spv` was made from (`shaders/build.ps1`).
pub const HLSL: &str = include_str!("../shaders/detile.hlsl");

pub struct Detile(Arc<Kernel>);

/// A mip to detile: where its bytes are and go, and the shader's parameters
/// (width and height in elements, row pitch, element bytes, ...).
pub struct Work<'a> {
    pub tiled: &'a Arc<Buffer>,
    pub output: &'a Arc<Buffer>,
    pub output_at: u64,
    pub parameters: [u32; 24],
}

impl Detile {
    pub fn new(device: &Arc<Device>) -> Result<Detile> {
        Ok(Detile(Kernel::new(device, include_bytes!("../shaders/detile.spv"), 2)?))
    }

    pub fn record(&self, batch: &mut Batch, work: &Work<'_>) -> Result<()> {
        let [width, height, pitch, ..] = work.parameters;
        let bytes: Vec<u8> = work.parameters.iter().flat_map(|w| w.to_le_bytes()).collect();
        let read = Binding { buffer: work.tiled, at: 0, len: work.tiled.size(), access: Access::Read };
        let written = Binding { buffer: work.output, at: work.output_at, len: u64::from(pitch) * u64::from(height), access: Access::Write };
        batch.dispatch(&self.0, &bytes, &[read, written], [width.div_ceil(64), height, 1])
    }
}

/// Detiles `tiled` over `guard` words, the whole way from the CPU and back:
/// upload, copy to the card, detile at an offset, copy back.
pub fn round_trip(device: &Arc<Device>, queue: &Queue, detile: &Detile, tiled: &[u8], parameters: [u32; 24], guard: u32) -> Result<Vec<u8>> {
    const BEFORE: u64 = 4096;
    let len = u64::from(parameters[2]) * u64::from(parameters[1]);
    let size = tiled.len() as u64;
    ensure!(size.is_multiple_of(4), "tiled bytes are whole words");
    let (upload, card) = (Buffer::new(device, size, Place::Upload)?, Buffer::new(device, size, Place::Card)?);
    let (output, back) = (Buffer::new(device, BEFORE + len, Place::Card)?, Buffer::new(device, BEFORE + len, Place::ReadBack)?);
    upload.write(0, tiled)?;
    let mut batch = queue.batch()?;
    batch.copy(&upload, 0, &card, 0, size)?;
    batch.fill(&output, 0, BEFORE + len, guard)?;
    detile.record(&mut batch, &Work { tiled: &card, output: &output, output_at: BEFORE, parameters })?;
    batch.copy(&output, 0, &back, 0, BEFORE + len)?;
    let ticket = queue.submit(batch)?;
    queue.wait(ticket, Duration::from_secs(10))?;
    let mut bytes = vec![0; (BEFORE + len) as usize];
    back.read(0, &mut bytes)?;
    let (before, bytes) = bytes.split_at(BEFORE as usize);
    ensure!(before.chunks_exact(4).all(|w| w == guard.to_le_bytes()), "bytes before the output were written");
    Ok(bytes.to_vec())
}
