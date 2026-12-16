//! WK24's pre-scoring lock. No split or file argument by design.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fs};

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

pub struct WindowGroup {
    pub query: String,
    pub bp: usize,
    pub ids: Vec<String>,
    pub pairs: Vec<(Vec<u8>, Vec<u8>)>,
}

pub fn groups() -> Result<Vec<WindowGroup>, Box<dyn Error>> {
    let text = fs::read_to_string("testdata/golden/maize-v3/panel/development.jsonl")?;
    if crate::digest(Sha256::new_with_prefix(text.as_bytes())) != DEVELOPMENT {
        return Err("WK24 development manifest differs from the pre-scoring lock".into());
    }
    let groups = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Group>, _>>()?;
    let index: BTreeMap<_, _> = groups.iter().map(|g| (g.query.as_str(), g)).collect();
    let mut output = Vec::new();
    for group in &groups {
        for (i, window) in group.windows.iter().enumerate() {
            let query = window.sequences["B73"].bases.as_bytes();
            let mut ids = Vec::new();
            let mut pairs = Vec::new();
            for candidate in &group.candidates {
                let (name, locus) = candidate.id.split_once('@').ok_or("invalid ID")?;
                let other = &index[locus].windows[i].sequences[name];
                ids.push(candidate.id.clone());
                pairs.push((query.to_vec(), other.bases.as_bytes().to_vec()));
            }
            output.push(WindowGroup {
                query: group.query.clone(),
                bp: window.bp,
                ids,
                pairs,
            });
        }
    }
    Ok(output)
}
