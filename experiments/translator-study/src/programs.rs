// GFX10 programs the probe runs (`hntr-vk-probe spirv`). Their results are
// checked there against plain Rust, not against either translator.
// Title addresses are offsets into one block ("arena") bound in set 0.
use pengvin_shader::{
    Addresses, Descriptors, HostGfx, RayNodes, ShaderOptions, ShaderStage, Target,
    harness::asm::{
        Arg::{self, Code, S, V},
        Mods, assemble, program,
    },
    translate_gfx10_to_spirv,
};

/// Core Vulkan only: no driver-private image, buffer or ray instructions.
pub fn target() -> Target {
    Target {
        gfx: HostGfx::Gfx12,
        descriptors: Descriptors::Indexed,
        addresses: Addresses::Rebased,
        ray_nodes: RayNodes::Lowered,
        turns: false,
        log2: false,
        keeps_nan_payloads: false,
        rounds_halves_toward_zero: false,
        pack_half_not_rtz: true,
        ..Target::default()
    }
}

/// Name, GFX10 code and SPIR-V of each program.
pub fn translated() -> Vec<(String, Vec<u8>, Vec<u8>)> {
    let done = all(target()).into_iter().map(|(name, code, opts)| {
        let module = translate_gfx10_to_spirv(&code, &opts).unwrap_or_else(|e| panic!("{name}: {e}"));
        assert!(!module.uses_raw_desc && !module.uses_bvh64, "{name}: needs the patched driver");
        (name, code, module.as_bytes())
    });
    done.collect()
}

fn op(name: &str, dst: Arg, src: &[Arg]) -> Vec<u32> {
    assemble(name, Some(dst), src, Mods::default()).unwrap_or_else(|| panic!("assembling {name}"))
}
/// SMEM: `count_log2` 0..4, the base an SGPR pair or a V#.
fn smem(opcode: u32, dst: u32, base: u32, offset: u32) -> Vec<u32> {
    vec![0x3d << 26 | opcode << 18 | dst << 6 | base >> 1, 0x7d << 25 | offset]
}
/// FLAT, global segment, `saddr` + 32-bit VGPR offset.
fn global(opcode: u32, vdst: u32, data: u32, offset: u32, saddr: u32) -> Vec<u32> {
    vec![0x37 << 26 | opcode << 18 | 2 << 14, vdst << 24 | saddr << 16 | data << 8 | offset]
}
/// global_atomic_add that gives the value before.
fn counted(vdst: u32, data: u32, offset: u32, saddr: u32) -> Vec<u32> {
    let mut w = global(0x32, vdst, data, offset, saddr);
    w[0] |= 1 << 16;
    w
}
fn image(opcode: u32, data: u32, coords: u32, tsharp: u32) -> Vec<u32> {
    vec![0x3c << 26 | opcode << 18 | 0xf << 8 | 1 << 3, (tsharp >> 2) << 16 | data << 8 | coords]
}
fn export(target: u32, done: bool, v: u32) -> Vec<u32> {
    vec![0xf800_000f | target << 4 | u32::from(done) << 11, v | (v + 1) << 8 | (v + 2) << 16 | (v + 3) << 24]
}
const WAIT: u32 = 0xbf8c_0000;

fn all(target: Target) -> Vec<(String, Vec<u8>, ShaderOptions)> {
    let mut out = Vec::new();
    for wave in [32u32, 64] {
        // s[0:1] constants, s[2:3] output, s[4:7] V#, s8 group.
        let calc = program(&[
            smem(0, 12, 0, 0x10),  // s_load_dword
            smem(8, 13, 4, 4),     // s_buffer_load_dword
            vec![WAIT],
            op("v_mov_b32", V(1), &[S(8)]),
            op("v_lshlrev_b32", V(1), &[Code(128 + wave.trailing_zeros() as u16), V(1)]),
            op("v_or_b32", V(1), &[V(1), V(0)]),
            vec![0x38 << 26 | 0xc << 18 | 1 << 13, 0x80 << 24 | 1 << 16 | 2 << 8 | 1], // buffer_load_dword v2, v1, s[4:7], idxen
            vec![WAIT],
            op("v_mul_lo_u32", V(2), &[V(2), S(12)]),
            op("v_add_nc_u32", V(2), &[S(13), V(2)]),
            op("v_xor_b32", V(2), &[V(1), V(2)]),
            op("v_mbcnt_lo_u32_b32", V(3), &[Code(193), Code(128)]),
            op("v_mbcnt_hi_u32_b32", V(3), &[Code(193), V(3)]),
            op("v_readfirstlane_b32", S(9), &[V(1)]),
            op("v_mov_b32", V(4), &[S(9)]),
            op("v_mov_b32", V(5), &[S(12)]),
            op("v_lshlrev_b32", V(6), &[Code(132), V(1)]),
            global(30, 0, 2, 6, 2), // global_store_dwordx4
        ]);
        let base = ShaderOptions { target, wave64: wave == 64, vgprs: 16, ..ShaderOptions::default() };
        out.push((
            format!("calc-{wave}"),
            calc,
            ShaderOptions {
                stage: ShaderStage::Compute,
                workgroup_size: [wave, 1, 1],
                user_sgpr_count: 8,
                compute_rsrc2: 8 << 1 | 1 << 7,
                ..base.clone()
            },
        ));
        // s[0:1] a page without a copy, s[2:3] output, s[4:5] a counter: a store
        // and an atomic that go nowhere, what they leave, and an atomic that counts.
        let holes = program(&[
            op("v_lshlrev_b32", V(1), &[Code(130), V(0)]),
            op("v_or_b32", V(2), &[Code(192), V(0)]),
            global(28, 0, 2, 1, 0),
            vec![WAIT],
            global(12, 4, 0, 1, 0),
            op("v_mov_b32", V(9), &[Code(128)]),
            counted(5, 2, 9, 0),
            counted(6, 2, 9, 4),
            vec![WAIT],
            op("v_mov_b32", V(7), &[V(2)]),
            op("v_lshlrev_b32", V(8), &[Code(132), V(0)]),
            global(30, 0, 4, 8, 2),
        ]);
        out.push((
            format!("holes-{wave}"),
            holes,
            ShaderOptions {
                stage: ShaderStage::Compute,
                workgroup_size: [wave, 1, 1],
                user_sgpr_count: 6,
                compute_rsrc2: 6 << 1,
                ..base.clone()
            },
        ));
        // s[0:1] a table of image descriptors: element 1 is read, element 2 written.
        let images = program(&[
            smem(3, 8, 0, 32),
            smem(3, 16, 0, 64),
            vec![WAIT],
            image(0, 4, 0, 8),
            vec![WAIT],
            op("v_add_f32", V(4), &[Code(242), V(4)]),
            image(8, 4, 0, 16),
        ]);
        out.push((
            format!("image-{wave}"),
            images,
            ShaderOptions {
                stage: ShaderStage::Compute,
                workgroup_size: [8, 8, 1],
                user_sgpr_count: 2,
                compute_rsrc2: 2 << 1,
                ..base.clone()
            },
        ));
        // s[0:1] vertices: position, then colour, four floats each.
        let vertex = program(&[
            op("v_lshlrev_b32", V(4), &[Code(133), V(0)]),
            global(14, 8, 0, 4, 0),
            op("v_add_nc_u32", V(4), &[Code(144), V(4)]),
            global(14, 12, 0, 4, 0),
            vec![WAIT],
            export(12, true, 8),
            export(32, false, 12),
        ]);
        out.push((
            format!("vert-{wave}"),
            vertex,
            ShaderOptions { stage: ShaderStage::Vertex, user_sgpr_count: 2, vs_pos_format: 4, ..base.clone() },
        ));
        let interp = |code: u32, chan: u32, vsrc: u32| vec![0x32 << 26 | (4 + chan) << 18 | code << 16 | chan << 8 | vsrc];
        let mut pixel: Vec<_> = (0..4).flat_map(|c| [interp(0, c, 0), interp(1, c, 1)]).collect();
        let mut end = export(0, true, 4);
        end[0] |= 1 << 12;
        pixel.push(end);
        out.push((
            format!("frag-{wave}"),
            program(&pixel),
            ShaderOptions {
                stage: ShaderStage::Pixel,
                ps_input_addr: 2, // perspective, pixel centre, in v[0:1]
                ps_in_control: 1,
                ps_input_cntl: vec![0],
                ps_col_format: 9,
                ps_shader_mask: 15,
                ..base
            },
        ));
    }
    out
}
