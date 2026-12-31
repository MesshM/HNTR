//! What the last load read from the archives comes to RAM ahead of the next one (`LARP_LOAD_AHEAD=1`, off).
//!
//! From the start of the game until the player stands in the world, the reads the title makes of its archives are
//! written down: which file, where and how long. At the next start a few quiet threads read the same places while the
//! game is still starting and its menu is open, in the order they were asked for. A read whose bytes are here is served
//! from RAM by a worker; any other goes to DirectStorage as always. Nothing is unpacked ahead, only read.
//!
//! The list lies in the cache folder (`load-ahead.bin`) and is written anew at every load. It holds places, no data of
//! the game. A list of another copy of the game does no harm: the bytes are read now, from the file the title has open.
//!
//! From WingVIn 0.1.22 (`crates/pengvin-hle/src/modules/dstorage/ahead.rs`), by maxwell_wingvin and the PengVIn
//! contributors, GPL-3.0-or-later. There the bytes stay in Windows' file cache, which their reads go through.
//! DirectStorage for PC reads past that cache, so here the bytes are kept in memory of our own, with a limit.

use std::collections::HashMap;
use std::fs::File;
use std::io;
use std::os::windows::fs::FileExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, RwLock};
use std::time::{Duration, Instant};

const MAGIC: &[u8; 16] = b"hntr load 0001\r\n";
const PIECE_BYTES: usize = 16;
const MOST_PIECES: usize = 400_000;
/// Pieces asked for near each other in time that may share a read.
const TOGETHER: usize = 512;
/// The longest read, and the largest hole in one.
const LARGEST: u64 = 1 << 20;
const GAP: u64 = 32 << 10;
/// Held at once at most, and the RAM left to everything else.
const MOST_HELD: u64 = 4 << 30;
const KEPT_FREE: u64 = 6 << 30;
const READERS: usize = 8;
/// The game's own start comes first.
const START_FIRST: Duration = Duration::from_secs(3);
const LOOKS: Duration = Duration::from_millis(50);
/// A load longer than this is none: the player went back to the menu.
const LONGEST: Duration = Duration::from_secs(240);

const ASLEEP: u8 = 0;
const COMING: u8 = 1;
const HERE: u8 = 2;
const GONE: u8 = 3;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Piece {
    file: u32,
    len: u32,
    at: u64,
}

impl Piece {
    fn end(&self) -> u64 {
        self.at + u64::from(self.len)
    }
}

static NOTING: AtomicBool = AtomicBool::new(false);
static SEATS: Mutex<Vec<PathBuf>> = Mutex::new(Vec::new());
static PIECES: Mutex<Vec<Piece>> = Mutex::new(Vec::new());
static CHOSEN: Mutex<Option<Instant>> = Mutex::new(None);
static AHEAD: RwLock<Option<Arc<Ahead>>> = RwLock::new(None);
static READ: AtomicU64 = AtomicU64::new(0);
static SERVED: AtomicU64 = AtomicU64::new(0);
static PULLED: AtomicU64 = AtomicU64::new(0);

fn lock<T>(own: &Mutex<T>) -> MutexGuard<'_, T> {
    own.lock().unwrap_or_else(|e| e.into_inner())
}

/// Off in the benchmark: its loads are not the player's.
pub(super) fn enabled() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| {
        std::env::var("LARP_LOAD_AHEAD").is_ok_and(|v| v.trim() == "1") && std::env::var_os("LARP_BENCH_RESULT").is_none()
    })
}

/// The number of an archive the title opened; `None` while this is off.
pub(super) fn seat(path: &Path) -> Option<u32> {
    if !enabled() {
        return None;
    }
    let mut seats = lock(&SEATS);
    let nth = seats.iter().position(|own| own == path).unwrap_or_else(|| {
        seats.push(path.to_owned());
        seats.len() - 1
    });
    u32::try_from(nth).ok()
}

fn current() -> Option<Arc<Ahead>> {
    AHEAD.read().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Writes the title's read down. Whether its bytes are here, so that a worker should serve it with [`fill`].
pub(super) fn note(file: Option<u32>, at: u64, len: u32) -> bool {
    let Some(file) = file.filter(|_| NOTING.load(Ordering::Acquire)) else { return false };
    READ.fetch_add(u64::from(len), Ordering::Relaxed);
    let mut pieces = lock(&PIECES);
    if pieces.len() < MOST_PIECES {
        pieces.push(Piece { file, len, at });
    }
    drop(pieces);
    current().is_some_and(|ahead| ahead.asked(file, at, len))
}

/// Fills `out` from RAM, if the piece at `at` is here. Each piece is given out once.
pub(super) fn fill(file: Option<u32>, at: u64, out: &mut [u8]) -> bool {
    let Some(file) = file else { return false };
    let served = current().is_some_and(|ahead| ahead.gives(file, at, out));
    if served {
        SERVED.fetch_add(out.len() as u64, Ordering::Relaxed);
    }
    served
}

/// The title reads the story data of a save: the load begins.
pub(crate) fn save_chosen() {
    if NOTING.load(Ordering::Acquire) {
        lock(&CHOSEN).get_or_insert_with(Instant::now);
    }
}

#[derive(Debug, PartialEq)]
struct List {
    paths: Vec<PathBuf>,
    pieces: Vec<Piece>,
}

fn took<'a>(rest: &mut &'a [u8], len: usize) -> Option<&'a [u8]> {
    let (own, after) = rest.split_at_checked(len)?;
    *rest = after;
    Some(own)
}

fn word(rest: &mut &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(took(rest, 4)?.try_into().ok()?))
}

impl List {
    fn decode(bytes: &[u8]) -> Option<Self> {
        let mut rest = bytes;
        if took(&mut rest, MAGIC.len())? != MAGIC {
            return None;
        }
        let files = word(&mut rest)?;
        let paths = (0..files)
            .map(|_| {
                let len = word(&mut rest)? as usize;
                Some(PathBuf::from(std::str::from_utf8(took(&mut rest, len)?).ok()?))
            })
            .collect::<Option<Vec<_>>>()?;
        if rest.len() % PIECE_BYTES != 0 {
            return None;
        }
        let pieces = rest
            .chunks_exact(PIECE_BYTES)
            .take(MOST_PIECES)
            .map(|mut own| {
                let (file, len) = (word(&mut own)?, word(&mut own)?);
                let at = u64::from_le_bytes(own.try_into().ok()?);
                (file < files && at.checked_add(u64::from(len)).is_some()).then_some(Piece { file, len, at })
            })
            .collect::<Option<Vec<_>>>()?;
        Some(Self { paths, pieces })
    }

    fn encode(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(128 * self.paths.len() + PIECE_BYTES * self.pieces.len() + 32);
        out.extend_from_slice(MAGIC);
        out.extend_from_slice(&(self.paths.len() as u32).to_le_bytes());
        for path in &self.paths {
            // A name that is not whole text gets an empty one: its reads are not brought ahead.
            let bytes = path.to_str().unwrap_or_default().as_bytes();
            out.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
            out.extend_from_slice(bytes);
        }
        for piece in &self.pieces {
            out.extend_from_slice(&piece.file.to_le_bytes());
            out.extend_from_slice(&piece.len.to_le_bytes());
            out.extend_from_slice(&piece.at.to_le_bytes());
        }
        out
    }

    fn write(&self, path: &Path) -> io::Result<()> {
        let fresh = path.with_extension("new");
        std::fs::write(&fresh, self.encode())?;
        std::fs::rename(&fresh, path)
    }
}

/// Pieces that lie close enough to be read at once.
struct Unit {
    file: u32,
    from: u64,
    end: u64,
    first: usize,
    count: usize,
    /// Pieces nobody has taken or given up yet.
    left: AtomicU32,
    bytes: Mutex<Option<Arc<Vec<u8>>>>,
}

struct Ahead {
    paths: Vec<Option<PathBuf>>,
    pieces: Vec<Piece>,
    states: Box<[AtomicU8]>,
    places: HashMap<(u32, u64), usize>,
    units: Vec<Unit>,
    next: AtomicUsize,
    held: AtomicU64,
    is_over: AtomicBool,
}

impl Ahead {
    /// `seats` gives each path of the list the number it has in this run.
    fn of(list: &List, seats: impl Fn(&Path) -> Option<u32>) -> Self {
        let mut paths: Vec<Option<PathBuf>> = Vec::new();
        let seats: Vec<Option<u32>> = list
            .paths
            .iter()
            .map(|path| {
                let own = seats(path).filter(|_| path.is_file())?;
                paths.resize(paths.len().max(own as usize + 1), None);
                paths[own as usize] = Some(path.clone());
                Some(own)
            })
            .collect();
        let mut places = HashMap::with_capacity(list.pieces.len());
        let mut pieces: Vec<Piece> = list
            .pieces
            .iter()
            .filter_map(|piece| Some(Piece { file: seats[piece.file as usize]?, ..*piece }))
            .filter(|piece| (1..=LARGEST).contains(&u64::from(piece.len)) && places.insert((piece.file, piece.at), 0).is_none())
            .collect();
        let mut units: Vec<Unit> = Vec::new();
        for (nth, batch) in pieces.chunks_mut(TOGETHER).enumerate() {
            batch.sort_unstable_by_key(|piece| (piece.file, piece.at));
            let mut is_open = false;
            for (i, piece) in batch.iter().enumerate() {
                match units.last_mut() {
                    Some(unit)
                        if is_open
                            && unit.file == piece.file
                            && piece.at <= unit.end + GAP
                            && piece.end() - unit.from <= LARGEST =>
                    {
                        unit.count += 1;
                        *unit.left.get_mut() += 1;
                        unit.end = unit.end.max(piece.end());
                    }
                    _ => units.push(Unit {
                        file: piece.file,
                        from: piece.at,
                        end: piece.end(),
                        first: nth * TOGETHER + i,
                        count: 1,
                        left: AtomicU32::new(1),
                        bytes: Mutex::new(None),
                    }),
                }
                is_open = true;
            }
        }
        for (nth, piece) in pieces.iter().enumerate() {
            places.insert((piece.file, piece.at), nth);
        }
        Self {
            paths,
            states: pieces.iter().map(|_| AtomicU8::new(ASLEEP)).collect(),
            pieces,
            places,
            units,
            next: AtomicUsize::new(0),
            held: AtomicU64::new(0),
            is_over: AtomicBool::new(false),
        }
    }

    fn unit_of(&self, nth: usize) -> &Unit {
        &self.units[self.units.partition_point(|unit| unit.first <= nth) - 1]
    }

    fn lets_go(&self, unit: &Unit) {
        if let Some(bytes) = lock(&unit.bytes).take() {
            self.held.fetch_sub(bytes.len() as u64, Ordering::AcqRel);
        }
    }

    /// The piece `nth` is taken or given up; with the last one of its unit the bytes go.
    fn leaves(&self, nth: usize) {
        let unit = self.unit_of(nth);
        if unit.left.fetch_sub(1, Ordering::AcqRel) == 1 {
            self.lets_go(unit);
        }
    }

    /// The title wants this piece now. Whether it is here; one still to come is left to the title.
    fn asked(&self, file: u32, at: u64, len: u32) -> bool {
        let Some(&nth) = self.places.get(&(file, at)) else { return false };
        if self.states[nth].load(Ordering::Acquire) == HERE {
            return self.pieces[nth].len == len;
        }
        for waiting in [ASLEEP, COMING] {
            if self.states[nth].compare_exchange(waiting, GONE, Ordering::AcqRel, Ordering::Acquire).is_ok() {
                self.leaves(nth);
                return false;
            }
        }
        // It came just now, or it was given out before.
        self.states[nth].load(Ordering::Acquire) == HERE && self.pieces[nth].len == len
    }

    fn gives(&self, file: u32, at: u64, out: &mut [u8]) -> bool {
        let Some(&nth) = self.places.get(&(file, at)) else { return false };
        if self.pieces[nth].len as usize != out.len()
            || self.states[nth].compare_exchange(HERE, GONE, Ordering::AcqRel, Ordering::Acquire).is_err()
        {
            return false;
        }
        let unit = self.unit_of(nth);
        let bytes = lock(&unit.bytes).clone();
        let from = (at - unit.from) as usize;
        let own = bytes.as_ref().and_then(|bytes| bytes.get(from..from + out.len()));
        if let Some(own) = own {
            out.copy_from_slice(own);
        }
        let came = own.is_some();
        self.leaves(nth);
        came
    }

    fn ends(&self) {
        self.is_over.store(true, Ordering::Release);
        self.units.iter().for_each(|unit| self.lets_go(unit));
    }

    /// Waits until `len` more bytes may be held. `false` when there is no RAM for it or the load is over.
    fn has_room(&self, len: u64) -> bool {
        loop {
            if self.is_over.load(Ordering::Acquire) || available_ram().is_none_or(|free| free < KEPT_FREE + len) {
                return false;
            }
            if self.held.load(Ordering::Acquire) + len <= MOST_HELD {
                return true;
            }
            std::thread::sleep(LOOKS);
        }
    }

    fn pulls(&self) {
        // A handle for each reader: Windows lets the readers of one in one after another.
        let mut files: HashMap<u32, Option<File>> = HashMap::new();
        while !self.is_over.load(Ordering::Acquire)
            && let Some(unit) = self.units.get(self.next.fetch_add(1, Ordering::Relaxed))
        {
            let len = unit.end - unit.from;
            if !self.has_room(len) {
                return;
            }
            let own = unit.first..unit.first + unit.count;
            let turns = |nth: usize, from: u8, to: u8| {
                self.states[nth].compare_exchange(from, to, Ordering::AcqRel, Ordering::Relaxed).is_ok()
            };
            let mut coming = false;
            for nth in own.clone() {
                coming |= turns(nth, ASLEEP, COMING);
            }
            if !coming {
                continue;
            }
            let file = files
                .entry(unit.file)
                .or_insert_with(|| File::open(self.paths.get(unit.file as usize)?.as_ref()?).ok());
            let bytes = file.as_ref().and_then(|file| reads(file, unit.from, len as usize));
            let came = bytes.is_some();
            if let Some(bytes) = bytes {
                self.held.fetch_add(len, Ordering::AcqRel);
                PULLED.fetch_add(len, Ordering::Relaxed);
                *lock(&unit.bytes) = Some(Arc::new(bytes));
            }
            for nth in own {
                if turns(nth, COMING, if came { HERE } else { GONE }) && !came {
                    self.leaves(nth);
                }
            }
            // The title took them all while they were read, or the load ended: nobody else lets go of them.
            if unit.left.load(Ordering::Acquire) == 0 || self.is_over.load(Ordering::Acquire) {
                self.lets_go(unit);
            }
        }
    }
}

fn reads(file: &File, mut at: u64, len: usize) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    bytes.try_reserve_exact(len).ok()?;
    bytes.resize(len, 0);
    let mut rest = &mut bytes[..];
    while !rest.is_empty() {
        match file.seek_read(rest, at) {
            Ok(n) if n > 0 => {
                at += n as u64;
                rest = &mut rest[n..];
            }
            _ => return None,
        }
    }
    Some(bytes)
}

fn available_ram() -> Option<u64> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut memory = MEMORYSTATUSEX { dwLength: size_of::<MEMORYSTATUSEX>() as u32, ..Default::default() };
    // SAFETY: `dwLength` says the struct's size and Windows fills it.
    (unsafe { GlobalMemoryStatusEx(&mut memory) } != 0).then_some(memory.ullAvailPhys)
}

/// Behind the game's own threads, which are starting it at the same time.
fn steps_back() {
    use windows_sys::Win32::System::Threading::{GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_LOWEST};
    // SAFETY: the calling thread's own handle.
    unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST) };
}

/// Starts writing down what the title reads and bringing what the last load read. Call before the title runs.
pub(super) fn start() {
    if !enabled() {
        return;
    }
    let Some(list) = std::env::var_os("LARP_CACHE_DIR").map(|dir| Path::new(&dir).join("load-ahead.bin")) else {
        tracing::warn!("load ahead: off, there is no cache folder (LARP_CACHE_DIR)");
        return;
    };
    if NOTING.swap(true, Ordering::AcqRel) {
        return;
    }
    if let Err(error) = std::thread::Builder::new().name("load ahead".into()).spawn(move || watches(&list)) {
        NOTING.store(false, Ordering::Release);
        tracing::warn!(%error, "load ahead: off, its thread did not start");
    }
}

fn watches(path: &Path) {
    steps_back();
    let began = Instant::now();
    let list = std::fs::read(path).ok().and_then(|bytes| List::decode(&bytes));
    let ahead = list.map(|list| Arc::new(Ahead::of(&list, seat)));
    if let Some(ahead) = &ahead {
        let seeks = ahead.paths.iter().flatten().next().and_then(|path| super::seek_penalty(&File::open(path).ok()?));
        let readers = if seeks == Some(false) { READERS } else { 1 };
        tracing::info!(
            reads = ahead.pieces.len(),
            mb = ahead.pieces.iter().map(|piece| u64::from(piece.len)).sum::<u64>() >> 20,
            units = ahead.units.len(),
            readers,
            "load ahead: what the last load read comes to RAM before this one"
        );
        *AHEAD.write().unwrap_or_else(|e| e.into_inner()) = Some(Arc::clone(ahead));
        for i in 0..readers {
            let ahead = Arc::clone(ahead);
            let spawned = std::thread::Builder::new().name(format!("load ahead {i}")).spawn(move || {
                steps_back();
                std::thread::sleep(START_FIRST);
                ahead.pulls();
            });
            if spawned.is_err() {
                break;
            }
        }
    }
    let chosen = waits_for_the_world();
    NOTING.store(false, Ordering::Release);
    *AHEAD.write().unwrap_or_else(|e| e.into_inner()) = None;
    if let Some(ahead) = &ahead {
        ahead.ends();
    }
    let pieces = std::mem::take(&mut *lock(&PIECES));
    let Some(chosen) = chosen else {
        tracing::info!("load ahead: the world was not reached, the last list stays");
        return;
    };
    tracing::info!(
        ms = chosen.unwrap_or(began).elapsed().as_millis() as u64,
        from = if chosen.is_some() { "save" } else { "start" },
        reads = pieces.len(),
        read_mb = READ.load(Ordering::Relaxed) >> 20,
        from_ram_mb = SERVED.load(Ordering::Relaxed) >> 20,
        pulled_mb = PULLED.load(Ordering::Relaxed) >> 20,
        "load ahead: from the save to the world"
    );
    let paths = lock(&SEATS).clone();
    if let Err(error) = (List { paths, pieces }).write(path) {
        tracing::warn!(path = %path.display(), %error, "load ahead: what this load read is not written down");
    }
}

/// Until the player stands in the world: when the save was chosen, if one was. `None` when the load came to nothing.
fn waits_for_the_world() -> Option<Option<Instant>> {
    loop {
        std::thread::sleep(LOOKS);
        let chosen = *lock(&CHOSEN);
        if in_world() {
            return Some(chosen);
        }
        if chosen.is_some_and(|chosen| chosen.elapsed() > LONGEST) {
            return None;
        }
    }
}

/// The title's own words, of the only build HNTR runs: there is a player, no loading screen and no front end.
fn in_world() -> bool {
    const FRONTEND: usize = 0x0984_8c01;
    const SCREEN: usize = 0x0745_3ed0;
    const LOCAL_PLAYER: usize = 0x0ab5_6e38;
    let Some(base) = crate::runtime::main_image() else { return false };
    // SAFETY: aligned words of the mapped image, read only.
    unsafe {
        ((base + LOCAL_PLAYER) as *const u64).read_volatile() != 0
            && ((base + SCREEN) as *const u32).read_volatile() == 0
            && ((base + FRONTEND) as *const u8).read_volatile() == 0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn piece(file: u32, at: u64, len: u32) -> Piece {
        Piece { file, len, at }
    }

    #[test]
    fn a_list_comes_back_whole_and_a_damaged_one_is_refused() {
        let list = List {
            paths: vec!["C:\\juego\\levels.rpf".into(), "C:\\juego\\añadido.rpf".into()],
            pieces: vec![piece(1, 5 << 32, 77), piece(0, 0, 4096)],
        };
        let bytes = list.encode();
        assert_eq!(List::decode(&bytes), Some(list));
        assert_eq!(List::decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(List::decode(b"something else..."), None);
        let of_no_file = List { paths: vec![], pieces: vec![piece(0, 0, 1)] };
        assert_eq!(List::decode(&of_no_file.encode()), None);
    }

    fn sample(dir: &Path) -> (Vec<u8>, List) {
        let data: Vec<u8> = (0..3_000_000u32).map(|i| (i.wrapping_mul(2_654_435_761) >> 24) as u8).collect();
        let path = dir.join("a.rpf");
        std::fs::write(&path, &data).unwrap();
        let pieces = vec![piece(0, 2_500_000, 1000), piece(0, 0, 500), piece(0, 600, 300), piece(0, 2_990_000, 20_000)];
        (data, List { paths: vec![path], pieces })
    }

    #[test]
    fn near_pieces_share_a_read_and_are_served_once() {
        let dir = std::env::temp_dir().join(format!("hntr-ahead-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (data, list) = sample(&dir);
        let ahead = Ahead::of(&list, |_| Some(0));
        assert_eq!(ahead.units.len(), 3);
        // The title is faster with this one.
        assert!(!ahead.asked(0, 2_500_000, 1000));
        ahead.pulls();
        if available_ram().unwrap() < KEPT_FREE + LARGEST {
            return;
        }
        assert!(ahead.asked(0, 0, 500) && !ahead.asked(0, 1, 500) && !ahead.asked(0, 0, 499));
        let mut out = vec![0; 500];
        assert!(ahead.gives(0, 0, &mut out));
        assert_eq!(out, data[..500]);
        assert!(!ahead.gives(0, 0, &mut out), "given out before");
        assert_eq!(ahead.held.load(Ordering::Relaxed), 900);
        let mut out = vec![0; 300];
        assert!(ahead.gives(0, 600, &mut out));
        assert_eq!(out, data[600..900]);
        assert_eq!(ahead.held.load(Ordering::Relaxed), 0, "the bytes go with the last piece");
        // Past the end of the file: not here, and the title's own read says so.
        assert!(!ahead.asked(0, 2_990_000, 20_000));
        ahead.ends();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
