//! Epic 6 P2. Test-only: a constrained path is not an Alignment.
use super::*;
use crate::bench::adaptive::long_screen::anchors::{WIDTH, scan};

mod pilot;
mod tests;

struct Candidate {
    upper: u32,
    runs: Vec<CigarRun>,
}

fn append(runs: &mut Vec<CigarRun>, next: CigarRun) {
    if let Some(last) = runs.last_mut()
        && last.op == next.op
    {
        last.len += next.len;
    } else {
        runs.push(next);
    }
}

fn candidate(
    pair: Pair<'_>,
    anchors: &[(usize, usize)],
    width: usize,
    trace: &mut CpuAligner,
) -> Result<Option<Candidate>, CpuError> {
    if anchors.is_empty() {
        return Ok(None);
    }
    let (q, c) = (pair.query(), pair.candidate());
    let mut runs = Vec::new();
    let (mut a, mut b) = (0, 0);
    let invalid = || CpuError::InvalidPath {
        id: pair.id(),
        reason: "invalid anchor chain",
    };
    for (k, &(i, j)) in anchors.iter().chain(&[(q.len(), c.len())]).enumerate() {
        let segment = Pair {
            id: pair.id(),
            query: q.get(a..i).ok_or_else(invalid)?,
            candidate: c.get(b..j).ok_or_else(invalid)?,
        };
        if i != a || j != b {
            for run in trace.align(&segment)?.runs {
                append(&mut runs, run);
            }
        }
        if k < anchors.len() {
            if width == 0 || width > q.len() - i || width > c.len() - j {
                return Err(invalid());
            }
            append(
                &mut runs,
                CigarRun {
                    op: CigarOp::Match,
                    len: width,
                },
            );
            (a, b) = (i + width, j + width);
        }
    }
    let upper = path::replay(&pair, &runs)?;
    Ok(Some(Candidate { upper, runs }))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
enum Decision {
    Elementary,
    Certified,
    Cheaper(u32),
    Exhausted,
    Bypass,
}

// `bounded` uses unpruned WFA2, including score `limit`. A smaller
// work budget cannot turn an unfinished search into a certificate.
fn decide(
    pair: Pair<'_>,
    proposal: Option<&Candidate>,
    budget: u32,
    search: impl FnOnce(&Pair<'_>, u32) -> Result<PairResult, CpuError>,
) -> Result<Decision, CpuError> {
    let Some(c) = proposal else {
        return Ok(Decision::Bypass);
    };
    let d = pair.query().len().abs_diff(pair.candidate().len());
    if c.upper as usize == d + usize::from(d != 0) {
        return Ok(Decision::Elementary);
    }
    let limit = budget.min(c.upper - 1);
    let result = search(&pair, limit)?;
    match result.score {
        Score::Complete(cost) if result.id == pair.id() && cost <= limit => {
            Ok(Decision::Cheaper(cost))
        }
        Score::OverLimit if result.id == pair.id() && limit == c.upper - 1 => {
            Ok(Decision::Certified)
        }
        Score::OverLimit if result.id == pair.id() => Ok(Decision::Exhausted),
        _ => Err(CpuError::InvalidPath {
            id: pair.id(),
            reason: "invalid bounded decision",
        }),
    }
}

struct Answer {
    cost: u32,
    runs: Option<Vec<CigarRun>>,
}

struct Engine {
    score: Aligner,
    trace: CpuAligner,
}

impl Engine {
    fn new() -> Result<Self, CpuError> {
        Ok(Self {
            score: Aligner::new()?,
            trace: CpuAligner::new()?,
        })
    }

    fn finish(
        &mut self,
        p: Pair<'_>,
        proposal: Option<Candidate>,
        decision: Decision,
        path: bool,
    ) -> Result<Answer, CpuError> {
        match decision {
            Decision::Elementary | Decision::Certified => {
                let c = proposal.expect("certificate requires a replayed candidate");
                Ok(Answer {
                    cost: c.upper,
                    runs: path.then_some(c.runs),
                })
            }
            Decision::Cheaper(cost) if !path => Ok(Answer { cost, runs: None }),
            _ if path => {
                let exact = self.trace.align(&p)?;
                if matches!(decision, Decision::Cheaper(cost) if cost != exact.cost) {
                    return Err(CpuError::InvalidPath {
                        id: p.id(),
                        reason: "recovery disagrees with decision",
                    });
                }
                Ok(Answer {
                    cost: exact.cost,
                    runs: Some(exact.runs),
                })
            }
            _ => {
                let Score::Complete(cost) = self.score.align(&p)?.score else {
                    unreachable!("unbounded search")
                };
                Ok(Answer { cost, runs: None })
            }
        }
    }
}
