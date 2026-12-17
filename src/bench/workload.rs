use super::capacity::Mix;
use crate::{Batch, Pair, digest, panel::Panel};
use serde::Serialize;
use sha2::{Digest, Sha256};

pub const SEED: u64 = 0x574b_3037;
const CELLS: [(usize, u8); 4] = [(150, 1), (150, 5), (1000, 1), (1000, 5)];
const SIZES: [usize; 5] = [1, 32, 256, 2048, 8192];

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Source {
    Synthetic,
    MaizeDevelopment,
}

#[derive(Clone, Copy, Debug, Serialize)]
pub struct Workload {
    pub source: Source,
    pub layout: &'static str,
    pub length: Option<usize>,
    pub edit_percent: Option<u8>,
    pub pairs: usize,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mix: Option<Mix>,
}

pub fn plan(source: Source, full: bool) -> Vec<Workload> {
    let mut workloads = vec![];
    let groups = match source {
        Source::Synthetic => CELLS.map(|(len, rate)| (len, Some(rate))).to_vec(),
        Source::MaizeDevelopment => vec![(150, None), (1000, None)],
    };
    for pairs in SIZES {
        for &(length, edit_percent) in &groups {
            let smoke = match source {
                Source::Synthetic => matches!(
                    (pairs, length, edit_percent),
                    (1, 150, Some(1)) | (32, 1000, Some(5))
                ),
                Source::MaizeDevelopment => pairs == 32,
            };
            if full || smoke {
                workloads.push(Workload {
                    source,
                    layout: "grouped",
                    length: Some(length),
                    edit_percent,
                    pairs,
                    mix: None,
                });
            }
        }
        if full || pairs == 32 {
            workloads.push(Workload {
                source,
                layout: "mixed",
                length: None,
                edit_percent: None,
                pairs,
                mix: None,
            });
        }
    }
    workloads
}

type Sequences = (Vec<u8>, Vec<u8>);

// SplitMix64, keyed by cell and row so a larger batch extends the same prefix.
fn synthetic(length: usize, rate: u8, row: usize) -> Sequences {
    let state = SEED ^ ((length as u64) << 40) ^ (u64::from(rate) << 32) ^ row as u64;
    generate(length, state, 1000, u64::from(rate))
}

pub(super) fn splitmix64(mut state: u64) -> impl FnMut() -> u64 {
    move || {
        state = state.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = state;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }
}

// Ten event buckets (8 substitutions, 1 insertion, 1 deletion). Keep
// WK07's draw modulus intact; WK15 uses 100,000 for integer basis points.
pub(super) fn generate(length: usize, state: u64, modulus: u64, rate: u64) -> Sequences {
    let mut next = splitmix64(state);
    let mut query = Vec::with_capacity(length);
    let mut candidate = Vec::with_capacity(length);
    for _ in 0..length {
        let i = next() as usize % 4;
        let base = b"ACGT"[i];
        query.push(base);
        // One event per original position at most. Never substitute a match.
        match next() % modulus / rate {
            0..=7 => candidate.push(b"ACGT"[(i + 1 + next() as usize % 3) % 4]),
            8 => candidate.extend([b"ACGT"[next() as usize % 4], base]),
            9 => {}
            _ => candidate.push(base),
        }
    }
    (query, candidate)
}

fn maize(work: Workload) -> Result<Vec<Sequences>, String> {
    let manifest = Panel::primary()?;
    let mut short = Vec::new();
    let mut long = Vec::new();
    for row in manifest.rows().filter(|r| r.split == "development") {
        if !(1..=8).contains(&row.chromosome) {
            return Err("invalid development split".into());
        }
        let rows = if row.length == 150 {
            &mut short
        } else {
            &mut long
        };
        rows.push((row.query.to_vec(), row.candidate.to_vec()));
    }
    let mut data: Vec<_> = match work.length {
        Some(150) => short,
        Some(1000) => long,
        _ => short
            .into_iter()
            .zip(long)
            .flat_map(|(a, b)| [a, b])
            .collect(),
    };
    if data.len() < work.pairs {
        return Err("incomplete development panel".into());
    }
    data.truncate(work.pairs);
    Ok(data)
}

pub struct Inputs(pub(super) Vec<Sequences>);

impl Workload {
    pub fn unavailable(self) -> Option<&'static str> {
        if !SIZES.contains(&self.pairs) {
            return Some("unsupported batch size");
        }
        if self.mix.is_some() {
            return (self.source != Source::Synthetic
                || self.layout != "controlled"
                || self.length != Some(1000)
                || self.edit_percent.is_some())
            .then_some("unsupported controlled workload");
        }
        match (self.source, self.layout, self.length, self.edit_percent) {
            (_, "mixed", None, None) => {}
            (Source::Synthetic, "alternating", Some(150), None) => {}
            (Source::Synthetic, "identical", Some(1000), Some(0)) => {}
            (Source::Synthetic, "grouped", Some(n), Some(rate)) if CELLS.contains(&(n, rate)) => {}
            (Source::MaizeDevelopment, "grouped", Some(150 | 1000), None) => {}
            _ => return Some("unsupported workload"),
        }
        if self.length.is_none() && self.pairs == 1 {
            return Some("a singleton cannot mix workloads");
        }
        if self.source == Source::MaizeDevelopment {
            // Frozen v1 quotas: 8 chromosomes × 10 loci × 2 founders per length.
            let available = if self.length.is_some() { 160 } else { 320 };
            if self.pairs > available {
                return Some("insufficient distinct development rows; no padding");
            }
        }
        None
    }

    pub fn inputs(self) -> Result<Inputs, String> {
        if let Some(reason) = self.unavailable() {
            return Err(reason.into());
        }
        if self.source == Source::MaizeDevelopment {
            return maize(self).map(Inputs);
        }
        Ok(Inputs(
            (0..self.pairs)
                .map(|i| {
                    if self.mix.is_some() || self.layout == "alternating" {
                        let length = self.length.unwrap();
                        let (mut query, _) = synthetic(length, 1, i);
                        query
                            .iter_mut()
                            .filter(|b| **b == b'T')
                            .for_each(|b| *b = b'A');
                        let mut candidate = query.clone();
                        // Every T must be paid for. Substituting just those
                        // positions attains the lower bound without any gaps.
                        let cost = match self.mix {
                            Some(mix) => mix.cost(i),
                            None if i % 2 == 1 => super::groups::LIMIT as usize + 1,
                            None => 0,
                        };
                        for j in 0..cost {
                            candidate[(j * length / cost + i) % length] = b'T';
                        }
                        (query, candidate)
                    } else if self.layout == "identical" {
                        let (query, _) = synthetic(1000, 1, i);
                        (query.clone(), query)
                    } else if let (Some(len), Some(rate)) = (self.length, self.edit_percent) {
                        synthetic(len, rate, i)
                    } else {
                        let (len, rate) = CELLS[i % CELLS.len()];
                        synthetic(len, rate, i / CELLS.len())
                    }
                })
                .collect(),
        ))
    }
}

impl Inputs {
    pub fn prepare(&self) -> Result<(Batch<'_>, String), String> {
        let mut hash = Sha256::new_with_prefix(b"id\tquery\tcandidate\n");
        let mut pairs = Vec::with_capacity(self.0.len());
        for (id, (query, candidate)) in self.0.iter().enumerate() {
            hash.update(format!("{id}\t"));
            hash.update(query);
            hash.update(b"\t");
            hash.update(candidate);
            hash.update(b"\n");
            pairs.push(Pair::new(id as u32, query, candidate).map_err(|e| e.to_string())?);
        }
        Ok((Batch::new(pairs).map_err(|e| e.to_string())?, digest(hash)))
    }
}
