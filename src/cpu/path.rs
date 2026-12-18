use super::{Aligner, CpuError, Pair, Score, wfa};
use std::fmt;
use std::time::{Duration, Instant};

/// Extended CIGAR with candidate as reference and query as read.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CigarOp {
    Match,
    Mismatch,
    /// Consumes query only.
    Insertion,
    /// Consumes candidate only.
    Deletion,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CigarRun {
    pub op: CigarOp,
    pub len: usize,
}

impl fmt::Display for CigarRun {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let code = match self.op {
            CigarOp::Match => '=',
            CigarOp::Mismatch => 'X',
            CigarOp::Insertion => 'I',
            CigarOp::Deletion => 'D',
        };
        write!(f, "{}{code}", self.len)
    }
}

/// One optimal global path. Both endpoints are exclusive, starting at zero.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alignment {
    pub id: u32,
    pub cost: u32,
    pub query_end: usize,
    pub candidate_end: usize,
    pub runs: Vec<CigarRun>,
    /// The native traceback had no score; a separate score-only call verified it.
    pub rescored: bool,
}

/// Diagnostic stages of a single checked call, excluding handle creation.
#[derive(Debug, Clone, Copy)]
pub struct PathTimings {
    pub traceback: Duration,
    pub encode: Duration,
    /// Includes the score-only recheck when [`Alignment::rescored`] is true.
    pub validate: Duration,
}

/// Reusable, single-threaded BiWFA handle, separate from [`super::CpuScorer`].
/// Returned paths own their runs and outlive both the handle and the inputs.
///
/// ```
/// use wavekernel::{Pair, cpu::CpuAligner};
/// let mut aligner = CpuAligner::new()?;
/// let path = aligner.align(&Pair::new(42, b"GTTAC", b"GAC")?)?;
/// assert_eq!((path.id, path.cost, path.query_end, path.candidate_end), (42, 3, 5, 3));
/// assert_eq!(path.runs.iter().map(ToString::to_string).collect::<String>(), "1=2I2=");
/// # Ok::<(), Box<dyn std::error::Error>>(())
/// ```
pub struct CpuAligner {
    trace: Aligner,
    verifier: Aligner,
}

impl CpuAligner {
    pub fn new() -> Result<Self, CpuError> {
        Ok(Self {
            trace: Aligner::with_scope(wfa::alignment_scope_t_compute_alignment)?,
            verifier: Aligner::new()?,
        })
    }

    /// Replay every operation and verify the cost before returning.
    pub fn align(&mut self, pair: &Pair<'_>) -> Result<Alignment, CpuError> {
        let (raw, score) = self.trace.traceback(pair)?;
        let runs = encode(pair.id(), raw)?;
        checked(pair, runs, score, &mut self.verifier)
    }

    /// Instrumented equivalent of [`Self::align`]. Never returns an unchecked path.
    pub fn align_profiled(
        &mut self,
        pair: &Pair<'_>,
    ) -> Result<(Alignment, PathTimings), CpuError> {
        let start = Instant::now();
        let (raw, score) = self.trace.traceback(pair)?;
        let traceback = start.elapsed();
        let start = Instant::now();
        let runs = encode(pair.id(), raw)?;
        let encode = start.elapsed();
        let start = Instant::now();
        let path = checked(pair, runs, score, &mut self.verifier)?;
        let validate = start.elapsed();
        Ok((
            path,
            PathTimings {
                traceback,
                encode,
                validate,
            },
        ))
    }
}

fn encode(id: u32, raw: &[u8]) -> Result<Vec<CigarRun>, CpuError> {
    raw.chunk_by(|a, b| a == b)
        .map(|chunk| {
            let op = match chunk[0] {
                b'M' => CigarOp::Match,
                b'X' => CigarOp::Mismatch,
                b'I' => CigarOp::Insertion,
                b'D' => CigarOp::Deletion,
                _ => {
                    return Err(CpuError::InvalidPath {
                        id,
                        reason: "unknown operation",
                    });
                }
            };
            Ok(CigarRun {
                op,
                len: chunk.len(),
            })
        })
        .collect()
}

/// Replay a coalesced path. Feasibility alone does not imply optimality.
pub(super) fn replay(pair: &Pair<'_>, runs: &[CigarRun]) -> Result<u32, CpuError> {
    let id = pair.id();
    let invalid = |reason| CpuError::InvalidPath { id, reason };
    let (query, candidate) = (pair.query(), pair.candidate());
    let (mut q, mut c, mut cost) = (0usize, 0usize, 0u32);
    for &CigarRun { op, len } in runs {
        if len == 0 {
            return Err(invalid("zero-length run"));
        }
        let end = |pos: usize| {
            pos.checked_add(len)
                .ok_or_else(|| invalid("offset overflow"))
        };
        let n = u32::try_from(len).map_err(|_| invalid("run overflow"))?;
        let charge = match op {
            CigarOp::Match | CigarOp::Mismatch => {
                let (qe, ce) = (end(q)?, end(c)?);
                let a = query.get(q..qe).ok_or_else(|| invalid("query overrun"))?;
                let b = candidate
                    .get(c..ce)
                    .ok_or_else(|| invalid("candidate overrun"))?;
                let matches = op == CigarOp::Match;
                if (matches && a != b) || (!matches && a.iter().zip(b).any(|(x, y)| x == y)) {
                    return Err(invalid("diagonal disagrees with bases"));
                }
                (q, c) = (qe, ce);
                if matches { 0 } else { n }
            }
            CigarOp::Insertion | CigarOp::Deletion => {
                if op == CigarOp::Insertion {
                    q = end(q)?;
                } else {
                    c = end(c)?;
                }
                n.checked_add(1).ok_or_else(|| invalid("gap overflow"))?
            }
        };
        cost = cost
            .checked_add(charge)
            .ok_or_else(|| invalid("cost overflow"))?;
    }
    if (q, c) != (query.len(), candidate.len()) {
        return Err(invalid("incomplete or overlong path"));
    }
    Ok(cost)
}

fn checked(
    pair: &Pair<'_>,
    runs: Vec<CigarRun>,
    score: i32,
    verifier: &mut Aligner,
) -> Result<Alignment, CpuError> {
    let id = pair.id();
    let invalid = |reason| CpuError::InvalidPath { id, reason };
    let (q, c) = (pair.query().len(), pair.candidate().len());
    let cost = replay(pair, &runs)?;
    // In WFA2 2.3.5 the base case can append operations without setting
    // the outer score. Only the sentinel, never a cost threshold, triggers this.
    let rescored = score == i32::MIN;
    if rescored {
        let result = verifier.align(pair)?;
        if result.id != id || result.score != Score::Complete(cost) {
            return Err(invalid("score-only disagreement"));
        }
    } else if score > 0
        || score.unsigned_abs() != cost
        || cost as usize > q.max(c) + usize::from(q != c)
    {
        return Err(CpuError::InvalidScore { id, score });
    }
    Ok(Alignment {
        id,
        cost,
        query_end: q,
        candidate_end: c,
        runs,
        rescored,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn malformed_operations_and_inconsistent_scores_fail_closed() {
        let pair = Pair::new(8, b"AC", b"AT").unwrap();
        let mut verifier = Aligner::new().unwrap();
        let mut check = |runs, score| checked(&pair, runs, score, &mut verifier);
        assert!(encode(8, b"M?").is_err());
        for raw in [b"MM".as_slice(), b"XX", b"M", b"MXI", b"MXD", b"MXM"] {
            assert!(check(encode(8, raw).unwrap(), i32::MIN).is_err());
        }
        for len in [0, usize::MAX, u32::MAX as usize] {
            assert!(
                check(
                    vec![CigarRun {
                        op: CigarOp::Insertion,
                        len
                    }],
                    0
                )
                .is_err()
            );
        }
        for score in [1, 0, -2] {
            assert!(check(encode(8, b"MX").unwrap(), score).is_err());
        }
        // Valid endpoints and bases, but not optimal. Missing metadata must
        // actually invoke the verifier, not just accept any feasible path.
        assert!(check(encode(8, b"MID").unwrap(), i32::MIN).is_err());
        assert!(check(encode(8, b"MID").unwrap(), -4).is_err());
        assert!(check(encode(8, b"MX").unwrap(), i32::MIN).unwrap().rescored);
        assert!(!check(encode(8, b"MX").unwrap(), -1).unwrap().rescored);
    }
}
