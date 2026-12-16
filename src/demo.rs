use std::error::Error;
use wavekernel::{Batch, Pair, Score, fallback::ExactScorer, minimum_ids, panel::Panel};

pub fn run() -> Result<(), Box<dyn Error>> {
    // First development locus in manifest order, both founders and their
    // matched negative controls. IDs stay with candidates across permutations.
    let panel = Panel::primary()?;
    let rows = panel.comparisons("development")?;
    let [(a, da), (b, db), ..] = rows.as_slice() else {
        return Err("missing development candidates".into());
    };
    if a.locus != b.locus || a.query != b.query || a.founder == b.founder {
        return Err("inconsistent founder rows".into());
    }
    let candidates = [da, a, db, b];
    let mut pairs = Vec::new();
    for (id, row) in candidates.iter().enumerate() {
        pairs.push(Pair::new(id as u32, a.query, row.candidate)?);
    }
    let mut scorer = ExactScorer::new(4)?;
    let mut rank = |pairs| -> Result<_, Box<dyn Error>> {
        let scores = scorer.score(&Batch::new(pairs)?)?;
        let mut minima = minimum_ids(&scores.results).ok_or("unresolved candidate")?;
        minima.sort_unstable();
        let mut ranked = Vec::new();
        for result in scores.results {
            let Score::Complete(cost) = result.score else {
                return Err("unresolved candidate".into());
            };
            ranked.push((cost, result.id));
        }
        ranked.sort_unstable();
        Ok((ranked, minima))
    };
    let ranking = rank(pairs.clone())?;
    pairs.reverse();
    if rank(pairs)? != ranking {
        return Err("candidate order changed the ranking".into());
    }
    let (ranked, minima) = ranking;
    println!("Query: {} (development; fixed interiors)", a.locus);
    for (cost, id) in ranked {
        let row = candidates[id as usize];
        let role = if row.locus == a.locus {
            "same"
        } else {
            "decoy"
        };
        let mark = if minima.contains(&id) { " minimum" } else { "" };
        println!("cost={cost} {} {} {role}{mark}", row.founder, row.locus);
    }
    println!(
        "{} minimum-cost candidates. No haplotype or ancestry inference.",
        minima.len()
    );
    Ok(())
}
