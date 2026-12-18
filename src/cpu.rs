//! Exact CPU scores and optional checked alignments (`wfa2` feature).

use crate::{Batch, BatchError, Pair, PairResult, Score};
use biodiff_wfa2_sys as wfa;
use rayon::prelude::*;
use std::{cell::RefCell, error::Error, fmt, ptr::NonNull};

pub(crate) mod diagnostic;
mod excess;
mod path;
pub use path::{Alignment, CigarOp, CigarRun, CpuAligner, PathTimings};

#[derive(Debug)]
pub enum CpuError {
    Workers(usize),
    Pool(rayon::ThreadPoolBuildError),
    Allocation,
    Length { id: u32 },
    Alignment { id: u32, status: i32 },
    InvalidScore { id: u32, score: i32 },
    InvalidPath { id: u32, reason: &'static str },
}

impl fmt::Display for CpuError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Workers(n) => write!(f, "invalid WFA2 worker count: {n}"),
            Self::Pool(e) => write!(f, "could not start WFA2 workers: {e}"),
            Self::Allocation => write!(f, "could not allocate WFA2 aligner"),
            Self::Length { id } => write!(f, "pair {id}: lengths exceed WFA2 integer range"),
            Self::Alignment { id, status } => write!(f, "pair {id}: WFA2 status {status}"),
            Self::InvalidScore { id, score } => write!(f, "pair {id}: invalid WFA2 score {score}"),
            Self::InvalidPath { id, reason } => write!(f, "pair {id}: invalid WFA2 path: {reason}"),
        }
    }
}

impl Error for CpuError {}

/// An owning, thread-confined handle. No native pointer crosses a thread boundary.
pub(crate) struct Aligner(NonNull<wfa::wavefront_aligner_t>);

fn operation_range(
    begin: i32,
    end: i32,
    capacity: i32,
    query: usize,
    candidate: usize,
) -> Option<std::ops::Range<usize>> {
    let begin = usize::try_from(begin).ok()?;
    let end = usize::try_from(end).ok()?;
    let count = end.checked_sub(begin)?;
    let possible = query.max(candidate)..=query.checked_add(candidate)?;
    (end <= usize::try_from(capacity).ok()? && possible.contains(&count)).then_some(begin..end)
}

impl Aligner {
    pub(crate) fn new() -> Result<Self, CpuError> {
        Self::with_scope(wfa::alignment_scope_t_compute_score)
    }

    fn with_scope(scope: wfa::alignment_scope_t) -> Result<Self, CpuError> {
        // SAFETY: copy the library's initialized defaults; never modify the global.
        let mut attr = unsafe { wfa::wavefront_aligner_attr_default };
        attr.distance_metric = wfa::distance_metric_t_gap_affine;
        attr.alignment_scope = scope;
        if scope == wfa::alignment_scope_t_compute_alignment {
            attr.memory_mode = wfa::wavefront_memory_t_wavefront_memory_ultralow;
        }
        attr.alignment_form.span = wfa::alignment_span_t_alignment_end2end;
        attr.affine_penalties = wfa::affine_penalties_t {
            match_: 0,
            mismatch: 1,
            gap_opening: crate::GLOBAL.opening,
            gap_extension: crate::GLOBAL.extension,
        };
        attr.heuristic.strategy = wfa::wf_heuristic_strategy_wf_heuristic_none;
        attr.system.max_num_threads = 1;
        // SAFETY: WFA2 copies the attributes and allocates its own working storage.
        NonNull::new(unsafe { wfa::wavefront_aligner_new(&mut attr) })
            .map(Self)
            .ok_or(CpuError::Allocation)
    }

    /// Ranking only. In WFA2 2.3.5 wavefront_unialign probes the step
    /// limit *before* extending that score, so allow scores 0 through S.
    pub(crate) fn bounded(&mut self, pair: &Pair, limit: u32) -> Result<PairResult, CpuError> {
        const MAX_STEPS_REACHED: i32 = -100; // wfa.h; not exported by bindgen
        let Ok(steps) = i32::try_from(limit.saturating_add(1)) else {
            return self.align(pair);
        };
        // SAFETY: exclusive handle; restore the pinned unlimited default
        // even on failure. align starts a fresh alignment, never a resume.
        unsafe { wfa::wavefront_aligner_set_max_alignment_steps(self.0.as_ptr(), steps) };
        let result = self.align(pair);
        unsafe { wfa::wavefront_aligner_set_max_alignment_steps(self.0.as_ptr(), i32::MAX) };
        match result {
            Err(CpuError::Alignment {
                id,
                status: MAX_STEPS_REACHED,
            }) => Ok(PairResult {
                id,
                score: Score::OverLimit,
            }),
            other => other,
        }
    }

    fn run(&mut self, id: u32, a: &[u8], b: &[u8]) -> Result<&wfa::cigar_t, CpuError> {
        // Leave room for padding, diagonal indices and the gap-open penalty
        // in WFA2's signed int arithmetic, not just the two argument lengths.
        if a.len().max(b.len()) > i32::MAX as usize / 8 {
            return Err(CpuError::Length { id });
        }
        // SAFETY: the handle is exclusively borrowed and both slices remain
        // valid for the synchronous, length-delimited call. No C strings.
        let status = unsafe {
            wfa::wavefront_align(
                self.0.as_ptr(),
                a.as_ptr().cast(),
                a.len() as i32,
                b.as_ptr().cast(),
                b.len() as i32,
            )
        };
        // WF_STATUS_ALG_COMPLETED in v2.3.5. Partial and negative statuses
        // must never expose a previous result or a native error as a cost.
        if status != 0 {
            return Err(CpuError::Alignment { id, status });
        }
        // SAFETY: both scopes own a cigar record until reuse or deletion.
        // The returned borrow prevents either while the record is live.
        unsafe { self.0.as_ref().cigar.as_ref() }.ok_or(CpuError::InvalidPath {
            id,
            reason: "missing CIGAR",
        })
    }

    // WFA2 inserts into the pattern to produce the text. Use the candidate
    // as pattern (reference) and the query as text (read) for public paths.
    fn traceback(&mut self, pair: &Pair) -> Result<(&[u8], i32), CpuError> {
        let (id, q, c) = (pair.id(), pair.query().len(), pair.candidate().len());
        let cigar = self.run(id, pair.candidate(), pair.query())?;
        let range = operation_range(
            cigar.begin_offset,
            cigar.end_offset,
            cigar.max_operations,
            q,
            c,
        )
        .filter(|_| !cigar.operations.is_null())
        .ok_or(CpuError::InvalidPath {
            id,
            reason: "invalid operation buffer",
        })?;
        // The base case may leave both positions unset; replay is authoritative.
        if (cigar.end_h, cigar.end_v) != (-1, -1)
            && (cigar.end_h, cigar.end_v) != (q as i32, c as i32)
        {
            return Err(CpuError::InvalidPath {
                id,
                reason: "native endpoints",
            });
        }
        if range.is_empty() {
            return Ok((&[], cigar.score));
        }
        // SAFETY: WFA2 owns max_operations bytes and initializes [begin,end)
        // on completion. The checked slice is borrowed only until handle reuse.
        let bytes = unsafe {
            std::slice::from_raw_parts(cigar.operations.cast::<u8>().add(range.start), range.len())
        };
        Ok((bytes, cigar.score))
    }

    pub(crate) fn align(&mut self, pair: &Pair) -> Result<PairResult, CpuError> {
        let (id, a, b) = (pair.id(), pair.query(), pair.candidate());
        let score = self.run(id, a, b)?.score;
        let cost = score.unsigned_abs();
        // Substituting the shared length and adding at most one terminal
        // gap gives a valid upper bound on the optimal global cost.
        let upper = a.len().max(b.len()) + usize::from(a.len() != b.len());
        if score > 0 || cost as usize > upper {
            return Err(CpuError::InvalidScore { id, score });
        }
        Ok(PairResult {
            id,
            score: Score::Complete(cost),
        })
    }
}

impl Drop for Aligner {
    fn drop(&mut self) {
        // SAFETY: this is the sole owner of a successful allocation.
        unsafe { wfa::wavefront_aligner_delete(self.0.as_ptr()) };
    }
}

enum Execution {
    Serial(Aligner),
    Parallel(rayon::ThreadPool),
}

fn score_on_worker(pair: &Pair) -> Result<PairResult, CpuError> {
    thread_local! {
        static WORKER: RefCell<Option<Aligner>> = const { RefCell::new(None) };
    }
    WORKER.with_borrow_mut(|slot| {
        let aligner = match slot {
            Some(aligner) => aligner,
            None => slot.insert(Aligner::new()?),
        };
        aligner.align(pair)
    })
}

/// Explicit, per-call selection between exact CPU algorithms. Both excess
/// policies use the uncapped scalar wavefront on intact pairs in range and
/// WFA2 otherwise. The cutoffs were measured on mixed maize batches on an
/// Apple M5; they are not speed guarantees for other inputs or hardware.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CpuPolicy {
    /// Plain WFA2 for every pair, as in [`CpuScorer::score`].
    Wfa2,
    /// Absolute length difference 6,001–10,000, both lengths ≤14,000 (WK29).
    Excess6001,
    /// Absolute length difference 2,000–10,000, both lengths ≤14,000 (Epic 4 P1).
    Excess2000,
}

impl CpuPolicy {
    /// Whether this pair would use the excess wavefront. Only lengths matter;
    /// callers can count assignments without scoring or inspecting the bases.
    pub fn uses_excess(self, pair: &Pair<'_>) -> bool {
        match self {
            Self::Wfa2 => false,
            Self::Excess6001 => excess::eligible(pair),
            Self::Excess2000 => excess::in_range(pair, 2000),
        }
    }
}

/// One worker runs inline. Larger counts use a private, reusable Rayon pool.
/// Each scorer owns its resources; keep it on the creating thread and use
/// `&mut self` for one synchronous call at a time. No input is retained.
pub struct CpuScorer(Execution);

impl CpuScorer {
    pub fn new(workers: usize) -> Result<Self, CpuError> {
        if workers == 0 || workers > rayon::max_num_threads() {
            return Err(CpuError::Workers(workers));
        }
        if workers == 1 {
            return Ok(Self(Execution::Serial(Aligner::new()?)));
        }
        let pool = rayon::ThreadPoolBuilder::new()
            .num_threads(workers)
            .build()
            .map_err(CpuError::Pool)?;
        Ok(Self(Execution::Parallel(pool)))
    }

    /// Return complete WFA2 costs in batch order or propagate a worker failure.
    pub fn score(&mut self, batch: &Batch) -> Result<Vec<PairResult>, BatchError<CpuError>> {
        self.score_with_policy(batch, CpuPolicy::Wfa2)
    }

    /// Score a borrowed batch with this call's policy. Returns only
    /// [`Score::Complete`] in input order (an empty vector for an empty batch).
    /// An error aborts the whole batch. The owned results outlive the input.
    ///
    /// ```
    /// use wavekernel::{Batch, Pair, Score, cpu::{CpuPolicy, CpuScorer}};
    ///
    /// let mut cpu = CpuScorer::new(2)?;
    /// let long = vec![b'A'; 2001];
    /// let batch = Batch::new(vec![Pair::new(17, b"A", &long)?])?;
    /// let scores = cpu.score_with_policy(&batch, CpuPolicy::Excess2000)?;
    /// assert_eq!(scores[0].score, Score::Complete(2001));
    /// assert_eq!(scores, cpu.score(&batch)?);
    /// # Ok::<(), Box<dyn std::error::Error>>(())
    /// ```
    pub fn score_with_policy(
        &mut self,
        batch: &Batch<'_>,
        policy: CpuPolicy,
    ) -> Result<Vec<PairResult>, BatchError<CpuError>> {
        batch.score_with(|pairs| match &mut self.0 {
            Execution::Serial(aligner) => pairs
                .iter()
                .map(|p| excess::routed(p, policy.uses_excess(p), |pair| aligner.align(pair)))
                .collect(),
            Execution::Parallel(pool) => pool.install(|| {
                pairs
                    .par_iter()
                    .map(|p| excess::routed(p, policy.uses_excess(p), score_on_worker))
                    .collect()
            }),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn operation_bounds_precede_native_reads() {
        assert_eq!(operation_range(1, 5, 5, 4, 2), Some(1..5));
        assert_eq!(operation_range(0, 0, 0, 0, 0), Some(0..0));
        for (begin, end, capacity) in [
            (-1, 3, 6),
            (0, -1, 6),
            (3, 2, 6),
            (0, 4, -1),
            (1, 5, 4),
            (0, 0, 6),
            (0, 3, 6),
            (0, 7, 7),
        ] {
            assert_eq!(operation_range(begin, end, capacity, 4, 2), None);
        }
    }

    #[test]
    fn native_step_limit_is_an_error_not_a_cost() {
        let mut cpu = CpuScorer::new(1).unwrap();
        let Execution::Serial(aligner) = &mut cpu.0 else {
            unreachable!()
        };
        // SAFETY: exclusive access to this test's private aligner.
        unsafe { wfa::wavefront_aligner_set_max_alignment_steps(aligner.0.as_ptr(), 1) };
        let long = vec![b'C'; 2004];
        let routed = Pair::new(42, b"AAAA", &long).unwrap();
        let ordinary = Pair::new(7, b"AAAA", b"TTTT").unwrap();
        let batch = Batch::new(vec![routed, ordinary]).unwrap();
        // Only the 2,000 policy bypasses the failing native aligner for ID 42.
        // The subsequent WFA2 error must not return a partial batch.
        assert!(matches!(
            cpu.score_with_policy(&batch, CpuPolicy::Excess2000),
            Err(BatchError::Backend(CpuError::Alignment { id: 7, status })) if status != 0
        ));
        assert!(matches!(
            cpu.score(&batch),
            Err(BatchError::Backend(CpuError::Alignment { id: 42, .. }))
        ));
    }
}
