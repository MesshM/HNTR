//! GFX10 programs written here, run the way the title's would be: options
//! and key ([`Shaders`]), driver ([`Pipelines`]), title memory ([`Title`]).
//! The answers are worked out in Rust, not by a translator.

use std::sync::Arc;
use std::time::Duration;

use anyhow::{Result, ensure};
use larp_spirv::harness::asm::{
    Arg::{self, Code, V},
    Mods, assemble, program,
};
use larp_spirv::{ShaderOptions, ShaderStage};

use crate::shaders::Shaders;
use crate::title::{self, PAGE, Title};
use crate::{Buffer, ComputePipeline, Device, Pipelines, Place, Queue};

fn op(name: &str, dst: Arg, src: &[Arg]) -> Result<Vec<u32>> {
    assemble(name, Some(dst), src, Mods::default()).ok_or_else(|| anyhow::anyhow!("assembling {name}"))
}
/// FLAT, global segment: `saddr` and a 32-bit VGPR offset.
fn global(opcode: u32, vdst: u32, data: u32, offset: u32, saddr: u32) -> Vec<u32> {
    vec![0x37 << 26 | opcode << 18 | 2 << 14, vdst << 24 | saddr << 16 | data << 8 | offset]
}

/// out[i] = in[i] * 3 + i for each lane, a store and a load in a hole, and
/// the load beside it. s[0:1] input, s[2:3] output, s[4:5] a hole.
fn code() -> Result<Vec<u8>> {
    const WAIT: u32 = 0xbf8c_0000;
    Ok(program(&[
        op("v_lshlrev_b32", V(1), &[Code(130), V(0)])?,
        global(12, 2, 0, 1, 0),
        vec![WAIT],
        op("v_mul_lo_u32", V(2), &[V(2), Code(131)])?,
        op("v_add_nc_u32", V(2), &[V(2), V(0)])?,
        global(28, 0, 2, 1, 4),
        vec![WAIT],
        global(12, 3, 0, 1, 4),
        op("v_lshlrev_b32", V(4), &[Code(131), V(0)])?,
        global(29, 0, 2, 4, 2),
    ]))
}

/// Four words from each lane's word on, added up; then four stored: lanes in
/// the middle read and write over a page's end. s[0:1] input, s[2:3] output.
fn wide() -> Result<Vec<u8>> {
    Ok(program(&[
        op("v_lshlrev_b32", V(1), &[Code(130), V(0)])?,
        global(14, 2, 0, 1, 0),
        vec![0xbf8c_0000],
        op("v_add_nc_u32", V(6), &[V(2), V(3)])?,
        op("v_add_nc_u32", V(6), &[V(6), V(4)])?,
        op("v_add_nc_u32", V(6), &[V(6), V(5)])?,
        op("v_mov_b32", V(7), &[V(2)])?,
        op("v_mov_b32", V(8), &[V(5)])?,
        op("v_mov_b32", V(9), &[V(0)])?,
        op("v_lshlrev_b32", V(1), &[Code(132), V(0)])?,
        global(30, 0, 6, 1, 2),
    ]))
}

/// [`wide`], its input and output each split between two copies.
fn over_page_ends(device: &Arc<Device>, queue: &Queue, title: &Title, pipeline: &Arc<ComputePipeline>, lanes: u32) -> Result<()> {
    const INPUT: u64 = 0x03_0000_0000;
    const OUTPUT: u64 = 0x04_0000_0000;
    // The input's page ends amid the lanes, the output's amid a lane's four words.
    let (before, out_before) = (u64::from(lanes) * 2, u64::from(lanes) * 8 + 8);
    let [a, b] = [Buffer::new(device, 2 * PAGE, Place::Card)?, Buffer::new(device, 2 * PAGE, Place::Card)?];
    let input: Vec<u32> = (0..lanes + 3).map(|i| i.wrapping_mul(0x9e37_79b9) ^ 0x55).collect();
    let bytes: Vec<u8> = input.iter().flat_map(|w| w.to_le_bytes()).collect();
    let (size, out_size) = (bytes.len() as u64, u64::from(lanes) * 16);
    let (upload, back) = (Buffer::new(device, size, Place::Upload)?, Buffer::new(device, out_size, Place::ReadBack)?);
    upload.write(0, &bytes)?;
    let mut batch = queue.batch()?;
    batch.copy(&upload, 0, &b, PAGE - before, before)?;
    batch.copy(&upload, before, &a, PAGE, size - before)?;
    title.map(&mut batch, INPUT, PAGE, &b, 0)?;
    title.map(&mut batch, INPUT + PAGE, PAGE, &a, PAGE)?;
    title.map(&mut batch, OUTPUT, PAGE, &a, 0)?;
    title.map(&mut batch, OUTPUT + PAGE, PAGE, &b, PAGE)?;
    let words = |address: u64| [address as u32, (address >> 32) as u32];
    title.dispatch(&mut batch, pipeline, &[words(INPUT + PAGE - before), words(OUTPUT + PAGE - out_before)].concat(), [1, 1, 1])?;
    batch.copy(&a, PAGE - out_before, &back, 0, out_before)?;
    batch.copy(&b, PAGE, &back, out_before, out_size - out_before)?;
    title.unmap(&mut batch, INPUT, 2 * PAGE)?;
    title.unmap(&mut batch, OUTPUT, 2 * PAGE)?;
    queue.wait(queue.submit(batch)?, Duration::from_secs(10))?;
    let mut got = vec![0; out_size as usize];
    back.read(0, &mut got)?;
    for (i, got) in got.chunks_exact(16).enumerate() {
        let from = &input[i..i + 4];
        let want = [from.iter().fold(0u32, |a, &b| a.wrapping_add(b)), from[0], from[3], i as u32];
        ensure!(got == want.map(u32::to_le_bytes).concat(), "over a page's end, lane {i}: {got:x?}, expected {want:x?}");
    }
    Ok(())
}

/// Runs both waves over pages scattered among two copies; what it checked.
pub fn run(device: &Arc<Device>, queue: &Queue, shaders: &Shaders, pipelines: &Arc<Pipelines>) -> Result<String> {
    // Input and output cross from one copy into the other.
    const INPUT: u64 = 0x12_3456_0000;
    const OUTPUT: u64 = 0x08_0001_0000;
    const HOLE: u64 = 0x1f_0000_0000;
    let limit = Duration::from_secs(10);
    let mut first = queue.batch()?;
    let title = Title::new(device, pipelines, &mut first)?;
    queue.submit(first)?;
    let code = code()?;
    for wave in [32u32, 64] {
        let options = ShaderOptions {
            stage: ShaderStage::Compute,
            wave64: wave == 64,
            vgprs: 8,
            workgroup_size: [wave, 1, 1],
            user_sgpr_count: 6,
            compute_rsrc2: 6 << 1,
            target: shaders.target(),
            ..ShaderOptions::default()
        };
        let made = shaders.get(&code, &options).map_err(|why| anyhow::anyhow!("{why}"))?;
        let pipeline = Arc::new(pipelines.compute(&made)?);
        let [a, b] = [Buffer::new(device, 2 * PAGE, Place::Card)?, Buffer::new(device, 2 * PAGE, Place::Card)?];
        let (upload, back) = (Buffer::new(device, 256, Place::Upload)?, Buffer::new(device, 1024, Place::ReadBack)?);
        let noted = Buffer::new(device, 16 << 10, Place::ReadBack)?;
        let input: Vec<u32> = (0..wave).map(|i| i.wrapping_mul(0x9e37_79b9) ^ wave).collect();
        upload.write(0, &input.iter().flat_map(|w| w.to_le_bytes()).collect::<Vec<_>>())?;

        // Half the input ends a page of one copy, half begins one of the other.
        let half = u64::from(wave) * 2;
        let mut batch = queue.batch()?;
        for buffer in [&a, &b] {
            batch.fill(buffer, 0, 2 * PAGE, 0xcccc_cccc)?;
        }
        batch.copy(&upload, 0, &a, 2 * PAGE - half, half)?;
        batch.copy(&upload, half, &b, 0, half)?;
        title.map(&mut batch, INPUT, PAGE, &a, PAGE)?;
        title.map(&mut batch, INPUT + PAGE, PAGE, &b, 0)?;
        title.map(&mut batch, OUTPUT, PAGE, &b, PAGE)?;
        title.map(&mut batch, OUTPUT + PAGE, PAGE, &a, 0)?;
        let words = |address: u64| [address as u32, (address >> 32) as u32];
        let user = [words(INPUT + PAGE - half), words(OUTPUT + PAGE - 2 * half), words(HOLE)].concat();
        title.dispatch(&mut batch, &pipeline, &user, [1, 1, 1])?;
        batch.copy(&b, 2 * PAGE - 2 * half, &back, 0, 2 * half)?;
        batch.copy(&a, 0, &back, 2 * half, 2 * half)?;
        title.unmap(&mut batch, INPUT, 2 * PAGE)?;
        title.unmap(&mut batch, OUTPUT, 2 * PAGE)?;
        title.take_faults(&mut batch, &noted)?;
        let ticket = queue.submit(batch)?;
        queue.wait(ticket, limit)?;

        let mut got = vec![0; 4 * half as usize];
        back.read(0, &mut got)?;
        let got: Vec<u32> = got.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
        for i in 0..wave {
            let want = [input[i as usize].wrapping_mul(3).wrapping_add(i), 0];
            ensure!(got[2 * i as usize..][..2] == want, "wave{wave} lane {i}: {:x?}, expected {want:x?}", &got[2 * i as usize..][..2]);
        }
        ensure!(title::faults(&noted)? == [(HOLE / PAGE) as u32], "faults: {:x?}", title::faults(&noted)?);

        let made = shaders.get(&wide()?, &ShaderOptions { vgprs: 12, ..options.clone() }).map_err(|why| anyhow::anyhow!("{why}"))?;
        over_page_ends(device, queue, &title, &Arc::new(pipelines.compute(&made)?), wave)?;

        // The same once the pages are gone: nothing is read or written.
        let mut batch = queue.batch()?;
        batch.fill(&a, 0, PAGE, 0xcccc_cccc)?;
        title.dispatch(&mut batch, &pipeline, &user, [1, 1, 1])?;
        batch.copy(&a, 0, &back, 0, 1024)?;
        title.take_faults(&mut batch, &noted)?;
        let ticket = queue.submit(batch)?;
        queue.wait(ticket, limit)?;
        let mut got = vec![0; 1024];
        back.read(0, &mut got)?;
        ensure!(got.iter().all(|&b| b == 0xcc), "wave{wave}: a page that was unmapped is still reached");
        ensure!(title::faults(&noted)?.len() == 5, "wave{wave}: five pages without a copy, faults {:x?}", title::faults(&noted)?);
    }
    Ok("translated program, wave32 and wave64: memory over two copies exact, also amid one access, holes read 0, faults noted, unmapped pages not reached".into())
}
