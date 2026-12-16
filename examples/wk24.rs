//! Exhaustive CPU oracle. Only the pinned development split is addressable.

#[cfg(not(feature = "wfa2"))]
fn main() -> Result<(), &'static str> {
    Err("WK24 development scoring requires --features wfa2")
}

#[cfg(feature = "wfa2")]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    if std::env::args_os().len() != 1 {
        return Err("WK24 takes no arguments; only development may be scored".into());
    }
    print!("{}", oracle::development()?);
    Ok(())
}

#[cfg(feature = "wfa2")]
mod oracle {
    use serde::Deserialize;
    use serde_json::json;
    use sha2::{Digest, Sha256};
    use std::{collections::BTreeMap, error::Error, fs};
    use wavekernel::{Batch, Pair, Score, cpu::CpuScorer};

    const DEVELOPMENT: &str = "b11a37d99cdf2da1d59a7f88bae61d04c3b4bb14a19ca085b88782380fd6e1b6";

    #[derive(Deserialize)]
    struct Sequence {
        bases: String,
    }

    #[derive(Deserialize)]
    struct Window {
        bp: usize,
        sequences: BTreeMap<String, Sequence>,
    }

    #[derive(Deserialize)]
    struct Candidate {
        id: String,
    }

    #[derive(Deserialize)]
    struct Group {
        query: String,
        candidates: Vec<Candidate>,
        windows: [Window; 2],
    }

    pub fn development() -> Result<String, Box<dyn Error>> {
        let text = fs::read_to_string("testdata/golden/maize-v3/panel/development.jsonl")?;
        let digest: String = Sha256::digest(text.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        if digest != DEVELOPMENT {
            return Err("WK24 development manifest differs from the pre-scoring lock".into());
        }
        let groups = text
            .lines()
            .map(serde_json::from_str)
            .collect::<Result<Vec<Group>, _>>()?;
        let index: BTreeMap<_, _> = groups.iter().map(|g| (g.query.as_str(), g)).collect();
        let mut cpu = CpuScorer::new(1)?;
        let mut output = String::new();
        for group in &groups {
            let ids: Vec<_> = group.candidates.iter().map(|c| c.id.as_str()).collect();
            for (i, window) in group.windows.iter().enumerate() {
                let query = window.sequences["B73"].bases.as_bytes();
                let mut pairs = Vec::new();
                for (j, id) in ids.iter().enumerate() {
                    let (name, locus) = id.split_once('@').ok_or("invalid ID")?;
                    let other = &index[locus].windows[i].sequences[name];
                    pairs.push(Pair::new(j.try_into()?, query, other.bases.as_bytes())?);
                }
                // Batch checks count and order; j is local to (query, bp).
                let mut costs = Vec::new();
                for result in cpu.score(&Batch::new(pairs)?)? {
                    let Score::Complete(cost) = result.score else {
                        return Err("incomplete WFA2 result".into());
                    };
                    costs.push(cost);
                }
                let minimum = costs.iter().min().ok_or("empty group")?;
                let winners: Vec<_> = ids
                    .iter()
                    .zip(&costs)
                    .filter_map(|(id, cost)| (cost == minimum).then_some(id))
                    .collect();
                let row = json!({
                    "query": group.query, "bp": window.bp, "ids": ids,
                    "costs": costs, "minimum": minimum, "winners": winners
                });
                output.push_str(&row.to_string());
                output.push('\n');
            }
        }
        Ok(output)
    }

    #[test]
    fn all_development_costs_and_ties_replay_in_order() {
        let frozen =
            fs::read_to_string("testdata/golden/maize-v3/development-oracle.jsonl").unwrap();
        assert_eq!(development().unwrap(), frozen);
    }
}
