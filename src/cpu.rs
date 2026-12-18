//! Exact CPU reference. Build once and reuse across batches.

use crate::{Batch, BatchError, Pair, PairResult, Score};
use biodiff_wfa2_sys as wfa;
use rayon::prelude::*;
use std::{cell::RefCell, error::Error, fmt, ptr::NonNull};

#[cfg(any(test, feature = "gpu"))]
pub(crate) mod diagnostic;
#[cfg(any(test, feature = "gpu"))]
mod excess;

#[derive(Debug)]
pub enum CpuError {
    Workers(usize),
    Pool(rayon::ThreadPoolBuildError),
    Allocation,
    Length { id: u32 },
    Alignment { id: u32, status: i32 },
    InvalidScore { id: u32, score: i32 },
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
        }
    }
}

impl Error for CpuError {}

/// An owning, thread-confined handle. No native pointer crosses a thread boundary.
pub(crate) struct Aligner(NonNull<wfa::wavefront_aligner_t>);

impl Aligner {
    pub(crate) fn new() -> Result<Self, CpuError> {
        // SAFETY: copy the library's initialized defaults; never modify the global.
        let mut attr = unsafe { wfa::wavefront_aligner_attr_default };
        attr.distance_metric = wfa::distance_metric_t_gap_affine;
        attr.alignment_scope = wfa::alignment_scope_t_compute_score;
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

    pub(crate) fn align(&mut self, pair: &Pair) -> Result<PairResult, CpuError> {
        let (id, a, b) = (pair.id(), pair.query(), pair.candidate());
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
        // SAFETY: on completion WFA2 stores the score in its owned cigar
        // record even in compute_score mode; no traceback is requested.
        let score = unsafe { (*self.0.as_ref().cigar).score };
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

/// One worker runs inline. Larger counts use a private, reusable Rayon pool.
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

    /// Return complete costs in batch order or propagate a worker failure.
    pub fn score(&mut self, batch: &Batch) -> Result<Vec<PairResult>, BatchError<CpuError>> {
        batch.score_with(|pairs| match &mut self.0 {
            Execution::Serial(aligner) => pairs.iter().map(|p| aligner.align(p)).collect(),
            Execution::Parallel(pool) => {
                pool.install(|| pairs.par_iter().map(score_on_worker).collect())
            }
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_step_limit_is_an_error_not_a_cost() {
        let mut aligner = Aligner::new().unwrap();
        // SAFETY: exclusive access to this test's private aligner.
        unsafe { wfa::wavefront_aligner_set_max_alignment_steps(aligner.0.as_ptr(), 1) };
        let pair = Pair::new(7, b"AAAA", b"TTTT").unwrap();
        assert!(matches!(
            aligner.align(&pair),
            Err(CpuError::Alignment { id: 7, status }) if status != 0
        ));
    }
}
