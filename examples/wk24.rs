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
    use serde_json::json;
    use std::error::Error;
    use wavekernel::{Batch, Pair, Score, bench::development, cpu::CpuScorer};

    pub fn development() -> Result<String, Box<dyn Error>> {
        let mut cpu = CpuScorer::new(1)?;
        let mut output = String::new();
        for group in development::groups()? {
            let ids = group.ids;
            let mut pairs = Vec::new();
            for (j, (query, other)) in group.pairs.iter().enumerate() {
                pairs.push(Pair::new(j.try_into()?, query, other)?);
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
                "query": group.query, "bp": group.bp, "ids": ids,
                "costs": costs, "minimum": minimum, "winners": winners
            });
            output.push_str(&row.to_string());
            output.push('\n');
        }
        Ok(output)
    }

    #[test]
    fn all_development_costs_and_ties_replay_in_order() {
        let frozen =
            std::fs::read_to_string("testdata/golden/maize-v3/development-oracle.jsonl").unwrap();
        assert_eq!(development().unwrap(), frozen);
    }
}
