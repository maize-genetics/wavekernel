//! WK24's pre-scoring locks. Only the opt-in WK29 runner opens the final file.
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, error::Error, fs};

/// SHA-256 of the manifest verified by [`groups`].
pub const DEVELOPMENT: &str = "b11a37d99cdf2da1d59a7f88bae61d04c3b4bb14a19ca085b88782380fd6e1b6";
const EVALUATION: &str = "1d84ed634e7ffc465a1c1638b5ebb9e4f8acf6b62bfa842029c67bae4d834eec";
pub const CONFIRMATION: &str = "484cd170895a39c191d874a42b0338400341f53652b55040d476ad83b0b76051";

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
    locked("development", DEVELOPMENT)
}

/// Intermediate evaluation only for the frozen WK25/26 protocols.
pub fn evaluation_groups() -> Result<Vec<WindowGroup>, Box<dyn Error>> {
    locked("evaluation", EVALUATION)
}

fn locked(split: &str, expected: &str) -> Result<Vec<WindowGroup>, Box<dyn Error>> {
    let text = fs::read_to_string(format!("testdata/golden/maize-v3/panel/{split}.jsonl"))?;
    parse(&text, split, expected, false)
}

/// Only the guarded WK29 binary opens the final manifest. Authenticate the
/// entire split before parsing, and never materialize short ranking pairs.
pub fn wk29_windows(text: &str, confirmation: bool) -> Result<Vec<WindowGroup>, Box<dyn Error>> {
    if confirmation {
        parse(text, "confirmation", CONFIRMATION, true)
    } else {
        parse(text, "development", DEVELOPMENT, true)
    }
}

fn parse(
    text: &str,
    split: &str,
    expected: &str,
    full_only: bool,
) -> Result<Vec<WindowGroup>, Box<dyn Error>> {
    if crate::digest(Sha256::new_with_prefix(text.as_bytes())) != expected {
        return Err(format!("WK24 {split} manifest differs from the pre-scoring lock").into());
    }
    let groups = text
        .lines()
        .map(serde_json::from_str)
        .collect::<Result<Vec<Group>, _>>()?;
    let index: BTreeMap<_, _> = groups.iter().map(|g| (g.query.as_str(), g)).collect();
    let mut output = Vec::new();
    for group in &groups {
        for (i, window) in group.windows.iter().enumerate() {
            if full_only && window.bp != 1000 {
                continue;
            }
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
