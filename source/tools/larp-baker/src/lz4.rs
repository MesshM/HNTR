//! LZ4 blocks of the prepared archive pieces (`rpf_packs`), each behind a 4-byte check of its packed bytes.
//!
//! The same file is in `tools/larp-baker/src/lz4.rs`: the baker packs, the game unpacks. A test holds them equal.
//! Written for HNTR from the public block format description (lz4 `doc/lz4_Block_format.md`), no code of it.

use std::mem::MaybeUninit;

/// Bytes of the check in front of the block.
pub const CHECK: usize = 4;
const MIN_MATCH: usize = 4;
const WINDOW: usize = 65_535;
/// The format's end rules: the last match starts this far from the end, the last bytes are literals.
const MATCH_LIMIT: usize = 12;
const LAST_LITERALS: usize = 5;

/// A fast check of `bytes` against torn writes and bit rot; not a signature.
pub fn check(bytes: &[u8]) -> u32 {
    const K: [u64; 4] = [0x9E37_79B1_85EB_CA87, 0xC2B2_AE3D_27D4_EB4F, 0x1656_67B1_9E37_79F9, 0x27D4_EB2F_1656_67C5];
    let mut lanes = K;
    let mut blocks = bytes.chunks_exact(32);
    for block in &mut blocks {
        for (i, lane) in lanes.iter_mut().enumerate() {
            let word = u64::from_le_bytes(block[8 * i..8 * i + 8].try_into().unwrap());
            *lane = (*lane ^ word).wrapping_mul(K[i]).rotate_left(29);
        }
    }
    let mut h = lanes.iter().fold(bytes.len() as u64, |h, l| (h ^ l).wrapping_mul(K[0]).rotate_left(31));
    for &b in blocks.remainder() {
        h = (h ^ u64::from(b)).wrapping_mul(K[1]).rotate_left(27);
    }
    h ^= h >> 33;
    h = h.wrapping_mul(K[2]);
    (h ^ (h >> 32)) as u32
}

/// Unpacks a checked block: true only when the check holds and `out` is filled exactly.
pub fn unpack(stored: &[u8], out: &mut [MaybeUninit<u8>]) -> bool {
    let Some((head, block)) = stored.split_first_chunk::<CHECK>() else { return false };
    u32::from_le_bytes(*head) == check(block) && decompress(block, out)
}

/// Decodes one LZ4 block that fills `out` exactly. Never reads or writes outside the slices, whatever `src` holds.
/// On `false` the content of `out` is unspecified.
pub fn decompress(src: &[u8], out: &mut [MaybeUninit<u8>]) -> bool {
    let (mut s, mut d) = (0usize, 0usize);
    let (slen, dlen) = (src.len(), out.len());
    let sp = src.as_ptr();
    let dp = out.as_mut_ptr().cast::<u8>();
    loop {
        if s >= slen {
            return false;
        }
        // SAFETY: `s < slen`.
        let token = unsafe { *sp.add(s) };
        s += 1;
        let mut literals = usize::from(token >> 4);
        if literals < 15 && slen - s >= 18 && dlen - d >= 16 {
            // SAFETY: 16 bytes are left on both sides; at most 14 count, and 4 more source bytes follow them.
            unsafe { std::ptr::copy_nonoverlapping(sp.add(s), dp.add(d), 16) };
            s += literals;
            d += literals;
        } else {
            if literals == 15 && !long(src, &mut s, &mut literals) {
                return false;
            }
            if literals > slen - s || literals > dlen - d {
                return false;
            }
            // SAFETY: checked just above; the slices are disjoint.
            unsafe { std::ptr::copy_nonoverlapping(sp.add(s), dp.add(d), literals) };
            s += literals;
            d += literals;
            if s == slen {
                return d == dlen;
            }
            if slen - s < 2 {
                return false;
            }
        }
        // SAFETY: two bytes are left on either way here.
        let offset = usize::from(u16::from_le_bytes(unsafe { [*sp.add(s), *sp.add(s + 1)] }));
        s += 2;
        let mut len = usize::from(token & 15);
        if len == 15 && !long(src, &mut s, &mut len) {
            return false;
        }
        len += MIN_MATCH;
        if offset == 0 || offset > d || len > dlen - d {
            return false;
        }
        let end = d + len;
        // SAFETY: `offset <= d`, `end <= dlen`; the bytes before `d` are written. The wide steps write at most 15
        // bytes past `end`, only when they are inside `out`, and never overlap themselves (`offset >= 16`).
        unsafe {
            if offset >= 16 && dlen - end >= 16 {
                let mut at = d;
                while at < end {
                    std::ptr::copy_nonoverlapping(dp.add(at - offset), dp.add(at), 16);
                    at += 16;
                }
            } else {
                // A match that overlaps itself: the pattern doubles at every step.
                let from = d - offset;
                let mut at = d;
                while at < end {
                    let n = (end - at).min(at - from);
                    std::ptr::copy_nonoverlapping(dp.add(from), dp.add(at), n);
                    at += n;
                }
            }
        }
        d = end;
    }
}

/// Adds the length bytes behind a full nibble.
fn long(src: &[u8], s: &mut usize, len: &mut usize) -> bool {
    loop {
        let Some(&b) = src.get(*s) else { return false };
        *s += 1;
        *len += usize::from(b);
        if b != 255 {
            return true;
        }
    }
}

/// Packs blocks with hash chains; keeps its tables between blocks.
pub struct Packer {
    head: Vec<u32>,
    chain: Vec<u32>,
}

impl Default for Packer {
    fn default() -> Self {
        Self::new()
    }
}

impl Packer {
    const BITS: u32 = 16;
    const TRIES: usize = 24;

    pub fn new() -> Self {
        Self { head: vec![0; 1 << Self::BITS], chain: vec![0; WINDOW + 1] }
    }

    /// Appends the check and the block of `src` to `out`. `src` holds at least one byte and less than 2 GiB.
    pub fn pack(&mut self, src: &[u8], out: &mut Vec<u8>) {
        assert!(!src.is_empty() && src.len() < 1 << 31);
        let start = out.len();
        out.extend_from_slice(&[0; CHECK]);
        self.block(src, out);
        let check = check(&out[start + CHECK..]);
        out[start..start + CHECK].copy_from_slice(&check.to_le_bytes());
    }

    fn slot(src: &[u8], at: usize) -> usize {
        let v = u32::from_le_bytes(src[at..at + 4].try_into().unwrap());
        (v.wrapping_mul(2_654_435_761) >> (32 - Self::BITS)) as usize
    }

    /// Positions are kept plus one: 0 is none.
    fn insert(&mut self, src: &[u8], at: usize) {
        let slot = Self::slot(src, at);
        self.chain[at & WINDOW] = self.head[slot];
        self.head[slot] = at as u32 + 1;
    }

    /// The longest earlier match of `at`, longer than `best`: `(length, offset)`.
    fn find(&self, src: &[u8], at: usize, limit: usize, best: usize) -> Option<(usize, usize)> {
        let (mut best, mut found) = (best.max(MIN_MATCH - 1), None);
        let mut next = self.head[Self::slot(src, at)] as usize;
        for _ in 0..Self::TRIES {
            let Some(from) = next.checked_sub(1) else { break };
            if from >= at || at - from > WINDOW || at + best >= limit {
                break;
            }
            if src[from + best] == src[at + best] {
                let len = same(src, from, at, limit);
                if len > best {
                    (best, found) = (len, Some((len, at - from)));
                }
            }
            next = self.chain[from & WINDOW] as usize;
            if next > from {
                break;
            }
        }
        found
    }

    fn block(&mut self, src: &[u8], out: &mut Vec<u8>) {
        self.head.fill(0);
        let (mut anchor, mut at) = (0usize, 0usize);
        let last = src.len().saturating_sub(MATCH_LIMIT);
        let limit = src.len().saturating_sub(LAST_LITERALS);
        while at < last {
            let found = self.find(src, at, limit, 0);
            self.insert(src, at);
            let Some((mut len, mut offset)) = found else {
                // Long runs without a match are passed faster.
                at += 1 + ((at - anchor) >> 7);
                continue;
            };
            // One step ahead: a longer match there is worth a literal.
            while at + 1 < last && len < 256 {
                let Some((longer, other)) = self.find(src, at + 1, limit, len) else { break };
                at += 1;
                self.insert(src, at);
                (len, offset) = (longer, other);
            }
            sequence(out, &src[anchor..at], Some((len, offset)));
            let end = at + len;
            for inside in at + 1..end.min(last) {
                self.insert(src, inside);
            }
            (anchor, at) = (end, end);
        }
        sequence(out, &src[anchor..], None);
    }
}

fn same(src: &[u8], a: usize, b: usize, limit: usize) -> usize {
    let mut n = 0;
    while b + n + 8 <= limit {
        let x = u64::from_le_bytes(src[a + n..a + n + 8].try_into().unwrap());
        let y = u64::from_le_bytes(src[b + n..b + n + 8].try_into().unwrap());
        if x != y {
            return n + ((x ^ y).trailing_zeros() / 8) as usize;
        }
        n += 8;
    }
    while b + n < limit && src[a + n] == src[b + n] {
        n += 1;
    }
    n
}

fn sequence(out: &mut Vec<u8>, literals: &[u8], matched: Option<(usize, usize)>) {
    let nibble = |n: usize| n.min(15) as u8;
    let more = matched.map_or(0, |(len, _)| len - MIN_MATCH);
    out.push(nibble(literals.len()) << 4 | nibble(more));
    let rest = |out: &mut Vec<u8>, n: usize| {
        if let Some(mut n) = n.checked_sub(15) {
            while n >= 255 {
                out.push(255);
                n -= 255;
            }
            out.push(n as u8);
        }
    };
    rest(out, literals.len());
    out.extend_from_slice(literals);
    if let Some((_, offset)) = matched {
        out.extend_from_slice(&(offset as u16).to_le_bytes());
        rest(out, more);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn random(seed: &mut u64) -> u64 {
        *seed ^= *seed << 13;
        *seed ^= *seed >> 7;
        *seed ^= *seed << 17;
        *seed
    }

    fn samples() -> Vec<Vec<u8>> {
        let mut seed = 0x1234_5678_9ABC_DEF1;
        let mut all: Vec<Vec<u8>> = [1, 2, 4, 5, 11, 12, 13, 16, 17, 31, 64, 300].iter().map(|&n| vec![7; n]).collect();
        for n in [1usize, 13, 64, 1000, 70_000, 300_000] {
            all.push((0..n).map(|_| random(&mut seed) as u8).collect());
            all.push((0..n).map(|_| (random(&mut seed) % 3) as u8).collect());
            all.push((0..n).map(|i| (i / 7) as u8).collect());
            for period in [1usize, 2, 3, 6, 8, 12, 15, 16, 17, 33] {
                all.push((0..n).map(|i| (i % period) as u8 ^ if random(&mut seed) % 97 == 0 { 0x55 } else { 0 }).collect());
            }
        }
        all
    }

    fn unpacked(stored: &[u8], len: usize) -> Option<Vec<u8>> {
        // Room behind the output shows a write past it.
        let mut out = vec![MaybeUninit::new(0xA5u8); len + 64];
        let ok = unpack(stored, &mut out[..len]);
        // SAFETY: every byte was set above.
        let out: Vec<u8> = out.iter().map(|b| unsafe { b.assume_init() }).collect();
        assert!(out[len..].iter().all(|&b| b == 0xA5), "written past the end");
        ok.then(|| out[..len].to_vec())
    }

    #[test]
    fn what_is_packed_comes_back() {
        let mut packer = Packer::new();
        for data in samples() {
            let mut stored = Vec::new();
            packer.pack(&data, &mut stored);
            assert_eq!(unpacked(&stored, data.len()).as_deref(), Some(&data[..]), "{} bytes", data.len());
            assert!(unpacked(&stored, data.len() + 1).is_none());
            assert!(unpacked(&stored, data.len() - 1).is_none());
        }
    }

    #[test]
    fn a_changed_or_cut_block_is_refused() {
        let data: Vec<u8> = (0..5000u32).map(|i| (i * i >> 5) as u8).collect();
        let mut stored = Vec::new();
        Packer::new().pack(&data, &mut stored);
        for at in 0..stored.len() {
            let mut bad = stored.clone();
            bad[at] ^= 0x10;
            assert!(unpacked(&bad, data.len()).is_none(), "byte {at}");
        }
        for len in 0..stored.len() {
            assert!(unpacked(&stored[..len], data.len()).is_none());
        }
    }

    #[test]
    fn bytes_that_are_no_block_never_leave_the_buffers() {
        let mut seed = 99;
        for round in 0..60_000usize {
            let src: Vec<u8> = (0..round % 90)
                .map(|_| if random(&mut seed) % 3 == 0 { [0, 1, 0x1F, 0xF0, 0xFF][(random(&mut seed) % 5) as usize] } else { random(&mut seed) as u8 })
                .collect();
            let len = (random(&mut seed) % 400) as usize;
            let mut out = vec![MaybeUninit::new(0xA5u8); len + 64];
            decompress(&src, &mut out[..len]);
            // SAFETY: every byte was set above.
            assert!(out[len..].iter().all(|b| unsafe { b.assume_init() } == 0xA5));
        }
    }
}
