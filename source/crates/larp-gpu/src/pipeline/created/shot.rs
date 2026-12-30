//! First-shot mesh pipelines. Keep the catalog unchanged so an opt-out restores its exact contents.
use super::{Cow, HashSet, Listed, Reader, visit_listed};

const MAX_SHOTS: usize = 64;
const WORLD: [[u32; 9]; 2] = [
    [29, 28, 28, 28, 34, 28, 0, 0, 6],
    [29, 28, 28, 28, 28, 28, 0, 0, 6],
];
const SHOWN: [u32; 9] = [29, 0, 0, 0, 0, 0, 0, 0, 1];
const WORLD_DEPTH: u32 = 20;
const D16: u32 = 55;

/// Offsets in the original stream, before host format conversion.
fn formats(bytes: &[u8]) -> Option<(usize, usize)> {
    let mut reader = Reader(bytes);
    let (mut targets, mut depth) = (None, None);
    while !reader.0.is_empty() {
        let (kind, data) = reader.subobject()?;
        let start = bytes.len() - reader.0.len() - data.len();
        match kind {
            15 if data.len() == 36 && targets.is_none() => targets = Some(start),
            16 if data.len() == 4 && depth.is_none() => depth = Some(start),
            15 | 16 => return None,
            _ => {}
        }
    }
    Some((targets?, depth?))
}

#[derive(Default)]
struct Shots<'a> {
    seen: HashSet<String>,
    pending: Vec<(String, Listed<'a>)>,
}

impl<'a> Shots<'a> {
    fn consider(&mut self, recipe: &Listed<'a>) {
        if !recipe.shaders.iter().any(|&(stage, _)| stage == "mesh") {
            return;
        }
        let Some(bytes) = recipe.state.as_deref() else { return };
        let Some((rt, ds)) = formats(bytes) else { return };
        let targets = &bytes[rt..rt + 36];
        let depth = &bytes[ds..ds + 4];
        if depth == D16.to_le_bytes() && targets == SHOWN.map(u32::to_le_bytes).as_flattened() {
            let key = recipe.key();
            if !self.seen.insert(key.clone()) {
                self.pending.retain(|(k, _)| *k != key);
            }
            return;
        }
        if self.pending.len() >= MAX_SHOTS || depth != WORLD_DEPTH.to_le_bytes()
            || !WORLD.iter().any(|world| targets == world.map(u32::to_le_bytes).as_flattened())
        {
            return;
        }
        let mut state = bytes.to_vec();
        state[rt..rt + 36].copy_from_slice(SHOWN.map(u32::to_le_bytes).as_flattened());
        state[ds..ds + 4].copy_from_slice(&D16.to_le_bytes());
        let shot = Listed { shaders: recipe.shaders.clone(), state: Some(Cow::Owned(state)), shot: true };
        let key = shot.key();
        if self.seen.insert(key.clone()) {
            self.pending.push((key, shot));
        }
    }
}

pub(super) fn visit<'a>(bytes: &'a [u8], mut visit: impl FnMut(Listed<'a>)) {
    let mut shots = Shots::default();
    visit_listed(bytes, |recipe| {
        shots.consider(&recipe);
        visit(recipe);
    });
    // Plan and worker ordinals must agree, including when an original appears after its source.
    tracing::info!(added = shots.pending.len(), "pipelines: first-shot prewarm enabled (LARP_PREWARM_SHOT=1)");
    for (_, shot) in shots.pending {
        visit(shot);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use super::super::{TAG, write_records};

    fn body(hash: u64, targets: [u32; 9], depth: u32) -> Vec<u8> {
        let mut body = vec![1, 7];
        body.extend_from_slice(&hash.to_le_bytes());
        body.push(1);
        for word in [14, 4, 3, 15, 36].into_iter().chain(targets).chain([16, 4, depth]) {
            body.extend_from_slice(&word.to_le_bytes());
        }
        body
    }

    fn scan(records: &[Vec<u8>]) -> Vec<(String, bool)> {
        let mut bytes = Vec::new();
        write_records(&mut bytes, 0, TAG, records.iter().map(Vec::as_slice)).unwrap();
        let mut keys = Vec::new();
        visit(&bytes, |recipe| keys.push((recipe.key(), recipe.shot)));
        keys
    }

    #[test]
    fn only_missing_mesh_variants_follow_the_originals() {
        let mut vertex = body(3, WORLD[0], WORLD_DEPTH);
        vertex[1] = 0;
        let records = [
            body(1, WORLD[0], WORLD_DEPTH), body(1, SHOWN, D16),
            body(2, WORLD[1], WORLD_DEPTH), body(2, WORLD[0], WORLD_DEPTH),
            vertex, body(4, WORLD[0], D16), body(5, SHOWN, WORLD_DEPTH),
        ];
        let keys = scan(&records);
        assert_eq!(keys.len(), records.len() + 1);
        assert!(keys[..records.len()].iter().all(|(_, shot)| !shot));
        assert_eq!(keys.last().unwrap(), &(scan(&[body(2, SHOWN, D16)])[0].0.clone(), true));
    }

    #[test]
    fn ambiguous_or_short_subobjects_are_ignored() {
        let mut duplicate = body(1, WORLD[0], WORLD_DEPTH);
        duplicate.extend_from_slice(&[16, 0, 0, 0, 4, 0, 0, 0, 20, 0, 0, 0]);
        let mut short = body(2, WORLD[1], WORLD_DEPTH);
        short.truncate(short.len() - 4);
        short.extend_from_slice(&WORLD_DEPTH.to_le_bytes()[..2]);
        let len = short.len();
        short[len - 6..len - 2].copy_from_slice(&2u32.to_le_bytes());
        let keys = scan(&[duplicate, short]);
        assert_eq!(keys.len(), 2);
        assert!(keys.iter().all(|(_, shot)| !shot));
    }

    #[test]
    fn derived_ordinals_are_stable_and_bounded() {
        let records: Vec<_> = (0..MAX_SHOTS + 3).map(|n| body(n as u64, WORLD[0], WORLD_DEPTH)).collect();
        let keys = scan(&records);
        assert_eq!(keys.len(), records.len() + MAX_SHOTS);
        assert_eq!(keys, scan(&records));
    }
}
