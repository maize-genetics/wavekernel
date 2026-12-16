//! Score-free preparation only. Cache exact flank hits for a prefix of each
//! WK02 stratum, before filtering by the independently published regions.
use flate2::read::MultiGzDecoder;
use sha2::{Digest, Sha256};
use std::collections::{BinaryHeap, HashMap, HashSet};
use std::fs::File;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
const K: usize = 31;
const SEED: &str = "wavekernel-maize-v1";
const SOURCES: &str = include_str!("../tools/maize.sha256");

fn verified_fastas(cache: &Path) -> Result<Vec<PathBuf>> {
    let mut paths = vec![];
    for founder in ["B73", "Oh43", "CML247"] {
        let prefix = format!("Zm-{founder}-REFERENCE-NAM-");
        let (expected, name) = SOURCES
            .lines()
            .filter_map(|s| s.split_once("  "))
            .find(|(_, name)| name.starts_with(&prefix) && name.ends_with(".fa.gz"))
            .ok_or("missing assembly checksum")?;
        let path = cache.join(name);
        let mut file = File::open(&path)?;
        let mut hash = Sha256::new();
        let mut buf = vec![0; 1024 * 1024];
        loop {
            let n = file.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
        }
        let digest: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if digest != expected {
            return Err(format!("SHA-256 mismatch: {name}").into());
        }
        paths.push(path);
    }
    Ok(paths)
}

// Keep just one contig resident. The files are BGZF (concatenated gzip members).
fn contigs(path: &Path, mut visit: impl FnMut(&str, &[u8])) -> Result<()> {
    let mut input = BufReader::new(MultiGzDecoder::new(File::open(path)?));
    let mut seen = HashSet::new();
    let mut name = String::new();
    let mut bases = Vec::new();
    let mut line = String::new();
    while input.read_line(&mut line)? != 0 {
        if let Some(header) = line.strip_prefix('>') {
            if !name.is_empty() {
                visit(&name, &bases);
                bases.clear();
            }
            name = header
                .split_whitespace()
                .next()
                .ok_or("empty contig name")?
                .to_owned();
            if !seen.insert(name.clone()) {
                return Err(format!("duplicate contig {name}").into());
            }
        } else {
            line.make_ascii_uppercase();
            bases.extend_from_slice(line.trim_end().as_bytes());
        }
        line.clear();
    }
    visit(&name, &bases);
    for chr in 1..=10 {
        if !seen.contains(&format!("chr{chr}")) {
            return Err(format!("missing chr{chr}").into());
        }
    }
    Ok(())
}

fn starts(chr: u8, size: usize, length: usize, limit: usize) -> Vec<usize> {
    // Retain the smallest (digest, start) tuples without sorting millions of starts.
    let mut first = BinaryHeap::new();
    for start in (100..=size.saturating_sub(length + K)).step_by(100) {
        let key = format!("{SEED}|B73v5:{chr}:{start}:{length}");
        let item = (Sha256::digest(key), start);
        if first.len() < limit {
            first.push(item);
        } else if item < *first.peek().unwrap() {
            *first.peek_mut().unwrap() = item;
        }
    }
    first
        .into_sorted_vec()
        .into_iter()
        .map(|(_, s)| s)
        .collect()
}

fn code(base: u8) -> Option<u64> {
    match base {
        b'A' => Some(0),
        b'C' => Some(1),
        b'G' => Some(2),
        b'T' => Some(3),
        _ => None,
    }
}

fn word(bases: &[u8]) -> u64 {
    bases.iter().fold(0, |n, &b| (n << 2) | code(b).unwrap())
}

fn reverse(mut key: u64) -> u64 {
    let mut rc = 0;
    for _ in 0..K {
        rc = (rc << 2) | (3 - (key & 3));
        key >>= 2;
    }
    rc
}

#[derive(Default, Debug, PartialEq)]
enum Hit {
    #[default]
    Missing,
    Unique(String, usize),
    Multiple,
}

// Only look up a full 62-bit key if its suffix is interesting. Always count
// overlapping hits, including across FASTA lines, never across contig boundaries.
struct Index {
    hits: HashMap<u64, [Hit; 3]>,
    suffixes: Vec<bool>,
}

impl Index {
    const MASK: usize = (1 << 20) - 1;

    fn new() -> Self {
        Self {
            suffixes: vec![false; Self::MASK + 1],
            hits: HashMap::new(),
        }
    }

    fn register(&mut self, key: u64) {
        for k in [key, reverse(key)] {
            self.suffixes[k as usize & Self::MASK] = true;
            self.hits.entry(k).or_default();
        }
    }

    fn scan(&mut self, assembly: usize, contig: &str, bases: &[u8]) {
        let (mut key, mut valid) = (0u64, 0usize);
        for (i, &base) in bases.iter().enumerate() {
            let Some(bits) = code(base) else {
                valid = 0;
                continue;
            };
            key = ((key << 2) | bits) & ((1 << (2 * K)) - 1);
            valid += 1;
            if valid >= K
                && self.suffixes[key as usize & Self::MASK]
                && let Some(hits) = self.hits.get_mut(&key)
            {
                hits[assembly] = match hits[assembly] {
                    Hit::Missing => Hit::Unique(contig.into(), i + 1 - K),
                    _ => Hit::Multiple,
                };
            }
        }
    }

    fn location(&self, assembly: usize, key: u64) -> String {
        let plus = &self.hits[&key][assembly];
        let minus = &self.hits[&reverse(key)][assembly];
        match (plus, minus) {
            (Hit::Missing, Hit::Missing) => "missing".into(),
            (Hit::Unique(c, s), Hit::Missing) => format!("{c}:{s}:+"),
            (Hit::Missing, Hit::Unique(c, s)) => format!("{c}:{s}:-"),
            _ => "multiple".into(),
        }
    }
}

fn main() -> Result<()> {
    let mut args = std::env::args_os().skip(1);
    let cache = PathBuf::from(args.next().ok_or("expected external cache directory")?);
    let limit: usize = args
        .next()
        .ok_or("expected prefix size")?
        .to_string_lossy()
        .parse()?;
    if limit == 0
        || args.next().is_some()
        || cache
            .canonicalize()?
            .starts_with(env!("CARGO_MANIFEST_DIR"))
    {
        return Err("usage: maize_flanks EXTERNAL_CACHE POSITIVE_PREFIX_SIZE".into());
    }
    let files = verified_fastas(&cache)?;
    let mut index = Index::new();
    let mut windows = Vec::new();
    contigs(&files[0], |name, bases| {
        let Some(chr @ 1..=10) = name.strip_prefix("chr").and_then(|c| c.parse::<u8>().ok()) else {
            return;
        };
        for length in [150, 1000] {
            for (rank, s) in starts(chr, bases.len(), length, limit)
                .into_iter()
                .enumerate()
            {
                let span = &bases[s - K..s + length + K];
                let anchors = span.iter().all(|&b| code(b).is_some()).then(|| {
                    let keys = [word(&span[..K]), word(&span[K + length..])];
                    for k in keys {
                        index.register(k);
                    }
                    keys
                });
                windows.push((chr, length, rank, s, anchors));
            }
        }
    })?;
    windows.sort_unstable();
    for (assembly, path) in files.iter().enumerate() {
        contigs(path, |name, bases| index.scan(assembly, name, bases))?;
    }
    let path = cache.join(format!("flanks-{limit}.tsv"));
    let mut out = BufWriter::new(File::create(&path)?);
    writeln!(
        out,
        "locus_id\trank\tB73_left\tB73_right\tOh43_left\tOh43_right\tCML247_left\tCML247_right"
    )?;
    for (chr, length, rank, s, anchors) in windows {
        write!(out, "B73v5:{chr}:{s}:{length}\t{}", rank + 1)?;
        for assembly in 0..3 {
            if let Some(keys) = anchors {
                for key in keys {
                    write!(out, "\t{}", index.location(assembly, key))?;
                }
            } else {
                write!(out, "\tambiguous_b73\tambiguous_b73")?;
            }
        }
        writeln!(out)?;
    }
    out.flush()?;
    println!("Flank cache only, not a panel: {}", path.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_is_stable_including_last_possible_start() {
        // Independent hashlib.sha256 order on the ten eligible grid starts.
        let size = 1000 + 150 + K;
        assert_eq!(starts(1, size, 150, 5), [100, 200, 700, 500, 1000]);
        assert_eq!(starts(1, size, 150, 3), [100, 200, 700]);
        assert_eq!(starts(1, size - 1, 150, 10).len(), 9);
    }

    #[test]
    fn reverse_strand_and_unplaced_duplicates_count() {
        let mut index = Index::new();
        let key = word(&[b'A'; K]);
        index.register(key);
        index.scan(0, "chr1", &[b'A'; K]);
        index.scan(1, "chr2", &[b'T'; K]);
        assert_eq!(index.location(0, key), "chr1:0:+");
        assert_eq!(index.location(1, key), "chr2:0:-");
        assert_eq!(index.location(2, key), "missing");
        index.scan(0, "scaf_21", &[b'T'; K]);
        assert_eq!(index.location(0, key), "multiple");
        index.scan(2, "chr1", &[b'A'; K + 1]);
        assert_eq!(index.location(2, key), "multiple");
    }

    #[test]
    fn matches_do_not_cross_ambiguous_bases_or_contigs() {
        let mut index = Index::new();
        let key = word(&[b'C'; K]);
        index.register(key);
        let mut bases = [b'C'; K + 2];
        bases[2] = b'N';
        index.scan(0, "chr1", &bases);
        index.scan(0, "chr2", &[b'C'; 15]);
        assert_eq!(index.location(0, key), "missing");
        bases[2] = b'C';
        bases[1] = b'N';
        index.scan(0, "chr3", &bases);
        assert_eq!(index.location(0, key), "chr3:2:+");
    }
}
