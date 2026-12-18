//! Exact global alignment of uppercase DNA. A match costs 0, a
//! substitution costs 1, and a gap of length `k >= 1` costs `1 + k`, including
//! terminal gaps. Smaller costs are better.
//!
//! Validate once with [`Pair::new`] and [`Batch::new`]. [`Batch::score_with`]
//! checks a backend's response without requiring a particular implementation.
//! With `wfa2`, `cpu::CpuAligner` also returns checked, owned paths.

use std::{collections::HashSet, error::Error, fmt};

pub mod bench;
#[cfg(feature = "wfa2")]
pub mod cpu;
#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub mod fallback;
#[cfg(feature = "gpu")]
pub mod gpu;
pub mod panel;
#[cfg(feature = "wfa2")]
pub mod rank;
#[cfg(test)]
#[path = "../tests/common/mod.rs"]
mod reference;

// The only scoring mode implemented by both WFA2 and the Metal shader.
// Keep the length proof specific to global alignment with paid terminal gaps.
struct GlobalAffine {
    opening: i32,
    extension: i32,
}

const GLOBAL: GlobalAffine = GlobalAffine {
    opening: 1,
    extension: 1,
};

impl GlobalAffine {
    fn exceeds_limit(&self, pair: &Pair<'_>, limit: u32) -> bool {
        let d = pair.query().len().abs_diff(pair.candidate().len());
        // Only the pinned penalties are proven against the shader. For d > 0,
        // d + 1 > S iff d >= S, without adding to a possibly maximal length.
        self.opening == 1 && self.extension == 1 && d != 0 && d >= limit as usize
    }
}

fn digest(hash: sha2::Sha256) -> String {
    use sha2::Digest;
    use std::fmt::Write;
    let mut hex = String::with_capacity(64);
    for byte in hash.finalize() {
        write!(hex, "{byte:02x}").unwrap();
    }
    hex
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Side {
    Query,
    Candidate,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputError {
    InvalidBase {
        id: u32,
        side: Side,
        offset: usize,
        byte: u8,
    },
    DuplicateId(u32),
}

impl fmt::Display for InputError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::InvalidBase {
                id,
                side,
                offset,
                byte,
            } => write!(
                f,
                "pair {id}: invalid {side:?} byte 0x{byte:02x} at offset {offset}; expected A/C/G/T"
            ),
            Self::DuplicateId(id) => write!(f, "duplicate pair ID {id}"),
        }
    }
}

impl Error for InputError {}

/// A borrowed pair. Empty sequences are valid; no case folding or trimming.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Pair<'a> {
    id: u32,
    query: &'a [u8],
    candidate: &'a [u8],
}

impl<'a> Pair<'a> {
    pub fn new(id: u32, query: &'a [u8], candidate: &'a [u8]) -> Result<Self, InputError> {
        for (side, bases) in [(Side::Query, query), (Side::Candidate, candidate)] {
            for (offset, &byte) in bases.iter().enumerate() {
                if !matches!(byte, b'A' | b'C' | b'G' | b'T') {
                    return Err(InputError::InvalidBase {
                        id,
                        side,
                        offset,
                        byte,
                    });
                }
            }
        }
        Ok(Self {
            id,
            query,
            candidate,
        })
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    pub fn query(&self) -> &'a [u8] {
        self.query
    }

    pub fn candidate(&self) -> &'a [u8] {
        self.candidate
    }

    /// Whether the global affine length lower bound strictly exceeds `limit`.
    /// Equality remains eligible for an exact tie.
    pub fn length_exceeds(&self, limit: u32) -> bool {
        GLOBAL.exceeds_limit(self, limit)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Score {
    /// Exact nonnegative cost, including a cost equal to an inclusive limit.
    Complete(u32),
    /// The optimum exceeds the backend's limit. Never an approximate cost.
    OverLimit,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PairResult {
    pub id: u32,
    pub score: Score,
}

#[derive(Debug, PartialEq, Eq)]
pub enum BatchError<E> {
    Backend(E),
    ResultCount {
        expected: usize,
        actual: usize,
    },
    UnexpectedId {
        index: usize,
        expected: u32,
        actual: u32,
    },
}

impl<E: fmt::Display> fmt::Display for BatchError<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Backend(error) => write!(f, "scoring failed: {error}"),
            Self::ResultCount { expected, actual } => {
                write!(f, "expected {expected} results, got {actual}")
            }
            Self::UnexpectedId {
                index,
                expected,
                actual,
            } => write!(
                f,
                "result {index}: expected pair ID {expected}, got {actual}"
            ),
        }
    }
}

impl<E: Error + 'static> Error for BatchError<E> {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Backend(error) => Some(error),
            _ => None,
        }
    }
}

/// IDs are unique within a batch. All `u32` values are valid, not indices.
#[derive(Debug)]
pub struct Batch<'a> {
    pairs: Vec<Pair<'a>>,
}

impl<'a> Batch<'a> {
    pub fn new(pairs: Vec<Pair<'a>>) -> Result<Self, InputError> {
        let mut ids = HashSet::with_capacity(pairs.len());
        for pair in &pairs {
            if !ids.insert(pair.id) {
                return Err(InputError::DuplicateId(pair.id));
            }
        }
        Ok(Self { pairs })
    }

    /// Require one result per input in the original order. Backend failures
    /// abort the batch; only explicit `OverLimit` results permit recovery.
    pub fn score_with<E>(
        &self,
        backend: impl FnOnce(&[Pair<'a>]) -> Result<Vec<PairResult>, E>,
    ) -> Result<Vec<PairResult>, BatchError<E>> {
        if self.pairs.is_empty() {
            return Ok(Vec::new());
        }
        let results = backend(&self.pairs).map_err(BatchError::Backend)?;
        if results.len() != self.pairs.len() {
            return Err(BatchError::ResultCount {
                expected: self.pairs.len(),
                actual: results.len(),
            });
        }
        for (index, (pair, result)) in self.pairs.iter().zip(&results).enumerate() {
            if result.id != pair.id {
                return Err(BatchError::UnexpectedId {
                    index,
                    expected: pair.id,
                    actual: result.id,
                });
            }
        }
        Ok(results)
    }
}

/// All minimum-cost IDs for one query, in input order. An empty set yields
/// `Some(vec![])`; any unresolved capacity miss prevents ranking (`None`).
pub fn minimum_ids(results: &[PairResult]) -> Option<Vec<u32>> {
    let mut best = u32::MAX;
    let mut ids = Vec::new();
    for result in results {
        let Score::Complete(cost) = result.score else {
            return None;
        };
        if cost < best {
            best = cost;
            ids.clear();
        }
        if cost == best {
            ids.push(result.id);
        }
    }
    Some(ids)
}
