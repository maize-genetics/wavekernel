use super::{
    Options,
    fasta::{Fasta, Record},
    output,
};
use rayon::{ThreadPool, ThreadPoolBuilder, prelude::*};
use std::{cell::RefCell, error::Error, io::Write};
use wavekernel::{
    Batch, InputError, Pair, Score, Side,
    cpu::{Alignment, CpuAligner, CpuError, CpuScorer},
};

pub(super) type Result<T> = std::result::Result<T, Box<dyn Error>>;

pub(super) struct Input {
    pub id: u32,
    pub query: Record,
    pub reference: Record,
}

impl Input {
    fn pair(&self, opts: &Options) -> Result<Pair<'_>> {
        // Pair::new is the sole alphabet check, after FASTA case folding.
        match Pair::new(self.id, &self.query.bases, &self.reference.bases) {
            Ok(pair) => Ok(pair),
            Err(InputError::InvalidBase {
                side, offset, byte, ..
            }) => {
                let (path, record) = match side {
                    Side::Query => (&opts.query, &self.query),
                    Side::Candidate => (&opts.reference, &self.reference),
                };
                Err(format!(
                    "{}: record {} ({}): invalid base '{}' at offset {offset}; expected A/C/G/T",
                    path.display(),
                    u64::from(self.id) + 1,
                    record.id,
                    byte.escape_ascii()
                )
                .into())
            }
            Err(e) => Err(e.into()),
        }
    }
}

enum Engine {
    Scores(CpuScorer),
    Paths(CpuAligner),
    ParallelPaths(ThreadPool),
}

fn align_on_worker(pair: &Pair<'_>) -> std::result::Result<Alignment, CpuError> {
    thread_local! {
        static WORKER: RefCell<Option<CpuAligner>> = const { RefCell::new(None) };
    }
    WORKER.with_borrow_mut(|slot| {
        let aligner = match slot {
            Some(aligner) => aligner,
            None => slot.insert(CpuAligner::new()?),
        };
        aligner.align(pair)
    })
}

impl Engine {
    fn new(opts: &Options) -> Result<Self> {
        let workers = opts.threads.min(opts.batch_size);
        Ok(if !opts.cigar {
            Self::Scores(CpuScorer::new(workers)?)
        } else if workers == 1 {
            Self::Paths(CpuAligner::new()?)
        } else {
            Self::ParallelPaths(ThreadPoolBuilder::new().num_threads(workers).build()?)
        })
    }

    fn batch(&mut self, opts: &Options, inputs: &[Input], out: &mut dyn Write) -> Result<()> {
        let pairs = inputs
            .iter()
            .map(|r| r.pair(opts))
            .collect::<Result<Vec<_>>>()?;
        let paths: Vec<Alignment> = match self {
            Self::Scores(cpu) => {
                let scores = cpu.score(&Batch::new(pairs)?)?;
                for (input, result) in inputs.iter().zip(scores) {
                    let Score::Complete(cost) = result.score else {
                        return Err(format!("pair {}: incomplete CPU score", input.id).into());
                    };
                    output::row(out, input, cost, None)?;
                }
                return Ok(());
            }
            Self::Paths(cpu) => pairs
                .iter()
                .map(|p| cpu.align(p))
                .collect::<std::result::Result<_, _>>()?,
            Self::ParallelPaths(pool) => pool.install(|| {
                pairs
                    .par_iter()
                    .map(align_on_worker)
                    .collect::<std::result::Result<_, _>>()
            })?,
        };
        for (input, path) in inputs.iter().zip(paths) {
            if (path.id, path.query_end, path.candidate_end)
                != (
                    input.id,
                    input.query.bases.len(),
                    input.reference.bases.len(),
                )
            {
                return Err(format!("pair {}: unexpected path ID or endpoints", input.id).into());
            }
            output::row(out, input, path.cost, Some(&path.runs))?;
        }
        Ok(())
    }
}

pub(super) fn run(opts: &Options) -> Result<()> {
    let mut queries = Fasta::open(&opts.query, opts.max_bases)?;
    let mut references = Fasta::open(&opts.reference, opts.max_bases)?;
    output::publish(opts.output.as_deref(), |out| {
        let mut engine = Engine::new(opts)?;
        output::header(out, opts.cigar)?;
        let mut inputs = Vec::with_capacity(opts.batch_size);
        for number in 1u64.. {
            match (queries.next(number)?, references.next(number)?) {
                (None, None) => break,
                (Some(query), Some(reference)) => inputs.push(Input {
                    id: u32::try_from(number - 1).map_err(|_| "too many pairs for u32 IDs")?,
                    query,
                    reference,
                }),
                (query, _) => {
                    let missing = if query.is_none() {
                        &opts.query
                    } else {
                        &opts.reference
                    };
                    return Err(format!("{}: missing record {number}", missing.display()).into());
                }
            }
            if inputs.len() == opts.batch_size {
                engine.batch(opts, &inputs, out)?;
                inputs.clear();
            }
        }
        if !inputs.is_empty() {
            engine.batch(opts, &inputs, out)?;
        }
        Ok(())
    })
}
