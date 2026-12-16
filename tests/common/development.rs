use wavekernel::{Pair, PairResult, Score};

// Recognize single edits directly, without using any aligner to pick controls.
fn one_edit(a: &[u8], b: &[u8]) -> Option<u32> {
    if a.len() == b.len() {
        return (a.iter().zip(b).filter(|(x, y)| x != y).count() == 1).then_some(1);
    }
    let (short, long) = if a.len() < b.len() { (a, b) } else { (b, a) };
    let gap = long.len() - short.len();
    let prefix = short.iter().zip(long).take_while(|(x, y)| x == y).count();
    (short[prefix..] == long[prefix + gap..]).then_some(gap as u32 + 1)
}

pub fn controls(manifest: &str) -> (Vec<Pair<'_>>, Vec<PairResult>) {
    let mut pairs = vec![];
    let mut expected = vec![];
    let mut substitutions = 0;
    let mut gaps = 0;
    for row in manifest.lines().skip(1) {
        if !row.starts_with("wavekernel-maize-v1\tdevelopment\t") {
            continue;
        }
        let fields: Vec<_> = row.split('\t').collect();
        assert!((1..=8).contains(&fields[5].parse::<u8>().unwrap()));
        let (a, b) = (fields[10].as_bytes(), fields[18].as_bytes());
        let mut add = |candidate, value| {
            let id = pairs.len() as u32;
            pairs.push(Pair::new(id, a, candidate).unwrap());
            expected.push(PairResult {
                id,
                score: Score::Complete(value),
            });
        };
        add(a, 0);
        if let Some(value) = one_edit(a, b) {
            add(b, value);
            if value == 1 {
                substitutions += 1;
            } else {
                gaps += 1;
            }
        }
    }
    assert_eq!(pairs.len() - substitutions - gaps, 320);
    assert_eq!((substitutions, gaps), (34, 14));
    println!("development: {substitutions} substitutions, {gaps} isolated gaps");
    (pairs, expected)
}
