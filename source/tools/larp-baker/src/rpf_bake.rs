//! `rpf-bake`: unpacks every zlib piece of the title's `.rpf` archives once and keeps it as LZ4, so that the game
//! does not inflate geometry, animations and navigation while it is played.
//!
//! The archives' tables are not read: a piece is found as what it is, a whole zlib stream (header, end and Adler-32)
//! that starts at a multiple of 16 bytes. The game asks a piece by its file offset and its unpacked size; what is
//! not found here it inflates as before.
//!
//! An archive becomes a folder with one file per GiB of its length (`000.rpp`, ...), each complete or absent, so an
//! interrupted run goes on where it stopped. The layout is read by `crates/larp-gpu/src/rpf_packs.rs`.

use std::fs::File;
use std::io::{BufWriter, Seek, SeekFrom, Write};
use std::mem::MaybeUninit;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};

use anyhow::{Context, Result, bail, ensure};

use crate::{lz4, ttpf_bake::filetime};

pub const MAGIC: [u8; 8] = *b"HNRPF001";
pub const HEADER: usize = 64;
pub const ROW: usize = 16;
/// Bytes of an archive that one file covers: the pieces that start in them.
pub const SEGMENT: u64 = 1 << 30;
/// The game's staging buffer: a larger piece is never asked of a pack.
pub const PIECE_MOST: usize = 32 << 20;
const WINDOW: usize = 64 << 20;
const KEEP_FREE: u64 = 40 << 30;

#[derive(Debug, Default, Clone)]
pub struct Options {
    pub only: Option<String>,
    pub skip: Vec<String>,
    pub threads: Option<usize>,
    pub force: bool,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Report {
    pub archives: usize,
    pub segments: usize,
    pub kept: usize,
    pub pieces: u64,
    pub source_bytes: u64,
    pub raw_bytes: u64,
    pub packed_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub len: u64,
    pub time: u64,
    pub segment: u32,
    pub count: u32,
    pub index_at: u64,
    pub raw: u64,
    pub file_len: u64,
    pub index_check: u32,
}

impl Header {
    pub fn encode(&self) -> [u8; HEADER] {
        let mut b = [0; HEADER];
        b[..8].copy_from_slice(&MAGIC);
        for (at, v) in [(8, self.len), (16, self.time), (32, self.index_at), (40, self.raw), (48, self.file_len)] {
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        b[24..28].copy_from_slice(&self.segment.to_le_bytes());
        b[28..32].copy_from_slice(&self.count.to_le_bytes());
        b[56..60].copy_from_slice(&self.index_check.to_le_bytes());
        let check = lz4::check(&b[..60]);
        b[60..].copy_from_slice(&check.to_le_bytes());
        b
    }

    pub fn decode(b: &[u8; HEADER]) -> Option<Self> {
        let q = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        (b[..8] == MAGIC && d(60) == lz4::check(&b[..60])).then(|| Self {
            len: q(8), time: q(16), segment: d(24), count: d(28), index_at: q(32), raw: q(40), file_len: q(48), index_check: d(56),
        })
    }
}

/// Whether two bytes can start a zlib stream without a preset dictionary.
fn zlib_starts(cmf: u8, flg: u8) -> bool {
    cmf & 15 == 8 && cmf >> 4 <= 7 && flg & 0x20 == 0 && (u32::from(cmf) << 8 | u32::from(flg)).is_multiple_of(31)
}

struct Inflater(zlib_rs::Inflate);

impl Inflater {
    fn new() -> Self {
        Self(zlib_rs::Inflate::new(true, 15))
    }

    /// The whole stream at the start of `src`: `(bytes read, bytes written)`.
    fn whole(&mut self, src: &[u8], out: &mut [MaybeUninit<u8>]) -> Option<(usize, usize)> {
        use zlib_rs::{InflateFlush, Status};
        self.0.reset(true);
        loop {
            let (read, written) = (self.0.total_in() as usize, self.0.total_out() as usize);
            if written == out.len() {
                return None;
            }
            match self.0.decompress_uninit(&src[read..], &mut out[written..], InflateFlush::NoFlush) {
                Ok(Status::StreamEnd) => return Some((self.0.total_in() as usize, self.0.total_out() as usize)),
                Ok(Status::Ok) if self.0.total_in() as usize != read || self.0.total_out() as usize != written => {}
                _ => return None,
            }
        }
    }
}

struct Worker {
    window: Vec<u8>,
    raw: Vec<MaybeUninit<u8>>,
    again: Vec<MaybeUninit<u8>>,
    packed: Vec<u8>,
    inflater: Inflater,
    packer: lz4::Packer,
}

impl Worker {
    fn new() -> Self {
        Self {
            window: Vec::new(),
            // One byte more than a piece may have: a full buffer is one too large.
            raw: vec![MaybeUninit::uninit(); PIECE_MOST + 1],
            again: vec![MaybeUninit::uninit(); PIECE_MOST],
            packed: Vec::new(),
            inflater: Inflater::new(),
            packer: lz4::Packer::new(),
        }
    }

    fn segment(&mut self, source: &File, len: u64, time: u64, segment: u32, part: &Path, stop: &AtomicBool) -> Result<Header> {
        let mut out = BufWriter::with_capacity(8 << 20, File::create(part)?);
        out.write_all(&[0; HEADER])?;
        let mut rows: Vec<u8> = Vec::new();
        let (first, end) = (u64::from(segment) * SEGMENT, len.min((u64::from(segment) + 1) * SEGMENT));
        let (mut at, mut to, mut raw_total) = (first, HEADER as u64, 0u64);
        while at < end {
            ensure!(!stop.load(Relaxed), "stopped");
            let base = at;
            let have = (len - base).min((WINDOW + PIECE_MOST) as u64) as usize;
            self.window.resize(have, 0);
            read_exact_at(source, &mut self.window, base)?;
            let border = (base + WINDOW as u64).min(end);
            while at < border {
                let i = (at - base) as usize;
                let src = &self.window[i..];
                if src.len() < 8 || !zlib_starts(src[0], src[1]) {
                    at += 16;
                    continue;
                }
                let Some((read, written)) = self.inflater.whole(src, &mut self.raw) else {
                    at += 16;
                    continue;
                };
                if written == 0 {
                    at += 16;
                    continue;
                }
                // SAFETY: the inflater wrote these bytes.
                let raw = unsafe { std::slice::from_raw_parts(self.raw.as_ptr().cast::<u8>(), written) };
                self.packed.clear();
                self.packer.pack(raw, &mut self.packed);
                ensure!(lz4::unpack(&self.packed, &mut self.again[..written]), "a piece at {at:#x} does not unpack");
                // SAFETY: a successful unpack fills its output.
                let again = unsafe { std::slice::from_raw_parts(self.again.as_ptr().cast::<u8>(), written) };
                ensure!(raw == again, "a piece at {at:#x} comes back changed");
                if self.packed.len() <= PIECE_MOST {
                    for word in [((at - first) >> 4) as u32, written as u32, self.packed.len() as u32, u32::try_from(to >> 4)?] {
                        rows.extend_from_slice(&word.to_le_bytes());
                    }
                    out.write_all(&self.packed)?;
                    let next = (to + self.packed.len() as u64).next_multiple_of(16);
                    out.write_all(&[0; 16][..(next - to) as usize - self.packed.len()])?;
                    to = next;
                    raw_total += written as u64;
                }
                at = (at + read as u64).next_multiple_of(16);
            }
        }
        out.write_all(&rows)?;
        let header = Header {
            len, time, segment,
            count: (rows.len() / ROW) as u32,
            index_at: to,
            raw: raw_total,
            file_len: to + rows.len() as u64,
            index_check: lz4::check(&rows),
        };
        out.seek(SeekFrom::Start(0))?;
        out.write_all(&header.encode())?;
        out.into_inner().map_err(|e| e.into_error())?.sync_all()?;
        Ok(header)
    }
}

fn read_exact_at(file: &File, mut out: &mut [u8], mut at: u64) -> Result<()> {
    while !out.is_empty() {
        #[cfg(windows)]
        let n = std::os::windows::fs::FileExt::seek_read(file, out, at)?;
        #[cfg(not(windows))]
        let n = std::os::unix::fs::FileExt::read_at(file, out, at)?;
        ensure!(n != 0, "the archive ends early");
        out = &mut out[n..];
        at += n as u64;
    }
    Ok(())
}

/// The header of a finished segment.
pub fn finished(path: &Path) -> Option<Header> {
    let file = File::open(path).ok()?;
    let mut bytes = [0; HEADER];
    read_exact_at(&file, &mut bytes, 0).ok()?;
    Header::decode(&bytes).filter(|h| file.metadata().is_ok_and(|m| m.len() == h.file_len))
}

pub fn segment_path(out_dir: &Path, rel: &str, segment: u32) -> PathBuf {
    out_dir.join(rel).with_extension("").join(format!("{segment:03}.rpp"))
}

#[cfg(windows)]
fn free_bytes(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free: *mut u64, total: *mut u64, all: *mut u64) -> i32;
    }
    let dir: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let mut free = 0;
    // SAFETY: a terminated path and one live output; the others may be null.
    let ok = unsafe { GetDiskFreeSpaceExW(dir.as_ptr(), &mut free, std::ptr::null_mut(), std::ptr::null_mut()) };
    (ok != 0).then_some(free)
}

#[cfg(not(windows))]
fn free_bytes(_: &Path) -> Option<u64> {
    None
}

fn archives(dir: &Path, root: &Path, out: &mut Vec<(PathBuf, String)>) -> Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if entry.file_type()?.is_dir() {
            archives(&path, root, out)?;
        } else if path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf")) {
            let rel = path.strip_prefix(root)?.to_string_lossy().replace('\\', "/");
            out.push((path, rel));
        }
    }
    Ok(())
}

struct Job {
    archive: usize,
    segment: u32,
}

/// Bakes the archives under `game_dir` into `out_dir`. `tell(done, total, packed bytes)` after every segment.
pub fn bake(game_dir: &Path, out_dir: &Path, options: &Options, tell: &(dyn Fn(usize, usize, u64) + Sync)) -> Result<Report> {
    bake_with(game_dir, out_dir, options, KEEP_FREE, tell)
}

fn bake_with(game_dir: &Path, out_dir: &Path, options: &Options, keep_free: u64, tell: &(dyn Fn(usize, usize, u64) + Sync)) -> Result<Report> {
    let mut found = Vec::new();
    archives(game_dir, game_dir, &mut found)?;
    let selects = crate::ttpf_bake::selects;
    found.retain(|(_, rel)| options.only.as_ref().is_none_or(|p| selects(p, rel)) && !options.skip.iter().any(|p| selects(p, rel)));
    found.sort_by(|a, b| a.1.cmp(&b.1));
    ensure!(!found.is_empty(), "no .rpf archive to prepare under {}", game_dir.display());
    std::fs::create_dir_all(out_dir)?;
    let mut sources = Vec::new();
    let mut jobs = Vec::new();
    for (i, (path, rel)) in found.iter().enumerate() {
        let file = File::open(path).with_context(|| format!("opening {}", path.display()))?;
        let meta = file.metadata()?;
        std::fs::create_dir_all(segment_path(out_dir, rel, 0).parent().unwrap())?;
        jobs.extend((0..meta.len().div_ceil(SEGMENT) as u32).map(|segment| Job { archive: i, segment }));
        sources.push((file, meta.len(), filetime(&meta)?));
    }
    let (next, done, kept) = (AtomicUsize::new(0), AtomicUsize::new(0), AtomicUsize::new(0));
    let (pieces, raw, packed) = (AtomicU64::new(0), AtomicU64::new(0), AtomicU64::new(0));
    let stop = AtomicBool::new(false);
    let threads = options.threads.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, usize::from)).clamp(1, 64);
    let run = || -> Result<()> {
        let mut worker = None;
        while let Some(job) = jobs.get(next.fetch_add(1, Relaxed)) {
            ensure!(!stop.load(Relaxed), "stopped");
            let (file, len, time) = &sources[job.archive];
            let out = segment_path(out_dir, &found[job.archive].1, job.segment);
            let old = finished(&out).filter(|h| (h.len, h.time, h.segment) == (*len, *time, job.segment) && !options.force);
            let header = match old {
                Some(header) => {
                    kept.fetch_add(1, Relaxed);
                    header
                }
                None => {
                    if let Some(free) = free_bytes(out_dir)
                        && free < keep_free + 2 * SEGMENT * threads as u64
                    {
                        bail!("not enough room: {} GB free, {} GB have to stay free", free >> 30, keep_free >> 30);
                    }
                    let part = out.with_extension("rpp.part");
                    let made = worker.get_or_insert_with(Worker::new).segment(file, *len, *time, job.segment, &part, &stop);
                    let made = made.and_then(|h| std::fs::rename(&part, &out).map(|()| h).map_err(Into::into));
                    if made.is_err() {
                        let _ = std::fs::remove_file(&part);
                    }
                    made.with_context(|| format!("{} part {}", found[job.archive].1, job.segment))?
                }
            };
            pieces.fetch_add(header.count.into(), Relaxed);
            raw.fetch_add(header.raw, Relaxed);
            let total = packed.fetch_add(header.file_len, Relaxed) + header.file_len;
            tell(done.fetch_add(1, Relaxed) + 1, jobs.len(), total);
        }
        Ok(())
    };
    std::thread::scope(|scope| {
        let workers: Vec<_> = (0..threads.min(jobs.len()))
            .map(|_| scope.spawn(|| run().inspect_err(|_| stop.store(true, Relaxed))))
            .collect();
        let mut first: Option<anyhow::Error> = None;
        for worker in workers {
            if let Err(e) = worker.join().unwrap_or_else(|_| bail!("a worker ended by itself"))
                && first.as_ref().is_none_or(|f| f.to_string() == "stopped")
            {
                first = Some(e);
            }
        }
        first.map_or(Ok(()), Err)
    })?;
    Ok(Report {
        archives: found.len(),
        segments: jobs.len(),
        kept: kept.into_inner(),
        pieces: pieces.into_inner(),
        source_bytes: sources.iter().map(|s| s.1).sum(),
        raw_bytes: raw.into_inner(),
        packed_bytes: packed.into_inner(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zlib(data: &[u8]) -> Vec<u8> {
        let mut e = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        e.write_all(data).unwrap();
        e.finish().unwrap()
    }

    #[test]
    fn the_pieces_of_an_archive_are_found_kept_and_found_again() {
        let dir = tempfile::tempdir().unwrap();
        let (game, out) = (dir.path().join("game"), dir.path().join("out"));
        std::fs::create_dir_all(game.join("pack")).unwrap();
        let mut archive = vec![0xEEu8; 48];
        let mut want = Vec::new();
        for i in 0..40u32 {
            let data: Vec<u8> = (0..3000 + i * 777).map(|n| (n * n >> (i % 9)) as u8).collect();
            want.push((archive.len() as u64, data.clone()));
            archive.extend(zlib(&data));
            archive.resize(archive.len().next_multiple_of(16), 0);
            // Something that starts like a stream and is none.
            archive.extend([0x78, 0x9C, 1, 2, 3, 4, 5, 6, 7, 8, 9, 10, 11, 12, 13, 14]);
        }
        std::fs::write(game.join("pack/levels.rpf"), &archive).unwrap();
        std::fs::write(game.join("movies.rpf"), [1; 100]).unwrap();
        let options = Options { skip: vec!["movies.rpf".into()], threads: Some(2), ..Default::default() };
        let told = AtomicUsize::new(0);
        let report = bake_with(&game, &out, &options, 0, &|_, _, _| { told.fetch_add(1, Relaxed); }).unwrap();
        assert_eq!((report.archives, report.segments, report.kept, report.pieces), (1, 1, 0, 40));
        assert_eq!(told.into_inner(), 1);

        let path = segment_path(&out, "pack/levels.rpf", 0);
        let file = std::fs::read(&path).unwrap();
        let header = Header::decode(file[..HEADER].try_into().unwrap()).unwrap();
        assert_eq!(header.len, archive.len() as u64);
        let rows = &file[header.index_at as usize..];
        assert_eq!(lz4::check(rows), header.index_check);
        for (row, (at, data)) in rows.chunks_exact(ROW).zip(&want) {
            let d = |i: usize| u32::from_le_bytes(row[i..i + 4].try_into().unwrap()) as usize;
            assert_eq!((d(0) << 4, d(4)), (*at as usize, data.len()));
            let mut raw = vec![MaybeUninit::uninit(); d(4)];
            assert!(lz4::unpack(&file[d(12) << 4..(d(12) << 4) + d(8)], &mut raw));
            assert!(raw.iter().zip(data).all(|(a, b)| unsafe { a.assume_init() } == *b));
        }
        let again = bake_with(&game, &out, &options, 0, &|_, _, _| {}).unwrap();
        assert_eq!((again.kept, again.pieces), (1, 40));
        // A changed archive is made again; a file cut short is too.
        std::fs::write(&path, &file[..file.len() - 1]).unwrap();
        assert_eq!(bake_with(&game, &out, &options, 0, &|_, _, _| {}).unwrap().kept, 0);
        archive.push(0);
        std::fs::write(game.join("pack/levels.rpf"), &archive).unwrap();
        assert_eq!(bake_with(&game, &out, &options, 0, &|_, _, _| {}).unwrap().kept, 0);
    }

    #[test]
    fn a_disk_without_room_is_refused_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.rpf"), [0; 64]).unwrap();
        let out = dir.path().join("out");
        let e = bake_with(dir.path(), &out, &Options::default(), u64::MAX >> 8, &|_, _, _| {}).unwrap_err();
        assert!(format!("{e:#}").contains("not enough room"));
        assert!(!segment_path(&out, "a.rpf", 0).exists());
    }
}
