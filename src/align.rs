use std::{collections::HashSet, ffi::OsString, path::PathBuf, process::ExitCode};

#[cfg(feature = "wfa2")]
mod execute;
#[cfg(feature = "wfa2")]
mod fasta;
#[cfg(feature = "wfa2")]
mod output;

const HELP: &str = "\
Usage: wavekernel align --reference FILE --query FILE [OPTIONS]

Align already oriented intervals end to end on CPU (build with --features wfa2).
Choose both endpoints and strand first: no mapping, local search or reorientation.
Pair records in file order, not by name. Use nonempty A/C/G/T FASTA records
(either case, plain or gzip). The first header token is the ID; repeats are OK.

  --pairing order   First with first, etc.; equal record counts required
  --mode global     Match 0, substitution 1, gap of k bases k+1 including ends
  --backend cpu     Exact WFA2 score (lower is better)
  --threads N       CPU workers (default 1, range 1..64)
  --max-bases N     Per sequence (default 100000, range 1..1000000)
  --batch-size N    At most N pairs (default 16, range 1..1024;
                    also bounded by 8000000 / max-bases per batch)
  --cigar           Add checked extended CIGAR (=, X, I query only, D reference only)
  --output FILE     New TSV file, never overwritten (default stdout)
  -h, --help        Print help

TSV pair_id starts at zero; query_end and reference_end are exclusive.
Exit 0: complete, 2: argument error, 1: other failure. Discard stdout on failure.";

struct Options {
    reference: PathBuf,
    query: PathBuf,
    output: Option<PathBuf>,
    threads: usize,
    max_bases: usize,
    batch_size: usize,
    cigar: bool,
}

fn parse(mut args: impl Iterator<Item = OsString>) -> Result<Option<Options>, String> {
    let mut opts = Options {
        reference: PathBuf::new(),
        query: PathBuf::new(),
        output: None,
        threads: 1,
        max_bases: 100_000,
        batch_size: 16,
        cigar: false,
    };
    let mut seen = HashSet::new();
    while let Some(arg) = args.next() {
        let flag = arg.to_str().ok_or("expected a UTF-8 option name")?;
        if !seen.insert(arg.clone()) {
            return Err(format!("duplicate {flag}"));
        }
        let mut value = || {
            args.next()
                .filter(|v| !v.is_empty() && !v.as_encoded_bytes().starts_with(b"-"))
                .ok_or_else(|| format!("missing value for {flag}"))
        };
        let mut number = |max| {
            value()?
                .to_str()
                .and_then(|s| s.parse::<usize>().ok())
                .filter(|n| (1..=max).contains(n))
                .ok_or_else(|| format!("{flag} must be an integer in 1..={max}"))
        };
        match flag {
            "-h" | "--help" => return Ok(None),
            "--reference" => opts.reference = value()?.into(),
            "--query" => opts.query = value()?.into(),
            "--output" => opts.output = Some(value()?.into()),
            "--threads" => opts.threads = number(64)?,
            "--max-bases" => opts.max_bases = number(1_000_000)?,
            "--batch-size" => opts.batch_size = number(1024)?,
            "--cigar" => opts.cigar = true,
            "--pairing" | "--mode" | "--backend" => {
                let supported = match flag {
                    "--pairing" => "order",
                    "--mode" => "global",
                    _ => "cpu",
                };
                if value()? != supported {
                    return Err(format!("only {flag} {supported} is supported"));
                }
            }
            _ => return Err(format!("unknown option {flag}")),
        }
    }
    if opts.reference.as_os_str().is_empty() || opts.query.as_os_str().is_empty() {
        return Err("--reference and --query are required".into());
    }
    opts.batch_size = opts.batch_size.min(8_000_000 / opts.max_bases);
    Ok(Some(opts))
}

pub fn run(args: impl Iterator<Item = OsString>) -> ExitCode {
    match parse(args) {
        Ok(None) => {
            println!("{HELP}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("align: {error}. See 'wavekernel align --help'.");
            ExitCode::from(2)
        }
        #[cfg(not(feature = "wfa2"))]
        Ok(Some(_)) => {
            eprintln!("align requires a CPU build: cargo build --locked --release --features wfa2");
            ExitCode::FAILURE
        }
        #[cfg(feature = "wfa2")]
        Ok(Some(opts)) => match execute::run(&opts) {
            Ok(()) => ExitCode::SUCCESS,
            Err(error) => {
                eprintln!("align: {error}");
                ExitCode::FAILURE
            }
        },
    }
}
