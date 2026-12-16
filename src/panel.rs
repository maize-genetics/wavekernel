//! Read only the two byte-for-byte frozen WK03 tables. The digests pin the
//! schemas, row order, quotas and reciprocal links checked by check_maize.py.
use sha2::{Digest, Sha256};
use std::fs;

pub struct Panel {
    text: String,
    challenge: bool,
}

#[derive(Clone, Copy)]
pub struct Row<'a> {
    pub class: &'a str,
    pub split: &'a str,
    pub locus: &'a str,
    pub founder: &'a str,
    pub length: usize,
    pub chromosome: u8,
    pub query: &'a [u8],
    pub candidate: &'a [u8],
    decoy: &'a str,
    is_query: bool,
}

impl Panel {
    pub fn primary() -> Result<Self, String> {
        Self::load(
            "manifest.tsv",
            "55ed05db1946d7d22c4f798aba9a380ec69e66214bd28e8dd5cd11fabefc1316",
            false,
        )
    }

    pub fn challenges() -> Result<Self, String> {
        Self::load(
            "challenges.tsv",
            "056e24c00f30826f85a2ec6b42294e14b9977c23f0f00b1f13b8fe891ba10446",
            true,
        )
    }

    fn load(name: &str, expected: &str, challenge: bool) -> Result<Self, String> {
        let text = fs::read_to_string(format!("testdata/golden/maize/{name}"))
            .map_err(|e| format!("{name} unavailable: {e}"))?;
        if crate::digest(Sha256::new_with_prefix(&text)) != expected {
            return Err(format!("{name} failed frozen SHA-256 check"));
        }
        Ok(Self { text, challenge })
    }

    pub fn rows(&self) -> impl Iterator<Item = Row<'_>> {
        self.text.lines().skip(1).map(|line| {
            let fields: Vec<_> = line.split('\t').collect();
            let (class, is_query, f) = if self.challenge {
                (fields[0], fields[3] == "query", &fields[4..])
            } else {
                ("primary", true, &fields[..])
            };
            Row {
                class,
                is_query,
                split: f[1],
                locus: f[2],
                decoy: f[3],
                length: f[4].parse().unwrap(),
                chromosome: f[5].parse().unwrap(),
                query: f[10].as_bytes(),
                founder: f[12],
                candidate: f[18].as_bytes(),
            }
        })
    }

    /// Resolve within this table and split, using the same founder's interior.
    pub fn comparisons(&self, split: &str) -> Result<Vec<(Row<'_>, Row<'_>)>, String> {
        let rows: Vec<_> = self.rows().filter(|r| r.split == split).collect();
        rows.iter()
            .filter(|r| r.is_query)
            .map(|&r| {
                let decoy = rows
                    .iter()
                    .find(|d| d.locus == r.decoy && d.founder == r.founder && d.decoy == r.locus)
                    .ok_or_else(|| format!("missing decoy for {} {}", r.locus, r.founder))?;
                Ok((r, *decoy))
            })
            .collect()
    }
}

#[test]
fn frozen_comparisons_resolve_within_founder_and_split() {
    let primary = Panel::primary().unwrap();
    let challenges = Panel::challenges().unwrap();
    for (split, n, stress) in [("development", 320, 38), ("holdout", 80, 9)] {
        for (panel, expected) in [(&primary, n), (&challenges, stress)] {
            let pairs = panel.comparisons(split).unwrap();
            assert_eq!(pairs.len(), expected);
            for (query, decoy) in pairs {
                assert!(query.is_query);
                assert_eq!(decoy.is_query, !panel.challenge);
                assert_eq!(query.chromosome >= 9, split == "holdout");
                assert_eq!(query.chromosome, decoy.chromosome);
                assert_eq!(query.length, decoy.length);
                assert_eq!(query.class, decoy.class);
                assert_eq!(query.founder, decoy.founder);
                assert_ne!(query.locus, decoy.locus);
                assert_eq!(query.decoy, decoy.locus);
                assert_eq!(decoy.decoy, query.locus);
            }
        }
    }
}
