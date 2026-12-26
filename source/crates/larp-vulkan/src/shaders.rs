//! The title's programs as SPIR-V. One way in ([`Shaders`]) for preparation
//! ahead of a start and for creation while the title runs: the same options,
//! the same key, the same files.
//!
//! The key covers all that decides the output: this format, the translator's
//! sources, every option (the card's facts among them) and the program's
//! code. A file that is damaged or not the key's is a miss: that one program
//! is translated again and only its file is replaced. A program the
//! translator refuses is kept as refused, with the reason.
//!
//! Nothing here reads or writes D3D12's caches.

use std::collections::HashMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::{Arc, Mutex, OnceLock};

use anyhow::{Context, Result};
use larp_pipeline::{Cache, CacheKey};
use larp_spirv::{
    Addresses, Container, Descriptors, HostGfx, NativeProgram, RayNodes, ShaderOptions, ShaderStage, Target, native_programs,
    selected_native_part, translate_gfx10_to_spirv,
};

use crate::Device;

/// Format of the files. Raise it when their layout or meaning changes.
pub const FORMAT: u32 = 3;
const ID: &str = "hntr-vulkan-spirv";
const MAGIC: &[u8; 4] = b"VKS1";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Stage {
    Vertex,
    Pixel,
    Compute,
    Mesh,
    Amplification,
    Geometry,
    Other,
}

/// A translated program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program {
    pub stage: Stage,
    pub wave64: bool,
    pub workgroup: [u32; 3],
    pub spirv: Vec<u32>,
}

impl Program {
    /// The capabilities the module declares.
    pub fn capabilities(&self) -> impl Iterator<Item = u32> + '_ {
        let mut at = 5;
        std::iter::from_fn(move || {
            let head = *self.spirv.get(at)?;
            // OpCapability comes first of all.
            let named = (head & 0xffff == 17).then(|| self.spirv.get(at + 1).copied()).flatten();
            at += (head >> 16) as usize;
            named
        })
    }
    pub fn bytes(&self) -> Vec<u8> {
        self.spirv.iter().flat_map(|w| w.to_le_bytes()).collect()
    }
}

/// A program, or why there is none.
pub type Translation = std::result::Result<Arc<Program>, Arc<str>>;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Counts {
    /// Found on disk, refusals included.
    pub hits: u64,
    pub translated: u64,
    /// Files that were there and could not be used.
    pub damaged: u64,
    pub store_failures: u64,
}

pub struct Shaders {
    disk: Option<Cache>,
    root: Option<std::path::PathBuf>,
    target: Target,
    /// Programs being made, so that threads that want one wait for it.
    making: Mutex<HashMap<CacheKey, Arc<OnceLock<Translation>>>>,
    counts: [AtomicU64; 4],
}

impl Shaders {
    /// `folder`: this host's own cache folder; none keeps nothing on disk.
    pub fn open(device: &Device, folder: Option<&Path>) -> Result<Shaders> {
        Self::with(target(device), folder)
    }
    fn with(target: Target, folder: Option<&Path>) -> Result<Shaders> {
        let root = folder.map(|f| f.join("spirv"));
        let disk = root.as_ref().map(Cache::open).transpose().context("the Vulkan shader cache")?;
        Ok(Shaders { disk, root, target, making: Mutex::default(), counts: Default::default() })
    }

    /// The programs kept on disk, without the title's files. What is
    /// damaged is left out: only its owner's code can make it again.
    pub fn stored(&self) -> Result<impl Iterator<Item = Arc<Program>> + use<>> {
        let root = self.root.clone().context("no cache folder")?;
        let folders: Vec<_> = std::fs::read_dir(&root)?.filter_map(|f| f.ok()).map(|f| f.path()).collect();
        Ok(folders.into_iter().filter_map(|f| std::fs::read_dir(f).ok()).flatten().filter_map(|file| {
            let path = file.ok()?.path();
            let name = path.parent()?.file_name()?.to_str()?.to_owned() + path.file_name()?.to_str()?;
            let key = blake3::Hash::from_hex(name).ok()?;
            decode(key.as_bytes(), &std::fs::read(&path).ok()?)?.ok()
        }))
    }

    /// The target every program's options must name.
    pub fn target(&self) -> Target {
        self.target
    }
    pub fn counts(&self) -> Counts {
        let [hits, translated, damaged, store_failures] = self.counts.each_ref().map(|c| c.load(Relaxed));
        Counts { hits, translated, damaged, store_failures }
    }

    /// Every program of a shader container.
    pub fn container(&self, container: &[u8]) -> Result<Vec<Translation>> {
        let parsed = Container::parse(container)?;
        let part = selected_native_part(&parsed).context("no native program in the container")?;
        let programs = native_programs(part.data)?;
        anyhow::ensure!(!programs.is_empty(), "no native program in the container");
        Ok(programs.iter().map(|p| self.program(p)).collect())
    }

    /// One program with the options that follow from it alone. A graphics
    /// pipeline's other stages and formats can ask for others ([`Self::get`]).
    pub fn program(&self, program: &NativeProgram) -> Translation {
        let options = ShaderOptions { target: self.target, ..ShaderOptions::from_native(program) };
        self.get(&program.patched(), &options)
    }

    pub fn get(&self, code: &[u8], options: &ShaderOptions) -> Translation {
        let key = key(code, options);
        let lock = || self.making.lock().unwrap_or_else(|e| e.into_inner());
        let slot = lock().entry(key).or_default().clone();
        let made = slot.get_or_init(|| self.load_or_make(&key, code, options)).clone();
        lock().remove(&key);
        made
    }

    fn load_or_make(&self, key: &CacheKey, code: &[u8], options: &ShaderOptions) -> Translation {
        let [hits, translated, damaged, store_failures] = &self.counts;
        if let Some(disk) = &self.disk {
            match std::fs::read(disk.path_for(key)) {
                Ok(bytes) => {
                    if let Some(found) = decode(key.as_bytes(), &bytes) {
                        hits.fetch_add(1, Relaxed);
                        return found;
                    }
                    damaged.fetch_add(1, Relaxed);
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Err(_) => _ = damaged.fetch_add(1, Relaxed),
            }
        }
        let made = translate(code, options);
        translated.fetch_add(1, Relaxed);
        if let Some(disk) = &self.disk
            && disk.store(key, &encode(key.as_bytes(), &made)).is_err()
        {
            store_failures.fetch_add(1, Relaxed);
        }
        made
    }
}

/// What the translator may count on, from what this host enables: no
/// extension of a patched driver, images by index, title memory through the
/// page directory (`larp-spirv` README), rays walked in the program.
fn target(device: &Device) -> Target {
    let has = |capability| device.lacks([capability].into_iter()).is_empty();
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
        fragment_barycentric: has(5284),
        stencil_export: has(5013),
        compute_derivative_groups: [has(5288), has(5350)],
        // Registers as values, not variables: AMD's compiler takes a quarter of
        // the time over the title's compute programs, and much less memory.
        compute_ssa: true,
        ..Target::default()
    }
}

fn key(code: &[u8], options: &ShaderOptions) -> CacheKey {
    // `Debug` names every field, so an option added later is in the key too.
    let options = format!("{options:?}");
    let mut all = Vec::with_capacity(larp_spirv::SOURCE_HASH.len() + options.len() + code.len() + 16);
    for part in [larp_spirv::SOURCE_HASH.as_bytes(), options.as_bytes(), code] {
        all.extend((part.len() as u64).to_le_bytes());
        all.extend(part);
    }
    CacheKey::for_version(ID, FORMAT, &all)
}

fn translate(code: &[u8], options: &ShaderOptions) -> Translation {
    // A program the translator did not foresee must not take the title down.
    let made = catch_unwind(AssertUnwindSafe(|| translate_gfx10_to_spirv(code, options)));
    let made = match made {
        Ok(Ok(made)) => made,
        Ok(Err(e)) => return Err(e.to_string().into()),
        Err(panic) => {
            let text = panic.downcast_ref::<String>().map(String::as_str).or(panic.downcast_ref::<&str>().copied());
            return Err(format!("the translator panicked: {}", text.unwrap_or("?")).into());
        }
    };
    if made.uses_raw_desc || made.uses_bvh64 {
        return Err("needs an extension only a patched driver has".into());
    }
    // The console joins the stages before the pixels into one program; a
    // piece of one shares memory with the other, which Vulkan gives to
    // compute and mesh programs alone.
    let grouped = matches!(made.stage, ShaderStage::Compute | ShaderStage::Mesh | ShaderStage::Amplification);
    if made.stage == ShaderStage::Geometry || !grouped && shares_group_memory(&made.words) {
        return Err("one piece of a merged geometry program: it needs the other".into());
    }
    Ok(Arc::new(Program {
        stage: match made.stage {
            ShaderStage::Vertex => Stage::Vertex,
            ShaderStage::Pixel => Stage::Pixel,
            ShaderStage::Compute => Stage::Compute,
            ShaderStage::Mesh => Stage::Mesh,
            ShaderStage::Amplification => Stage::Amplification,
            ShaderStage::Geometry => Stage::Geometry,
            _ => Stage::Other,
        },
        wave64: made.wave64,
        workgroup: made.workgroup_size,
        spirv: made.words,
    }))
}

/// Whether the module names the `Workgroup` storage class in a pointer type.
fn shares_group_memory(spirv: &[u32]) -> bool {
    let mut at = 5;
    while let Some(&head) = spirv.get(at) {
        match head & 0xffff {
            32 if spirv.get(at + 2) == Some(&4) => return true,
            // Types come before the first function.
            54 => return false,
            _ => at += (head >> 16).max(1) as usize,
        }
    }
    false
}

const STAGES: [Stage; 7] =
    [Stage::Vertex, Stage::Pixel, Stage::Compute, Stage::Mesh, Stage::Amplification, Stage::Geometry, Stage::Other];

/// Magic, a digest bound to the key, then the body.
fn encode(key: &[u8; 32], made: &Translation) -> Vec<u8> {
    let mut body = Vec::new();
    match made {
        Ok(p) => {
            body.extend([1, STAGES.iter().position(|&s| s == p.stage).unwrap_or(STAGES.len() - 1) as u8, u8::from(p.wave64), 0]);
            let words: Vec<u8> = p.workgroup.iter().chain(&p.spirv).flat_map(|w| w.to_le_bytes()).collect();
            // SPIR-V is loose: the fastest level leaves about a third.
            let mut packed = vec![0; zlib_rs::compress_bound(words.len())];
            let (packed, code) = zlib_rs::compress_slice(&mut packed, &words, zlib_rs::DeflateConfig::new(1));
            assert_eq!(code, zlib_rs::ReturnCode::Ok, "the bound holds any input");
            body.extend((words.len() as u32).to_le_bytes());
            body.extend(&*packed);
        }
        Err(why) => {
            body.push(0);
            body.extend(why.as_bytes());
        }
    }
    [MAGIC.as_slice(), blake3::keyed_hash(key, &body).as_bytes(), &body].concat()
}

fn decode(key: &[u8; 32], bytes: &[u8]) -> Option<Translation> {
    let (digest, body) = bytes.strip_prefix(MAGIC)?.split_first_chunk::<32>()?;
    if blake3::keyed_hash(key, body) != *digest {
        return None;
    }
    let (&kind, rest) = body.split_first()?;
    if kind == 0 {
        return Some(Err(std::str::from_utf8(rest).ok()?.into()));
    }
    let (&[stage, wave64, _], rest) = rest.split_first_chunk::<3>()?;
    let (&size, packed) = rest.split_first_chunk::<4>()?;
    // The digest vouches for the size.
    let mut words = vec![0; u32::from_le_bytes(size) as usize];
    let (words, code) = zlib_rs::decompress_slice(&mut words, packed, zlib_rs::InflateConfig { window_bits: 15 });
    if code != zlib_rs::ReturnCode::Ok {
        return None;
    }
    let words: Vec<u32> = words.chunks_exact(4).map(|w| u32::from_le_bytes([w[0], w[1], w[2], w[3]])).collect();
    let (&workgroup, spirv) = words.split_first_chunk::<3>()?;
    if spirv.first() != Some(&0x0723_0203) {
        return None;
    }
    Some(Ok(Arc::new(Program { stage: *STAGES.get(usize::from(stage))?, wave64: wave64 != 0, workgroup, spirv: spirv.to_vec() })))
}

#[cfg(test)]
mod tests {
    use super::*;
    use larp_spirv::harness::asm::{Arg::*, Mods, assemble, program};

    fn code(value: u16) -> Vec<u8> {
        program(&[assemble("v_mov_b32", Some(V(1)), &[Code(value)], Mods::default()).unwrap()])
    }
    fn options() -> ShaderOptions {
        let target = Target { descriptors: Descriptors::Indexed, addresses: Addresses::Rebased, ray_nodes: RayNodes::Lowered, ..Target::default() };
        ShaderOptions { stage: ShaderStage::Compute, vgprs: 4, workgroup_size: [64, 1, 1], target, ..ShaderOptions::default() }
    }
    /// A folder of this test alone, removed at its end.
    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let f = std::env::temp_dir().join(format!("hntr-vulkan-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&f);
            Folder(f)
        }
        fn open(&self) -> Shaders {
            Shaders::with(options().target, Some(&self.0)).unwrap()
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    fn counts(s: &Shaders) -> [u64; 4] {
        let c = s.counts();
        [c.hits, c.translated, c.damaged, c.store_failures]
    }

    #[test]
    fn a_second_start_translates_nothing_and_gives_the_same() {
        let folder = Folder::new("warm");
        let cold = folder.open();
        let made = [128, 129].map(|v| cold.get(&code(v), &options()).unwrap());
        assert_eq!(counts(&cold), [0, 2, 0, 0]);
        let warm = folder.open();
        assert_eq!([128, 129].map(|v| warm.get(&code(v), &options()).unwrap()), made);
        assert_eq!(counts(&warm), [2, 0, 0, 0]);
    }

    #[test]
    fn only_the_damaged_program_is_made_again() {
        for harm in ["cut", "empty", "bit", "another program's"] {
            let folder = Folder::new("harm");
            let cold = folder.open();
            let made = [128, 129, 130].map(|v| cold.get(&code(v), &options()).unwrap());
            let file = |v| cold.disk.as_ref().unwrap().path_for(&key(&code(v), &options()));
            let (good, other) = (std::fs::read(file(129)).unwrap(), std::fs::read(file(130)).unwrap());
            let bad = match harm {
                "cut" => good[..good.len() / 2].to_vec(),
                "empty" => Vec::new(),
                "bit" => good.iter().enumerate().map(|(i, b)| b ^ u8::from(i == good.len() - 5)).collect(),
                _ => other,
            };
            std::fs::write(file(129), bad).unwrap();
            let next = folder.open();
            assert_eq!([128, 129, 130].map(|v| next.get(&code(v), &options()).unwrap()), made, "{harm}");
            assert_eq!(counts(&next), [2, 1, 1, 0], "{harm}");
            assert_eq!(std::fs::read(file(129)).unwrap(), good, "{harm}: the file is whole again");
        }
    }

    #[test]
    fn options_and_code_change_the_key_and_a_refusal_is_kept() {
        let (a, o) = (code(128), options());
        let other = ShaderOptions { wave64: !o.wave64, ..o.clone() };
        let target = ShaderOptions { target: Target { log2: !o.target.log2, ..o.target }, ..o.clone() };
        let keys = [key(&a, &o), key(&code(129), &o), key(&a, &other), key(&a, &target)];
        assert!((0..4).all(|i| (0..i).all(|j| keys[i] != keys[j])));

        let folder = Folder::new("refused");
        let junk = [0xffu8; 8];
        let why = folder.open().get(&junk, &o).unwrap_err();
        let warm = folder.open();
        assert_eq!(warm.get(&junk, &o).unwrap_err(), why);
        assert_eq!(counts(&warm), [1, 0, 0, 0]);
    }

    #[test]
    fn a_piece_of_a_merged_program_is_known_by_its_memory() {
        let module = |class: u32| [&[0x0723_0203, 0, 0, 0, 0][..], &[2 << 16 | 17, 1], &[4 << 16 | 32, 9, class, 8], &[5 << 16 | 54, 1, 2, 0, 3]].concat();
        assert!(shares_group_memory(&module(4)));
        assert!(!shares_group_memory(&module(7)));
        assert!(!shares_group_memory(&[0x0723_0203, 0, 0, 0, 0]));
    }

    #[test]
    fn threads_that_want_one_program_translate_it_once() {
        let folder = Folder::new("threads");
        let s = folder.open();
        let start = std::sync::Barrier::new(8);
        std::thread::scope(|t| {
            for _ in 0..8 {
                t.spawn(|| {
                    start.wait();
                    s.get(&code(128), &options()).unwrap()
                });
            }
        });
        let c = s.counts();
        assert_eq!((c.translated, c.damaged, c.store_failures), (1, 0, 0));
    }
}
