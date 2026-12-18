use super::{
    MAX_BASES, MAX_PAIRS, Method, PROGRESSION, Scores, Study, capacity, prescreen, reuse, sparse,
};
use crate::{Batch, Pair, PairResult, Score};
use serde::Serialize;
use std::time::Instant;

#[cfg(feature = "wfa2")]
pub(crate) mod gap_range;
mod selective;
#[cfg(test)]
mod tests;
#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub(crate) mod work_order;

// Count 12-mer hits in a local +/-8 base band. Never inspect IDs or costs.
// Short strings have too few distinct sample positions to classify.
fn sketch_hits(pair: &Pair<'_>) -> Option<usize> {
    let (q, c) = (pair.query(), pair.candidate());
    if q.len().min(c.len()) < 43 {
        return None;
    }
    let hits = (0..32)
        .filter(|&i| {
            let at = i * (q.len() - 12) / 31;
            (at.saturating_sub(8)..=(at + 8).min(c.len() - 12))
                .any(|j| q[at..at + 12] == c[j..j + 12])
        })
        .count();
    Some(hits)
}

fn sketch(pair: &Pair<'_>) -> usize {
    match sketch_hits(pair) {
        None => 0,
        Some(0..=9) => 1,
        Some(10..=24) => 2,
        Some(_) => 3,
    }
}

#[derive(Default)]
struct Partition {
    cpu: Vec<usize>,
    gpu: Vec<usize>,
    sizes: [usize; 4],
    screen: Option<prescreen::Stats>,
    sparse: Option<sparse::Profile>,
    selective: Option<selective::Profile>,
    certified: Vec<(usize, u32)>,
}

fn partition(method: Method, batch: &Batch<'_>) -> Partition {
    if let Some((percent, masked)) = selective::policy(method) {
        return selective::partition(batch, percent, masked);
    }
    let mut plan = Partition::default();
    if let Some(screen) = sparse::Screen::for_method(method) {
        let mut profile = sparse::Profile::default();
        for (i, pair) in batch.pairs.iter().enumerate() {
            if crate::GLOBAL.exceeds_limit(pair, capacity::CONTROL)
                || screen.route_cpu(pair, &mut profile)
            {
                plan.cpu.push(i);
            } else {
                plan.gpu.push(i);
            }
        }
        plan.sparse = Some(profile);
        return plan;
    }
    match method {
        Method::Sequential | Method::Concurrent => {
            let mid = batch.pairs.len().div_ceil(2);
            plan.cpu.extend(0..mid);
            plan.gpu.extend(mid..batch.pairs.len());
        }
        Method::LengthBypass
        | Method::LengthConcurrent
        | Method::Unmasked
        | Method::Masked
        | Method::CertifiedPool
        | Method::CertifiedMetal => {
            let mut stats = prescreen::Stats::default();
            for (i, p) in batch.pairs.iter().enumerate() {
                if matches!(method, Method::CertifiedPool | Method::CertifiedMetal)
                    && let Some(cost) = prescreen::certified_gap(p)
                {
                    plan.certified.push((i, cost));
                    continue;
                }
                if method == Method::CertifiedPool
                    || crate::GLOBAL.exceeds_limit(p, capacity::CONTROL)
                    || (matches!(method, Method::Unmasked | Method::Masked)
                        && prescreen::route_cpu(p, method == Method::Masked, &mut stats))
                {
                    plan.cpu.push(i);
                } else {
                    plan.gpu.push(i);
                }
            }
            plan.screen = Some(stats);
        }
        Method::LengthMetal | Method::SketchMetal | Method::SketchRoute => {
            let mut buckets: [Vec<usize>; 4] = Default::default();
            for (i, p) in batch.pairs.iter().enumerate() {
                let key = if method == Method::LengthMetal {
                    match p.query().len() {
                        0..=250 => 0,
                        251..=1000 => 1,
                        1001..=2000 => 2,
                        _ => 3,
                    }
                } else {
                    sketch(p)
                };
                buckets[key].push(i);
            }
            for (k, indices) in buckets.into_iter().enumerate() {
                plan.sizes[k] = indices.len();
                if method == Method::SketchRoute && (k != 2 || indices.len() < 2048) {
                    plan.cpu.extend(indices);
                } else {
                    plan.gpu.extend(indices);
                }
            }
        }
        _ => plan.gpu.extend(0..batch.pairs.len()),
    }
    plan
}

#[derive(Clone, Copy)]
pub(super) enum Prepared<'a> {
    None,
    Overlap,
    Index(&'a reuse::Indexes<'a>),
    Offline(&'a [bool]),
}

// Diagnostic controls only: remove the scan, not partitioning, copying,
// scoring or restoration. Never use a label as an output score.
pub(super) fn offline(
    study: Study,
    batch: &Batch<'_>,
    costs: &[u32],
) -> std::collections::HashMap<Method, Vec<bool>> {
    let frozen = |method| {
        let mut cpu = vec![false; batch.pairs.len()];
        for i in partition(method, batch).cpu {
            cpu[i] = true;
        }
        cpu
    };
    use Method::*;
    study
        .offline_methods()
        .iter()
        .map(|&method| {
            let cpu = match method {
                ReplayUnmasked => frozen(Unmasked),
                ReplayMasked => frozen(Masked),
                ReplaySketch => frozen(LengthSketch),
                ReplaySelect10 => frozen(Select10),
                ReplaySelect10Masked => frozen(Select10Masked),
                OracleMisses => costs.iter().map(|&c| c > capacity::CONTROL).collect(),
                _ => unreachable!("not an offline diagnostic"),
            };
            (method, cpu)
        })
        .collect()
}

#[derive(Serialize)]
struct Stage {
    limit: u32,
    submitted: usize,
    misses: usize,
    dispatch_ns: u128,
    #[serde(skip)]
    indices: Vec<usize>,
    #[serde(skip)]
    raw: Vec<PairResult>,
}

// Host offsets from call start, not device timestamps. Empty owners
// have no interval. The scope includes spawning and joining the thread.
#[derive(Default, Serialize)]
struct Intervals {
    cpu: Option<[u128; 2]>,
    dispatch: Option<[u128; 2]>,
    scope: Option<[u128; 2]>,
}

#[derive(Default, Serialize)]
pub(super) struct Call {
    cpu_assigned: usize,
    gpu_assigned: usize,
    recovered: usize,
    #[cfg(all(feature = "gpu", feature = "wfa2"))]
    #[serde(skip_serializing_if = "Option::is_none")]
    excess_attempts: Option<crate::cpu::diagnostic::Attempts>,
    #[serde(skip_serializing_if = "Option::is_none")]
    gpu_completed: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    screen: Option<prescreen::Stats>,
    #[serde(skip_serializing_if = "Option::is_none")]
    sparse: Option<sparse::Profile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    selective: Option<selective::Profile>,
    #[serde(skip_serializing_if = "Option::is_none")]
    index: Option<reuse::Profile>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    certified: Vec<(usize, u32)>,
    buckets: [usize; 4],
    stages: Vec<Stage>,
    grouping_ns: u128,
    copy_ns: u128,
    cpu_ns: u128,
    #[serde(skip_serializing_if = "Option::is_none")]
    intervals: Option<Intervals>,
    overlap_ns: u128,
    drain_ns: u128,
    retry_ns: u128,
    recovery_ns: u128,
    restore_ns: u128,
    elapsed_ns: u128,
    #[serde(skip)]
    pub(super) results: Vec<PairResult>,
}

impl Call {
    pub(super) fn raw_miss_ids(&self) -> Vec<u32> {
        self.stages
            .iter()
            .flat_map(|stage| &stage.raw)
            .filter(|r| r.score == Score::OverLimit)
            .map(|r| r.id)
            .collect()
    }

    // Outside timing, check the actual submitted positions, not just totals.
    pub(super) fn verify_partition(&self, method: Method, batch: &Batch<'_>) -> Result<(), String> {
        let submitted = match self.stages.as_slice() {
            [] => &[][..],
            [stage] if stage.limit == capacity::CONTROL => stage.indices.as_slice(),
            _ => return Err("unexpected dispatch stages".into()),
        };
        let expected = batch.pairs.iter().enumerate().filter_map(|(i, p)| {
            let gpu = match method {
                Method::Single
                | Method::Pool
                | Method::Pool4
                | Method::ExcessPool
                | Method::ExcessPool4 => false,
                Method::Metal | Method::Metal4 => true,
                Method::Sequential | Method::Concurrent => i >= batch.pairs.len().div_ceil(2),
                Method::LengthBypass
                | Method::LengthBypass4
                | Method::LengthConcurrent
                | Method::ExcessBypass
                | Method::ExcessBypass4 => !crate::GLOBAL.exceeds_limit(p, capacity::CONTROL),
                _ => unreachable!(),
            };
            gpu.then_some(i)
        });
        if submitted.len() != self.gpu_assigned || !expected.eq(submitted.iter().copied()) {
            return Err("unexpected dispatch partition".into());
        }
        Ok(())
    }

    pub(super) fn verify(&self, truth: &[PairResult]) -> Result<(), String> {
        if self.results != truth || self.cpu_assigned + self.gpu_assigned != truth.len() {
            return Err("ordered result or ownership mismatch".into());
        }
        if self.certified.len() > self.cpu_assigned
            || self.certified.iter().any(|&(i, cost)| {
                truth
                    .get(i)
                    .is_none_or(|r| r.score != Score::Complete(cost))
            })
        {
            return Err("invalid gap certificate".into());
        }
        let mut pending = self.gpu_assigned;
        for stage in &self.stages {
            if stage.submitted != pending
                || stage.indices.len() != pending
                || stage.raw.len() != pending
            {
                return Err("stage count mismatch".into());
            }
            for (&i, r) in stage.indices.iter().zip(&stage.raw) {
                let expected = match truth[i].score {
                    Score::Complete(c) if c <= stage.limit => Score::Complete(c),
                    _ => Score::OverLimit,
                };
                if r.id != truth[i].id || r.score != expected {
                    return Err(format!("raw mismatch at S={}, index {i}", stage.limit));
                }
            }
            pending = stage.misses;
        }
        if pending != self.recovered {
            return Err("unaccounted GPU misses".into());
        }
        // The unscreened arm verifies every raw status against this same
        // oracle. No matched arm may lose even one of its completions.
        if let Some(completed) = self.gpu_completed {
            let expected = truth
                .iter()
                .filter(|r| matches!(r.score, Score::Complete(c) if c <= capacity::CONTROL))
                .count();
            if completed != expected || completed + self.recovered != self.gpu_assigned {
                return Err("length routing diverted a completable pair".into());
            }
        }
        Ok(())
    }
}

fn subset<'a>(batch: &Batch<'a>, indices: &[usize]) -> Batch<'a> {
    // A disjoint subset of an already validated batch has unique IDs.
    Batch {
        pairs: indices.iter().map(|&i| batch.pairs[i]).collect(),
    }
}

fn timed(f: impl FnOnce() -> Scores) -> Result<(Instant, Instant, Vec<PairResult>), String> {
    let start = Instant::now();
    let scores = f()?;
    Ok((start, Instant::now(), scores))
}

fn restore(
    results: &mut [PairResult],
    indices: &[usize],
    scores: &[PairResult],
) -> Result<(), String> {
    if indices.len() != scores.len() {
        return Err("wrong score count".into());
    }
    for (&i, &r) in indices.iter().zip(scores) {
        if results[i].id != r.id || results[i].score != Score::OverLimit {
            return Err("unexpected or already completed ID".into());
        }
        results[i] = r;
    }
    Ok(())
}

pub(super) fn admit(batch: &Batch<'_>) -> Result<(), String> {
    if batch.pairs.len() > MAX_PAIRS
        || batch
            .pairs
            .iter()
            .map(|p| p.query().len() + p.candidate().len())
            .sum::<usize>()
            > MAX_BASES
    {
        return Err("adaptive batch exceeds admission budget".into());
    }
    Ok(())
}

// P3 varies the initial scorer independently of the scheduler. WK29's
// matched dispatch continues to use its original implementation below.
pub(super) fn overlap_route(method: Method) -> (Method, Option<usize>) {
    use Method::*;
    match method {
        ExcessPool => (Pool, Some(6001)),
        ExcessBypass => (LengthBypass, Some(6001)),
        ExcessConcurrent => (LengthConcurrent, Some(6001)),
        CrossoverPool => (Pool, Some(2000)),
        CrossoverBypass => (LengthBypass, Some(2000)),
        CrossoverConcurrent => (LengthConcurrent, Some(2000)),
        _ => (method, None),
    }
}

#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub(super) fn excess_overlap(
    method: Method,
    batch: &Batch<'_>,
    prepared: Prepared<'_>,
    cpu: &mut crate::cpu::CpuScorer,
    gpu: &mut crate::gpu::GpuScorer,
) -> Result<Call, String> {
    use crate::cpu::diagnostic::{Attempts, GapRange};
    let (route, minimum) = overlap_route(method);
    let counts = Attempts::default();
    let mut call = score_prepared(
        route,
        batch,
        prepared,
        |recovering, sub| {
            let scores = match minimum {
                Some(minimum) if !recovering => GapRange {
                    minimum,
                    cap_below_4000: None,
                }
                .score(cpu, sub, None, Instant::now(), &counts),
                _ => cpu.score(sub),
            };
            scores.map_err(|e| e.to_string())
        },
        &mut |_, sub| gpu.score(sub).map_err(|e| e.to_string()),
    )?;
    call.excess_attempts = minimum.map(|_| counts);
    Ok(call)
}

#[cfg(all(feature = "gpu", feature = "wfa2"))]
pub(super) fn matched(
    method: Method,
    batch: &Batch<'_>,
    cpu: &mut crate::cpu::CpuScorer,
    gpu: &mut crate::gpu::GpuScorer,
) -> Result<Call, String> {
    if matches!(
        method,
        Method::ExcessPool | Method::ExcessPool4 | Method::ExcessBypass | Method::ExcessBypass4
    ) {
        let bypass = matches!(method, Method::ExcessBypass | Method::ExcessBypass4);
        return work_order::excess_call(bypass, batch, cpu, gpu);
    }
    if matches!(method, Method::Single | Method::Pool | Method::Pool4) {
        return score(
            Method::Pool,
            batch,
            |_, b| cpu.score(b).map_err(|e| e.to_string()),
            &mut |_, _| unreachable!(),
        );
    }
    let start = Instant::now();
    admit(batch)?;
    let bypass = matches!(method, Method::LengthBypass | Method::LengthBypass4);
    let d = crate::fallback::dispatch(batch, cpu, gpu, bypass).map_err(|e| e.to_string())?;
    Ok(routed_call(d, gpu.score_limit(), start))
}

#[cfg(all(feature = "gpu", feature = "wfa2"))]
fn routed_call(d: crate::fallback::Dispatch, limit: u32, start: Instant) -> Call {
    let mut stages = Vec::new();
    if d.batch.submitted > 0 {
        stages.push(Stage {
            limit,
            submitted: d.batch.submitted,
            misses: d.batch.recovered,
            dispatch_ns: d.gpu.as_nanos(),
            indices: d.indices,
            raw: d.raw,
        });
    }
    Call {
        cpu_assigned: d.batch.bypassed,
        gpu_assigned: d.batch.submitted,
        gpu_completed: Some(d.batch.gpu_completed),
        recovered: d.batch.recovered,
        grouping_ns: d.grouping.as_nanos(),
        copy_ns: d.copy.as_nanos(),
        cpu_ns: d.cpu.as_nanos(),
        recovery_ns: d.recovery.as_nanos(),
        restore_ns: d.restore.as_nanos(),
        stages,
        results: d.batch.results,
        elapsed_ns: start.elapsed().as_nanos(),
        ..Call::default()
    }
}

#[cfg(any(test, all(feature = "gpu", feature = "wfa2")))]
fn score(
    method: Method,
    batch: &Batch<'_>,
    cpu: impl FnMut(bool, &Batch<'_>) -> Scores,
    gpu: &mut (impl FnMut(u32, &Batch<'_>) -> Scores + Send),
) -> Result<Call, String> {
    score_prepared(method, batch, Prepared::None, cpu, gpu)
}

fn indexed_partition(
    batch: &Batch<'_>,
    unique: bool,
    warm: Option<&reuse::Indexes<'_>>,
) -> (Partition, reuse::Profile) {
    let cold;
    let (indexes, build_ns) = if let Some(indexes) = warm {
        (indexes, 0)
    } else {
        let start = Instant::now();
        cold = reuse::Indexes::build(batch, unique);
        (&cold, start.elapsed().as_nanos())
    };
    let mut profile = indexes.profile(build_ns);
    let mut stats = prescreen::Stats::default();
    let mut plan = Partition::default();
    for (i, pair) in batch.pairs.iter().enumerate() {
        if crate::GLOBAL.exceeds_limit(pair, capacity::CONTROL)
            || indexes.route_cpu(pair, &mut stats, &mut profile)
        {
            plan.cpu.push(i);
        } else {
            plan.gpu.push(i);
        }
    }
    plan.screen = Some(stats);
    (plan, profile)
}

pub(super) fn score_prepared(
    method: Method,
    batch: &Batch<'_>,
    prepared: Prepared<'_>,
    mut cpu: impl FnMut(bool, &Batch<'_>) -> Scores,
    gpu: &mut (impl FnMut(u32, &Batch<'_>) -> Scores + Send),
) -> Result<Call, String> {
    let start = Instant::now();
    admit(batch)?;
    let n = batch.pairs.len();
    let record = matches!(prepared, Prepared::Overlap);
    let interval = |a: Instant, b: Instant| [(a - start).as_nanos(), (b - start).as_nanos()];
    if matches!(method, Method::Single | Method::Pool) {
        let (a, b, results) = timed(|| cpu(false, batch))?;
        return Ok(Call {
            cpu_assigned: n,
            cpu_ns: (b - a).as_nanos(),
            intervals: record.then(|| Intervals {
                cpu: Some(interval(a, b)),
                ..Intervals::default()
            }),
            results,
            elapsed_ns: start.elapsed().as_nanos(),
            ..Call::default()
        });
    }
    let limits = match method {
        Method::Small => &PROGRESSION[..1],
        Method::Restart => PROGRESSION,
        _ => &[capacity::CONTROL],
    };
    let grouping = Instant::now();
    let (plan, index) = match method {
        Method::ReplayUnmasked
        | Method::ReplayMasked
        | Method::OracleMisses
        | Method::ReplaySketch
        | Method::ReplaySelect10
        | Method::ReplaySelect10Masked => {
            let Prepared::Offline(cpu) = prepared else {
                return Err("missing offline decisions".into());
            };
            if cpu.len() != n {
                return Err("wrong offline decision count".into());
            }
            let mut plan = Partition::default();
            for (i, &on_cpu) in cpu.iter().enumerate() {
                if on_cpu {
                    plan.cpu.push(i);
                } else {
                    plan.gpu.push(i);
                }
            }
            (plan, None)
        }
        Method::ColdMasked | Method::ColdUnmasked | Method::WarmMasked | Method::WarmUnmasked => {
            let unique = matches!(method, Method::ColdMasked | Method::WarmMasked);
            let warm = match prepared {
                Prepared::Index(indexes) => Some(indexes),
                _ => None,
            };
            let (plan, profile) = indexed_partition(batch, unique, warm);
            (plan, Some(profile))
        }
        _ => (partition(method, batch), None),
    };
    let Partition {
        cpu: assigned,
        gpu: mut pending,
        sizes,
        screen,
        sparse,
        selective,
        certified,
    } = plan;
    let custom = index.is_some()
        || sparse.is_some()
        || selective.is_some()
        || matches!(prepared, Prepared::Offline(_));
    let mut call = Call {
        cpu_assigned: assigned.len() + certified.len(),
        gpu_assigned: pending.len(),
        buckets: sizes,
        screen,
        sparse,
        selective,
        index,
        certified,
        grouping_ns: grouping.elapsed().as_nanos(),
        results: batch
            .pairs
            .iter()
            .map(|p| PairResult {
                id: p.id(),
                score: Score::OverLimit,
            })
            .collect(),
        ..Call::default()
    };
    let copy = Instant::now();
    for &(i, cost) in &call.certified {
        call.results[i].score = Score::Complete(cost);
    }
    let left = subset(batch, &assigned);
    let reordered = (custom
        || matches!(
            method,
            Method::LengthMetal
                | Method::SketchMetal
                | Method::SketchRoute
                | Method::LengthBypass
                | Method::LengthConcurrent
                | Method::Unmasked
                | Method::Masked
                | Method::CertifiedPool
                | Method::CertifiedMetal
                | Method::Sequential
                | Method::Concurrent
        ))
    .then(|| subset(batch, &pending));
    let right = reordered.as_ref().unwrap_or(batch);
    call.copy_ns = copy.elapsed().as_nanos();

    // One scoped Metal submission, no detached jobs. Even on failure the
    // other owner must drain before the caller may reuse either resource.
    let mut on_cpu = || {
        timed(|| {
            if assigned.is_empty() {
                Ok(vec![])
            } else {
                cpu(false, &left)
            }
        })
    };
    let mut on_gpu = || {
        timed(|| {
            if pending.is_empty() {
                Ok(vec![])
            } else {
                gpu(limits[0], right)
            }
        })
    };
    let concurrent = matches!(method, Method::Concurrent | Method::LengthConcurrent)
        && !assigned.is_empty()
        && !pending.is_empty();
    let scope_start = (record && concurrent).then(Instant::now);
    let ((cs, ce, initial), (gs, ge, first)) = if concurrent {
        std::thread::scope(|scope| {
            let job = std::thread::Builder::new()
                .spawn_scoped(scope, on_gpu)
                .map_err(|e| e.to_string())?;
            let initial = on_cpu();
            let first = job.join().map_err(|_| "Metal thread panicked")??;
            Ok::<_, String>((initial?, first))
        })?
    } else {
        (on_cpu()?, on_gpu()?)
    };
    if record {
        call.intervals = Some(Intervals {
            scope: scope_start.map(|a| interval(a, Instant::now())),
            cpu: (!assigned.is_empty()).then(|| interval(cs, ce)),
            dispatch: (!pending.is_empty()).then(|| interval(gs, ge)),
        });
    }
    if !assigned.is_empty() {
        call.cpu_ns = (ce - cs).as_nanos();
        if !pending.is_empty() {
            call.overlap_ns = ce.min(ge).saturating_duration_since(cs.max(gs)).as_nanos();
            call.drain_ns = (ce.max(ge) - ce.min(ge)).as_nanos();
        }
    }
    let restore_start = Instant::now();
    restore(&mut call.results, &assigned, &initial)?;
    call.restore_ns = restore_start.elapsed().as_nanos();
    let mut first = Some(first);
    for &limit in limits {
        if pending.is_empty() {
            break;
        }
        let stage_start = Instant::now();
        let retry = first.is_none();
        let (dispatch_ns, raw) = if let Some(raw) = first.take() {
            ((ge - gs).as_nanos(), raw)
        } else {
            let sub = subset(batch, &pending);
            let (a, b, raw) = timed(|| gpu(limit, &sub))?;
            ((b - a).as_nanos(), raw)
        };
        let restore_start = Instant::now();
        restore(&mut call.results, &pending, &raw)?;
        let misses: Vec<_> = pending
            .iter()
            .zip(&raw)
            .filter_map(|(&i, r)| (r.score == Score::OverLimit).then_some(i))
            .collect();
        call.stages.push(Stage {
            limit,
            submitted: pending.len(),
            misses: misses.len(),
            dispatch_ns,
            indices: pending,
            raw,
        });
        pending = misses;
        call.restore_ns += restore_start.elapsed().as_nanos();
        if retry {
            call.retry_ns += stage_start.elapsed().as_nanos();
        }
    }
    if !pending.is_empty() {
        let recovery = Instant::now();
        let scores = cpu(true, &subset(batch, &pending))?;
        let restore_start = Instant::now();
        restore(&mut call.results, &pending, &scores)?;
        call.restore_ns += restore_start.elapsed().as_nanos();
        call.recovered = pending.len();
        // P2 reports disjoint recovery and restoration; preserve older logs' definition.
        call.recovery_ns = if record {
            (restore_start - recovery).as_nanos()
        } else {
            recovery.elapsed().as_nanos()
        };
    }
    if call.results.iter().any(|r| r.score == Score::OverLimit) {
        return Err("incomplete CPU score".into());
    }
    call.elapsed_ns = start.elapsed().as_nanos();
    Ok(call)
}
