//! VK-02 synthetic programs. No title inputs or GPU execution.
mod programs;
/// The same programs through the translator patched by directory.patch.
mod directory {
    use pengvin_directory as pengvin_shader;
    include!("programs.rs");
}
use pengvin_shader::{
    ShaderOptions, ShaderStage,
    harness::asm::{
        Arg::{Code, V},
        Mods, assemble, program,
    },
    translate_gfx10_to_spirv,
};
use std::{fs, process::Command};

fn main() {
    let validator = std::env::args_os().nth(1).expect("path to spirv-val");
    fs::create_dir_all("target/fixtures").unwrap();
    let target = programs::target();
    for (name, stage, model) in [
        ("calc", ShaderStage::Compute, 5),
        ("vert", ShaderStage::Vertex, 0),
        ("frag", ShaderStage::Pixel, 4),
    ] {
        let code = if stage == ShaderStage::Compute {
            // LDS[local_id.x] = local_id.x ^ 7, with byte address local_id.x * 4.
            program(&[
                assemble(
                    "v_lshlrev_b32",
                    Some(V(3)),
                    &[Code(130), V(0)],
                    Mods::default(),
                )
                .unwrap(),
                assemble("v_xor_b32", Some(V(4)), &[Code(135), V(0)], Mods::default()).unwrap(),
                assemble("ds_write_b32", None, &[V(3), V(4)], Mods::default()).unwrap(),
            ])
        } else {
            // Export (0,1,0,1) to position 0 or color attachment 0.
            let dest = if stage == ShaderStage::Vertex {
                12u32
            } else {
                0
            };
            program(&[
                assemble("v_mov_b32", Some(V(2)), &[Code(128)], Mods::default()).unwrap(),
                assemble("v_mov_b32", Some(V(3)), &[Code(242)], Mods::default()).unwrap(),
                vec![0xf800_080f | (dest << 4), 0x0302_0302],
            ])
        };
        let instructions = larp_shader::gfx10::decode(&code).unwrap();
        let names: Vec<_> = instructions
            .iter()
            .map(|op| op.name().expect("unknown GFX10 instruction"))
            .collect();
        println!("HNTR decoder {name}: {names:?}");
        assert_eq!(names.last(), Some(&"s_endpgm"));
        assert_eq!(names[2], if model == 5 { "ds_write_b32" } else { "exp" });
        for wave in [32u32, 64] {
            let opts = ShaderOptions {
                stage,
                target,
                wave64: wave == 64,
                vgprs: 8,
                workgroup_size: [wave, 1, 1],
                lds_bytes: if model == 5 { 256 } else { 0 },
                ps_col_format: if model == 4 { 9 } else { 0 },
                ps_shader_mask: if model == 4 { 15 } else { 0 },
                vs_pos_format: if model == 0 { 4 } else { 0 },
                ..ShaderOptions::default()
            };
            let module = translate_gfx10_to_spirv(&code, &opts).unwrap();
            assert_eq!(module.wave64, wave == 64);
            assert!(!module.uses_raw_desc && !module.uses_bvh64);
            let bytes = module.as_bytes();
            assert!(!bytes.windows(5).any(|window| window == b"RADV."));
            assert_eq!(module.words[0], 0x07230203);
            let mut entry = false;
            let mut p = 5;
            while p < module.words.len() {
                let h = module.words[p];
                let size = (h >> 16) as usize;
                assert!(size > 0 && p + size <= module.words.len());
                if h & 65535 == 15 {
                    assert_eq!(module.words[p + 1], model);
                    entry = true;
                }
                p += size;
            }
            assert!(entry);
            let path = format!("target/fixtures/{name}-{wave}.spv");
            fs::write(&path, &bytes).unwrap();
            assert!(
                Command::new(&validator)
                    .args(["--target-env", "vulkan1.3", &path])
                    .status()
                    .unwrap()
                    .success()
            );
            println!(
                "{name} wave{wave}: {} GFX10 -> {} SPIR-V bytes, model={model} valid",
                code.len(),
                bytes.len()
            );
        }
    }
    for (kind, list) in [("run", programs::translated()), ("dir", directory::translated())] {
        for (name, code, words) in list {
            let instructions = larp_shader::gfx10::decode(&code).unwrap();
            let names: Vec<_> = instructions.iter().map(|op| op.name().expect("unknown GFX10 instruction")).collect();
            let path = format!("target/fixtures/{kind}-{name}.spv");
            fs::write(&path, &words).unwrap();
            let valid = Command::new(&validator).args(["--target-env", "vulkan1.3", &path]).status().unwrap();
            assert!(valid.success());
            println!("{kind}-{name}: {} SPIR-V bytes valid{}", words.len(), if kind == "run" { format!(" {names:?}") } else { String::new() });
        }
    }
}
