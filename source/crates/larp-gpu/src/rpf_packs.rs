//! Prepared pieces of the title's `.rpf` archives (`LARP_RPF_PACKS`): geometry, animations and navigation that the
//! baker (`larp-baker rpf-bake`) unpacked before the game and keeps as LZ4.
//!
//! The title asks a zlib piece by file offset and unpacked size. When the pack of the same archive (length and write
//! time) holds it, DirectStorage reads the pack's block in place of the archive's and the custom queue unpacks LZ4 in
//! place of zlib. Anything else, a damaged block included, takes the way it had.
//!
//! One file per GiB of an archive, `<dir>/<archive>/NNN.rpp`: a 64-byte header, the blocks at multiples of 16 bytes,
//! then 16-byte rows in the order of the archive: offset in the GiB / 16, unpacked size, stored size, place / 16.

use std::path::{Path, PathBuf};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicU64, Ordering::Relaxed},
};

use crate::{lz4, pc_dstorage as pc};

/// The folder, set by the launcher when it is there.
pub const PACKS: &str = "LARP_RPF_PACKS";
/// `0` leaves the packs alone (`[graphics] prepared_pieces = false`).
pub const SWITCH: &str = "LARP_PREPARED_PIECES";
const MAGIC: [u8; 8] = *b"HNRPF001";
const HEADER: usize = 64;
const ROW: usize = 16;
const SEGMENT_BITS: u32 = 30;
const INDEX_MOST: usize = 256 << 20;

static HITS: AtomicU64 = AtomicU64::new(0);
static MISSES: AtomicU64 = AtomicU64::new(0);
static STORED: AtomicU64 = AtomicU64::new(0);
static BYTES: AtomicU64 = AtomicU64::new(0);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Row {
    at: u32,
    raw: u32,
    stored: u32,
    place: u32,
}

/// The rows of one part, or why it is not used. `len` and `time` are the archive's, `file_len` the part's.
struct Head {
    index_at: u64,
    count: usize,
    check: u32,
}

impl Head {
    fn decode(b: &[u8], file_len: u64, len: u64, time: u64, segment: u32) -> Result<Self, &'static str> {
        let b: &[u8; HEADER] = b.try_into().map_err(|_| "a short header")?;
        let q = |at: usize| u64::from_le_bytes(b[at..at + 8].try_into().unwrap());
        let d = |at: usize| u32::from_le_bytes(b[at..at + 4].try_into().unwrap());
        if b[..8] != MAGIC || d(60) != lz4::check(&b[..60]) {
            return Err("not a pack of pieces");
        }
        if (q(8), q(16)) != (len, time) {
            return Err("made from another copy of the archive (length or write time)");
        }
        let (count, index_at) = (d(28) as usize, q(32));
        if d(24) != segment || q(48) != file_len || index_at.checked_add((count * ROW) as u64) != Some(file_len) {
            return Err("a length that does not fit");
        }
        if count * ROW > INDEX_MOST {
            return Err("an index too large");
        }
        Ok(Self { index_at, count, check: d(56) })
    }

    fn rows(&self, bytes: &[u8]) -> Result<Vec<Row>, &'static str> {
        if bytes.len() != self.count * ROW || lz4::check(bytes) != self.check {
            return Err("a damaged index");
        }
        let rows: Vec<Row> = bytes
            .chunks_exact(ROW)
            .map(|r| {
                let d = |at: usize| u32::from_le_bytes(r[at..at + 4].try_into().unwrap());
                Row { at: d(0), raw: d(4), stored: d(8), place: d(12) }
            })
            .collect();
        let inside = |r: &Row| r.raw != 0 && r.stored != 0 && (u64::from(r.place) << 4) + u64::from(r.stored) <= self.index_at;
        if !rows.iter().all(inside) || !rows.windows(2).all(|w| w[0].at < w[1].at) {
            return Err("an index out of order");
        }
        Ok(rows)
    }
}

struct Part {
    rows: Vec<Row>,
    file: pc::Archive,
}

/// The packs of one archive; a part that is absent or refused leaves its GiB to the archive.
pub struct Binding {
    parts: Vec<Option<Part>>,
}

fn row(rows: &[Row], at: u32, raw: u32) -> Option<Row> {
    rows.binary_search_by_key(&at, |r| r.at).ok().map(|i| rows[i]).filter(|r| r.raw == raw)
}

impl Binding {
    /// The prepared read in place of the zlib piece at `offset` that unpacks to `raw` bytes.
    pub fn read(&self, offset: u64, raw: u32) -> Option<pc::Read> {
        let found = (offset % 16 == 0)
            .then(|| self.parts.get((offset >> SEGMENT_BITS) as usize)?.as_ref())
            .flatten()
            .and_then(|part| {
                let at = ((offset & ((1 << SEGMENT_BITS) - 1)) >> 4) as u32;
                let r = row(&part.rows, at, raw)?;
                part.file.read_lz4(u64::from(r.place) << 4, r.stored, r.raw)
            });
        match &found {
            Some(read) => {
                HITS.fetch_add(1, Relaxed);
                BYTES.fetch_add(raw.into(), Relaxed);
                STORED.fetch_add(read.stored().into(), Relaxed);
            }
            None => _ = MISSES.fetch_add(1, Relaxed),
        }
        found
    }
}

/// What the title reads of one archive, packs or not: said when the game closes.
pub struct Tally {
    name: String,
    zlib: AtomicU64,
    zlib_bytes: AtomicU64,
    zlib_stored: AtomicU64,
    plain: AtomicU64,
    plain_bytes: AtomicU64,
}

impl Tally {
    fn new(name: String) -> Self {
        let zero = || AtomicU64::new(0);
        Self { name, zlib: zero(), zlib_bytes: zero(), zlib_stored: zero(), plain: zero(), plain_bytes: zero() }
    }

    /// One piece delivered: `stored` bytes of the archive that are `raw` bytes in the title's memory.
    pub fn add(&self, zlib: bool, stored: u32, raw: u32) {
        if zlib {
            self.zlib.fetch_add(1, Relaxed);
            self.zlib_bytes.fetch_add(raw.into(), Relaxed);
            self.zlib_stored.fetch_add(stored.into(), Relaxed);
        } else {
            self.plain.fetch_add(1, Relaxed);
            self.plain_bytes.fetch_add(raw.into(), Relaxed);
        }
    }

    fn line(&self) -> Option<(u64, String)> {
        let [zlib, raw, stored, plain, plain_raw] =
            [&self.zlib, &self.zlib_bytes, &self.zlib_stored, &self.plain, &self.plain_bytes].map(|a| a.load(Relaxed));
        let mb = |bytes: u64| bytes as f64 / 1e6;
        (zlib + plain != 0).then(|| {
            let console = if self.name.contains("_bvh4") { " console_bvh=true" } else { "" };
            let line = format!(
                "rpf_reads: archive={} zlib_pieces={zlib} zlib_stored_mb={:.1} zlib_unpacked_mb={:.1} other_pieces={plain} other_mb={:.1}{console}",
                self.name, mb(stored), mb(raw), mb(plain_raw)
            );
            (raw + plain_raw, line)
        })
    }
}

static TALLIES: Mutex<Vec<Arc<Tally>>> = Mutex::new(Vec::new());

/// The counts of the `.rpf` at `archive`, one for each path.
pub fn tally(archive: &Path) -> Option<Arc<Tally>> {
    if !archive.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf")) {
        return None;
    }
    // From the title's folder on: `pack/core_bvh4/core_bvh4.rpf`, not where it is installed.
    let path = archive.to_string_lossy().replace('\\', "/").to_ascii_lowercase();
    let name = path.rsplit_once("/game/").map_or(path.as_str(), |(_, tail)| tail);
    let mut all = TALLIES.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(known) = all.iter().find(|t| t.name == name) {
        return Some(known.clone());
    }
    let new = Arc::new(Tally::new(name.to_owned()));
    all.push(new.clone());
    Some(new)
}

fn dir() -> Option<&'static Path> {
    static DIR: OnceLock<Option<PathBuf>> = OnceLock::new();
    DIR.get_or_init(|| {
        let on = std::env::var_os(SWITCH).is_none_or(|v| v != "0");
        let dir = std::env::var_os(PACKS).filter(|v| !v.is_empty()).map(PathBuf::from)?;
        tracing::info!(dir = %dir.display(), on, "rpf_packs: prepared pieces");
        on.then_some(dir)
    })
    .as_deref()
}

pub fn summary() {
    let mut read: Vec<_> = TALLIES.lock().unwrap_or_else(|e| e.into_inner()).iter().filter_map(|t| t.line()).collect();
    read.sort_by(|a, b| b.0.cmp(&a.0));
    for (_, line) in read {
        tracing::info!("{line}");
    }
    if dir().is_some() {
        tracing::info!(
            "rpf_packs: hits={} misses={} unpacked_bytes={} stored_bytes={} damaged={}",
            HITS.load(Relaxed),
            MISSES.load(Relaxed),
            BYTES.load(Relaxed),
            STORED.load(Relaxed),
            pc::lz4_failures(),
        );
    }
}

/// The packs of `archive_path`, opened once for each archive.
pub fn bind(archive_path: &Path, archive: &pc::Archive) -> Option<Arc<Binding>> {
    type Bound = Vec<((PathBuf, u64, u64), Option<Arc<Binding>>)>;
    static BOUND: Mutex<Bound> = Mutex::new(Vec::new());
    let dir = dir()?;
    if !archive_path.extension().is_some_and(|e| e.eq_ignore_ascii_case("rpf")) {
        return None;
    }
    let key = (archive_path.to_owned(), archive.size, archive.last_write_time);
    let mut bound = BOUND.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((_, binding)) = bound.iter().find(|(k, _)| *k == key) {
        return binding.clone();
    }
    let binding = folder(dir, archive_path).and_then(|at| open(&at, archive.size, archive.last_write_time)).map(Arc::new);
    bound.push((key, binding.clone()));
    binding
}

/// `<dir>/pack/story000/story000` for `...\game\pack\story000\story000.rpf`: the longest tail that is a folder there.
fn folder(dir: &Path, archive: &Path) -> Option<PathBuf> {
    let archive = archive.with_extension("");
    let parts: Vec<_> = archive.components().filter(|c| matches!(c, std::path::Component::Normal(_))).collect();
    (0..parts.len()).map(|i| dir.join(parts[i..].iter().collect::<PathBuf>())).find(|p| p.join("000.rpp").is_file())
}

fn open(at: &Path, len: u64, time: u64) -> Option<Binding> {
    let began = std::time::Instant::now();
    let count = len.div_ceil(1 << SEGMENT_BITS) as u32;
    let parts: Vec<Option<Part>> = (0..count)
        .map(|segment| {
            let path = at.join(format!("{segment:03}.rpp"));
            if !path.is_file() {
                return None;
            }
            match part(&path, len, time, segment) {
                Ok(part) => Some(part),
                Err(why) => {
                    tracing::warn!(pack = %path.display(), why, "rpf_packs: part refused, the archive serves it");
                    None
                }
            }
        })
        .collect();
    let ready = parts.iter().flatten().count();
    let pieces: usize = parts.iter().flatten().map(|p| p.rows.len()).sum();
    tracing::info!(
        pack = %at.display(), parts = count, ready, pieces, ms = began.elapsed().as_millis() as u64,
        "rpf_packs: archive prepared"
    );
    (ready != 0).then_some(Binding { parts })
}

fn part(path: &Path, len: u64, time: u64, segment: u32) -> Result<Part, &'static str> {
    let mut head = None;
    let (_, index) = pc::read_unbuffered(path, HEADER, |bytes, file_len| {
        let h = Head::decode(bytes, file_len, len, time, segment)?;
        let place = (h.index_at, h.count * ROW);
        head = Some(h);
        Ok(place)
    })?;
    let rows = head.ok_or("no header")?.rows(&index)?;
    let file = pc::open_archive(path).ok_or("DirectStorage is off")?.map_err(|_| "DirectStorage cannot open it")?;
    Ok(Part { rows, file })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_baker_and_the_game_share_one_codec() {
        assert!(include_str!("lz4.rs") == include_str!("../../../tools/larp-baker/src/lz4.rs"), "copy lz4.rs to the other place");
        let baker = include_str!("../../../tools/larp-baker/src/rpf_bake.rs");
        for line in ["*b\"HNRPF001\"", "HEADER: usize = 64;", "ROW: usize = 16;", "SEGMENT: u64 = 1 << 30;"] {
            assert!(baker.contains(line), "{line}");
        }
    }

    #[test]
    fn reads_are_counted_by_archive_and_the_console_structures_are_named() {
        let at = |name: &str| PathBuf::from(format!(r"C:\Games\x\game\pack\{name}\{name}.rpf"));
        let bvh = tally(&at("test_bvh4")).unwrap();
        assert!(bvh.line().is_none(), "nothing read, nothing said");
        bvh.add(true, 1_000_000, 14_000_000);
        tally(&at("TEST_BVH4")).unwrap().add(false, 500_000, 500_000);
        assert_eq!(
            bvh.line().unwrap(),
            (
                14_500_000,
                "rpf_reads: archive=pack/test_bvh4/test_bvh4.rpf zlib_pieces=1 zlib_stored_mb=1.0 zlib_unpacked_mb=14.0 \
                 other_pieces=1 other_mb=0.5 console_bvh=true"
                    .to_owned()
            )
        );
        let other = tally(&at("test_levels")).unwrap();
        other.add(true, 1, 2);
        assert!(!other.line().unwrap().1.contains("console_bvh"));
        assert!(tally(Path::new(r"C:\x\game\a.ttpf")).is_none());
    }

    fn header(rows: &[u8], index_at: u64) -> [u8; HEADER] {
        let mut b = [0; HEADER];
        b[..8].copy_from_slice(&MAGIC);
        for (at, v) in [(8, 500u64), (16, 9), (32, index_at), (48, index_at + rows.len() as u64)] {
            b[at..at + 8].copy_from_slice(&v.to_le_bytes());
        }
        b[28..32].copy_from_slice(&((rows.len() / ROW) as u32).to_le_bytes());
        b[56..60].copy_from_slice(&lz4::check(rows).to_le_bytes());
        let check = lz4::check(&b[..60]);
        b[60..].copy_from_slice(&check.to_le_bytes());
        b
    }

    fn rows(all: &[[u32; 4]]) -> Vec<u8> {
        all.iter().flatten().flat_map(|w| w.to_le_bytes()).collect()
    }

    #[test]
    fn only_a_whole_pack_of_the_same_archive_is_used() {
        let bytes = rows(&[[1, 100, 40, 4], [7, 200, 60, 7]]);
        let h = header(&bytes, 176);
        let len = 176 + bytes.len() as u64;
        let head = Head::decode(&h, len, 500, 9, 0).unwrap();
        let found = head.rows(&bytes).unwrap();
        assert_eq!(row(&found, 7, 200), Some(Row { at: 7, raw: 200, stored: 60, place: 7 }));
        assert_eq!((row(&found, 7, 201), row(&found, 2, 100)), (None, None));
        for (file_len, archive, time, segment) in [(len + 1, 500, 9, 0), (len, 501, 9, 0), (len, 500, 8, 0), (len, 500, 9, 1)] {
            assert!(Head::decode(&h, file_len, archive, time, segment).is_err());
        }
        let mut bad = h;
        bad[33] ^= 1;
        assert!(Head::decode(&bad, len, 500, 9, 0).is_err());
        let mut bad = bytes.clone();
        bad[4] ^= 1;
        assert!(head.rows(&bad).is_err());
        for wrong in [rows(&[[7, 1, 1, 4], [1, 1, 1, 5]]), rows(&[[1, 1, 1, 11]]), rows(&[[1, 0, 1, 4]])] {
            let h = header(&wrong, 176);
            assert!(Head::decode(&h, 176 + wrong.len() as u64, 500, 9, 0).unwrap().rows(&wrong).is_err());
        }
    }

    /// `HNTR_TEST_RPF=<archive.rpf>` and `HNTR_TEST_PACK=<its folder of packs>`: pieces of every part, spread over it,
    /// against the archive's own zlib streams.
    #[test]
    #[ignore = "needs an archive of the title and its packs"]
    fn real_packs_hold_what_the_archive_inflates_to() {
        use std::os::windows::fs::{FileExt, MetadataExt};
        let var = |name: &str| PathBuf::from(std::env::var_os(name).expect(name));
        let (archive, packs) = (var("HNTR_TEST_RPF"), var("HNTR_TEST_PACK"));
        let source = std::fs::File::open(&archive).unwrap();
        let meta = source.metadata().unwrap();
        let (mut compared, mut bytes) = (0, 0);
        let (mut lz4_time, mut zlib_time) = (std::time::Duration::ZERO, std::time::Duration::ZERO);
        for segment in 0..meta.len().div_ceil(1 << SEGMENT_BITS) as u32 {
            let path = packs.join(format!("{segment:03}.rpp"));
            let mut head = None;
            let (_, index) = pc::read_unbuffered(&path, HEADER, |b, n| {
                let h = Head::decode(b, n, meta.len(), meta.last_write_time(), segment)?;
                let place = (h.index_at, h.count * ROW);
                head = Some(h);
                Ok(place)
            })
            .unwrap();
            let rows = head.unwrap().rows(&index).unwrap();
            let pack = std::fs::File::open(&path).unwrap();
            for r in rows.iter().step_by((rows.len() / 200).max(1)) {
                let mut stored = vec![0; r.stored as usize];
                pack.seek_read(&mut stored, u64::from(r.place) << 4).unwrap();
                let mut raw = vec![std::mem::MaybeUninit::uninit(); r.raw as usize];
                let t = std::time::Instant::now();
                assert!(lz4::unpack(&stored, &mut raw));
                lz4_time += t.elapsed();
                let raw: Vec<u8> = raw.iter().map(|b| unsafe { b.assume_init() }).collect();
                let mut packed = vec![0; r.raw as usize * 2 + 4096];
                let n = source.seek_read(&mut packed, (u64::from(segment) << SEGMENT_BITS) + (u64::from(r.at) << 4)).unwrap();
                let mut state = zlib_rs::Inflate::new(true, 15);
                let mut want = vec![0; r.raw as usize + 1];
                let t = std::time::Instant::now();
                let status = state.decompress(&packed[..n], &mut want, zlib_rs::InflateFlush::Finish);
                zlib_time += t.elapsed();
                assert!(matches!(status, Ok(zlib_rs::Status::StreamEnd)), "{status:?}");
                assert!(state.total_out() == raw.len() as u64 && want[..raw.len()] == raw[..]);
                compared += 1;
                bytes += raw.len();
            }
        }
        println!("{compared} pieces, {} MB: unpacking LZ4 {lz4_time:?}, zlib {zlib_time:?}", bytes >> 20);
        assert!(compared > 0);
    }

    /// The way the game reads them, DirectStorage and its custom queue included. Alone in its process, with
    /// `LARP_PC_DSTORAGE=1`, `LARP_RPF_PACKS=<packs-rpf>`, `HNTR_TEST_RPF=<archive.rpf>` and the DLLs beside the test.
    #[test]
    #[ignore = "needs an archive of the title, its packs and DirectStorage"]
    fn directstorage_serves_prepared_pieces_like_the_archive() {
        let path = PathBuf::from(std::env::var_os("HNTR_TEST_RPF").unwrap());
        let archive = pc::open_archive(&path).expect("DirectStorage").unwrap();
        let binding = bind(&path, &archive).expect("packs of the archive");
        let load = |read: &pc::Read| {
            let mut out = vec![0xA5u8; read.size() as usize];
            let mut batch = pc::MemoryBatch::default();
            let (tx, rx) = std::sync::mpsc::channel();
            assert!(unsafe { batch.push(read, out.as_mut_ptr()) });
            batch.submit(move |ok| _ = tx.send(ok));
            assert_eq!(rx.recv(), Ok(true));
            out
        };
        let (mut n, mut bytes, mut packed, mut zlib) = (0u32, 0u64, std::time::Duration::ZERO, std::time::Duration::ZERO);
        for (segment, part) in binding.parts.iter().enumerate() {
            let Some(part) = part else { continue };
            for r in part.rows.iter().step_by((part.rows.len() / 300).max(1)) {
                let offset = ((segment as u64) << SEGMENT_BITS) + (u64::from(r.at) << 4);
                let t = std::time::Instant::now();
                let ours = load(&binding.read(offset, r.raw).expect("a prepared piece"));
                packed += t.elapsed();
                assert!(binding.read(offset, r.raw + 1).is_none() && binding.read(offset + 16, r.raw).is_none());
                // The stream's own end is not known here: zlib leaves what follows it alone.
                let most = (archive.size - offset).min(u64::from(r.raw) + (1 << 16)) as u32;
                let t = std::time::Instant::now();
                let theirs = load(&archive.read_request(offset, most, r.raw, true).expect("the archive's piece"));
                zlib += t.elapsed();
                assert!(ours == theirs, "piece at {offset:#x}");
                (n, bytes) = (n + 1, bytes + u64::from(r.raw));
            }
        }
        println!("{n} pieces, {} MB: prepared {packed:?}, zlib {zlib:?}", bytes >> 20);
        assert!(n > 0 && pc::lz4_failures() == 0);
    }

    #[test]
    fn the_longest_tail_of_the_path_names_the_folder() {
        let dir = std::env::temp_dir().join(format!("hntr-rpf-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("pack/a/a")).unwrap();
        std::fs::create_dir_all(dir.join("a")).unwrap();
        for at in ["pack/a/a", "a"] {
            std::fs::write(dir.join(at).join("000.rpp"), []).unwrap();
        }
        assert_eq!(folder(&dir, Path::new(r"C:\x\game\pack\a\a.rpf")), Some(dir.join("pack").join("a").join("a")));
        assert_eq!(folder(&dir, Path::new(r"C:\x\game\a.rpf")), Some(dir.join("a")));
        assert_eq!(folder(&dir, Path::new(r"C:\x\game\b.rpf")), None);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
