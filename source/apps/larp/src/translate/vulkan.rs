//! Prepares the title's programs for the Vulkan experiment, through the call
//! the running title would make (`larp_vulkan::shaders`), into a folder of
//! its own. D3D12's caches are not read or written.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::mpsc;
use std::time::Instant;

use anyhow::{Context, Result, bail, ensure};
use larp_vulkan::shaders::{Program, Shaders, Stage};
use larp_vulkan::{Device, Pipelines};

pub struct Options {
    pub jobs: Option<usize>,
    pub limit: Option<usize>,
    pub cache: Option<PathBuf>,
    pub pipelines: bool,
    pub spirv_val: Option<PathBuf>,
    /// Take the programs the cache has in place of reading the title's files.
    pub from_cache: bool,
}

#[derive(Default)]
struct Tally {
    containers: usize,
    /// By stage and wave: programs and SPIR-V bytes.
    programs: BTreeMap<(Stage, bool), (usize, usize)>,
    /// By reason: how many, and one container.
    failures: BTreeMap<String, (usize, String)>,
    capabilities: BTreeMap<String, usize>,
    validated: usize,
    /// Seconds the driver took, SPIR-V bytes, digest: the slowest first.
    slowest: Vec<(f32, usize, String)>,
    /// Programs the driver took: compute pipelines, graphics stage by stage.
    accepted: usize,
    /// One digest over all output, whatever the order.
    output: [u8; 32],
}
impl Tally {
    fn failed(&mut self, what: &str, why: &str, name: &str) {
        // Offsets and numbers would give each program a reason of its own.
        let line = why.lines().next().unwrap_or_default();
        let plain: String = line.split(' ').map(|w| if w.starts_with("0x") || w.contains('%') { "_" } else { w }).collect::<Vec<_>>().join(" ");
        self.failures.entry(format!("{what}: {plain}")).or_insert_with(|| (0, name.into())).0 += 1;
    }
}

enum Job {
    Container(Vec<u8>, String),
    Stored(Arc<Program>),
}

/// spirv-val on one program, through a file of this thread's.
fn validate(tool: &Path, scratch: &Path, program: &Program) -> Result<()> {
    std::fs::write(scratch, program.bytes())?;
    let out = std::process::Command::new(tool).args(["--target-env", "vulkan1.3"]).arg(scratch).output()?;
    let said = String::from_utf8_lossy(&out.stderr).into_owned() + &String::from_utf8_lossy(&out.stdout);
    ensure!(out.status.success(), "{}", said.trim_start_matches("error: ").trim());
    Ok(())
}

pub fn prepare(paths: Vec<PathBuf>, options: Options) -> Result<()> {
    let paths = if options.from_cache { Vec::new() } else { crate::default_paths(paths)? };
    let cfg = larp_core::Config::load()?;
    let folder = match options.cache {
        Some(f) => f,
        None => cfg.cache_subdir("vulkan")?,
    };
    let device = Device::open(None)?;
    let shaders = Shaders::open(&device, Some(&folder))?;
    let pipelines = options.pipelines.then(|| Pipelines::open(&device, Some(&folder))).transpose()?;
    let scratch = options.spirv_val.as_ref().map(|_| std::env::temp_dir().join(format!("hntr-spirv-{}", std::process::id())));
    if let Some(s) = &scratch {
        std::fs::create_dir_all(s)?;
    }
    println!("device       {}", device.name());
    println!("cache_dir    {}", folder.display());

    let threads = options.jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| (n.get() * 3 / 4).max(1)));
    // The driver takes up to 2 GiB over one of the largest programs.
    let room = larp_gpu::free_memory().unwrap_or(0) >> 31;
    let compiling = (Mutex::new((room as usize).clamp(1, threads)), Condvar::new());
    let tally = Mutex::new(Tally::default());
    let start = Instant::now();
    let next = AtomicUsize::new(0);
    let work = |job: Job, scratch: Option<&Path>| {
        let lock = || tally.lock().unwrap_or_else(|e| e.into_inner());
        let (made, name) = match job {
            Job::Stored(p) => (vec![Ok(p)], "from the cache".to_string()),
            Job::Container(bytes, name) => match shaders.container(&bytes) {
                Ok(made) => (made, name),
                Err(e) => {
                    let mut t = lock();
                    t.containers += 1;
                    return t.failed("container", &format!("{e:#}"), &name);
                }
            },
        };
        lock().containers += 1;
        let name = name.as_str();
        for made in made {
            let program = match made {
                Ok(p) => p,
                Err(why) => {
                    lock().failed("refused", &why, name);
                    continue;
                }
            };
            let bytes = program.bytes();
            let digest = blake3::hash(&bytes);
            let checked = options.spirv_val.as_ref().zip(scratch).map(|(tool, file)| validate(tool, file, &program));
            let lacks = device.lacks(program.capabilities());
            let before = Instant::now();
            let alone = !matches!(program.stage, Stage::Geometry | Stage::Amplification | Stage::Other);
            let tried = pipelines.is_some() && lacks.is_empty() && alone;
            let piped = match &pipelines {
                Some(p) if tried => {
                    let (free, changed) = &compiling;
                    let slots = free.lock().unwrap_or_else(|e| e.into_inner());
                    *changed.wait_while(slots, |n| *n == 0).unwrap_or_else(|e| e.into_inner()) -= 1;
                    let made = match program.stage {
                        Stage::Compute => p.compute(&program).map(|_| ()),
                        _ => p.check_graphics(&program),
                    };
                    *free.lock().unwrap_or_else(|e| e.into_inner()) += 1;
                    changed.notify_one();
                    made
                }
                _ => Ok(()),
            };
            let took = before.elapsed().as_secs_f32();
            let mut t = lock();
            if tried {
                t.accepted += usize::from(piped.is_ok());
                t.slowest.push((took, bytes.len(), digest.to_hex()[..16].into()));
                t.slowest.sort_by(|a, b| b.0.total_cmp(&a.0));
                t.slowest.truncate(5);
            }
            let n = t.programs.entry((program.stage, program.wave64)).or_default();
            *n = (n.0 + 1, n.1 + bytes.len());
            t.output.iter_mut().zip(digest.as_bytes()).for_each(|(a, b)| *a ^= b);
            for l in lacks {
                *t.capabilities.entry(l).or_default() += 1;
            }
            match checked {
                Some(Ok(())) => t.validated += 1,
                Some(Err(e)) => t.failed("spirv-val", &e.to_string(), name),
                None => {}
            }
            if let Err(e) = piped {
                t.failed("pipeline", &format!("{e:#}"), name);
            }
        }
    };

    let limit = options.limit.unwrap_or(usize::MAX);
    ensure!(limit > 0, "--limit takes one or more");
    let mut found = 0;
    let scanned = std::thread::scope(|scope| {
        // A few containers wait at most, so that memory stays bounded.
        let (send, take) = mpsc::sync_channel::<Job>(threads * 4);
        let take = Arc::new(Mutex::new(take));
        for _ in 0..threads {
            let (take, work, scratch, next) = (take.clone(), &work, &scratch, &next);
            // The translator recurses; the main thread's stack size is known good.
            let run = move || {
                let file = scratch.as_ref().map(|s| s.join(format!("{}.spv", next.fetch_add(1, Relaxed))));
                loop {
                    let one = take.lock().unwrap_or_else(|e| e.into_inner()).recv();
                    let Ok(job) = one else { break };
                    work(job, file.as_deref());
                }
            };
            std::thread::Builder::new().name("vulkan-prepare".into()).stack_size(16 << 20).spawn_scoped(scope, run)?;
        }
        drop(take);
        if options.from_cache {
            for program in shaders.stored()?.take(limit) {
                found += 1;
                send.send(Job::Stored(program)).ok().context("the workers ended")?;
            }
            return Ok(());
        }
        super::prepare::scan(
            &paths,
            Some(&cfg.cache_dir),
            |bytes, hash, _| {
                if found == limit {
                    bail!("the limit is reached");
                }
                found += 1;
                send.send(Job::Container(bytes, hash.to_hex()[..16].to_string())).ok().context("the workers ended")
            },
            |files, unique| println!("scanning     {files} files, {unique} containers, {:.0?}", start.elapsed()),
        )
        .map(|_| ())
    });
    if let Some(s) = &scratch {
        let _ = std::fs::remove_dir_all(s);
    }
    if found < limit {
        scanned?;
    }
    if let Some(p) = &pipelines {
        p.save()?;
    }

    let t = tally.into_inner().unwrap_or_else(|e| e.into_inner());
    ensure!(t.containers == found, "{} of {found} containers were worked on", t.containers);
    ensure!(found > 0, "no shader containers found");
    for ((stage, wave64), (n, bytes)) in &t.programs {
        println!("{:<12} wave{}: {n} programs, {} KiB of SPIR-V", format!("{stage:?}"), if *wave64 { 64 } else { 32 }, bytes >> 10);
    }
    let mut failures: Vec<_> = t.failures.iter().collect();
    failures.sort_by_key(|(_, (n, _))| std::cmp::Reverse(*n));
    for (why, (n, example)) in failures.iter().take(25) {
        println!("failed       {n} x {why} ({example})");
    }
    for (name, n) in &t.capabilities {
        println!("lacking      {name}: {n} programs");
    }
    let c = shaders.counts();
    println!(
        "prepared     {found} containers, {} programs in {:.1?}: {} from the cache, {} translated, {} damaged files replaced, {} not stored",
        t.programs.values().map(|n| n.0).sum::<usize>(),
        start.elapsed(),
        c.hits,
        c.translated,
        c.damaged,
        c.store_failures
    );
    if options.spirv_val.is_some() {
        println!("spirv-val    {} valid", t.validated);
    }
    if let Some(p) = &pipelines {
        let c = p.counts();
        println!("driver       took {} programs", t.accepted);
        println!("pipelines    {} compute made, {} of them from the driver's cache file{}", c.made, c.hits, if c.damaged { ", which was damaged and starts anew" } else { "" });
    }
    for (took, bytes, digest) in &t.slowest {
        println!("slowest      {took:.2} s, {} KiB of SPIR-V ({digest})", bytes >> 10);
    }
    println!("output       {}", &blake3::Hash::from(t.output).to_hex()[..32]);
    let errors = larp_vulkan::validation_errors();
    ensure!(errors == 0, "{errors} Vulkan validation errors");
    ensure!(c.store_failures == 0, "{} programs could not be stored", c.store_failures);
    Ok(())
}
