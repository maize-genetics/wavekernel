# Frozen maize inputs v1

Generated without alignment scores. Do not edit these files by hand.
Chromosomes 9 and 10 are reserved for WK08, including challenge rows.
See the [protocol](../../../docs/maize-controls.md) and
[source and build instructions](../../../docs/handoffs/WK03.md).

FASTA `chrN`, GFF `B73_chrN` and summary `N` refer to the same chromosome.
Manifest coordinates are zero-based half-open, excluding both 31-base anchors.
Use `(decoy_id, founder)` to look up the other candidate in the same file.
Only `role=query` rows define challenge comparisons. Repeat and TE annotations
refer to the query. No verified duplicated-locus annotation was available.

Prepared with Rust 1.96.1 (locked dependencies) and Python 3.9.6.
From the repository root with `cache`, `archive` and a new `out` directory:

```sh
cargo run --locked --release --features maize --example maize_flanks -- "$cache" 2048
python3 tools/maize_panel.py "$cache" "$archive" "$out"
(cd "$out" && shasum -a 256 -c SHA256SUMS)
```

- Generator SHA-256: `13237303d371ca7a900dbbf9247e9864cb48e25a2c9a7209fcceaf7f65bfcd88`
- Scanner SHA-256: `545a641a3c07eb4e0fdecd427c8217443eb74befc8dd13a19d0065695da63124`
- Ranked flank cache SHA-256: `61a7b7942ea9d414bc30a6db388dd67791b32101d73d2201a43ebc126a03ef8e`
