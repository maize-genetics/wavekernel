// Tiny independent global DP: enumerate every possible final gap length
// instead of implementing a wavefront or tracking affine gap states.
pub fn cost(a: &[u8], b: &[u8]) -> u32 {
    let mut dp = vec![vec![0; b.len() + 1]; a.len() + 1];
    for i in 0..=a.len() {
        for j in 0..=b.len() {
            if i == 0 && j == 0 {
                continue;
            }
            let mut best = usize::MAX;
            if i > 0 && j > 0 {
                best = dp[i - 1][j - 1] + usize::from(a[i - 1] != b[j - 1]);
            }
            for k in 1..=i {
                best = best.min(dp[i - k][j] + 1 + k);
            }
            for k in 1..=j {
                best = best.min(dp[i][j - k] + 1 + k);
            }
            dp[i][j] = best;
        }
    }
    dp[a.len()][b.len()].try_into().unwrap()
}

pub fn fixtures(tsv: &str) -> impl Iterator<Item = [&str; 5]> {
    let mut rows = tsv.lines().skip(1).peekable();
    assert!(rows.peek().is_some(), "empty fixture file");
    rows.map(|row| row.split('\t').collect::<Vec<_>>().try_into().unwrap())
}
