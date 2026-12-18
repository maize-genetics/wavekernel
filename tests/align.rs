use std::process::{Command, Output};

fn align() -> Command {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_wavekernel"));
    cmd.arg("align");
    cmd
}

fn check(cmd: &mut Command, code: i32) -> Output {
    let output = cmd.output().unwrap();
    assert_eq!(output.status.code(), Some(code), "{cmd:?}: {output:?}");
    assert_eq!(output.stderr.is_empty(), code == 0, "{output:?}");
    output
}

#[test]
fn help_and_argument_errors_do_not_need_a_backend() {
    let help = check(align().arg("--help"), 0);
    assert!(String::from_utf8(help.stdout).unwrap().contains("--cigar"));
    check(&mut align(), 2);
    for args in [
        ["--mode", "local"],
        ["--backend", "metal"],
        ["--pairing", "name"],
        ["--threads", "0"],
        ["--threads", "65"],
        ["--batch-size", "0"],
        ["--batch-size", "1025"],
        ["--max-bases", "0"],
        ["--max-bases", "18446744073709551615"],
        ["--query", "duplicate"],
        ["--cigar", "--cigar"],
        ["--output", "--cigar"],
    ] {
        check(
            align()
                .args(["--query", "q", "--reference", "r"])
                .args(args),
            2,
        );
    }
}

#[cfg(not(feature = "wfa2"))]
#[test]
fn default_build_explains_feature() {
    let out = check(align().args(["--query", "q", "--reference", "r"]), 1);
    assert!(
        String::from_utf8(out.stderr)
            .unwrap()
            .contains("--features wfa2")
    );
}

#[cfg(feature = "wfa2")]
mod cpu {
    use super::*;
    use flate2::{Compression, write::GzEncoder};
    use std::{
        fs,
        io::{self, Write},
        path::PathBuf,
        sync::atomic::{AtomicUsize, Ordering},
    };

    struct Files(PathBuf);

    impl Files {
        fn new(q: &[u8], r: &[u8]) -> Self {
            static NEXT: AtomicUsize = AtomicUsize::new(0);
            let dir = std::env::temp_dir().join(format!(
                "wk-align-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&dir).unwrap();
            // Deliberately misleading suffixes: detect compression from the stream.
            fs::write(dir.join("q.gz"), q).unwrap();
            fs::write(dir.join("r.fa"), r).unwrap();
            Self(dir)
        }

        fn cmd(&self) -> Command {
            let mut cmd = align();
            cmd.current_dir(&self.0)
                .args(["--query", "q.gz", "--reference", "r.fa"]);
            cmd
        }

        fn failure(&self) -> String {
            let out = check(self.cmd().args(["--output", "out", "--batch-size", "1"]), 1);
            assert!(out.stdout.is_empty());
            assert!(!self.0.join("out").exists());
            assert!(
                fs::read_dir(&self.0)
                    .unwrap()
                    .all(|f| { matches!(f.unwrap().file_name().to_str(), Some("q.gz" | "r.fa")) })
            );
            String::from_utf8(out.stderr).unwrap()
        }
    }

    impl Drop for Files {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    fn gzip(bytes: &[u8]) -> Vec<u8> {
        let mut encoder = GzEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(bytes).unwrap();
        encoder.finish().unwrap()
    }

    #[test]
    fn ordered_checked_paths_and_scores() {
        let files = Files::new(
            b">q0 desc\r\ngt\r\ntac\r\n>q1\nGAC\n>q2\nACGT\n",
            &gzip(b">r0\nGAC\n>r1\nGTTAC\n>r2\nATGT\n"),
        );
        let paths = include_str!("../docs/handoffs/epic-6/P3-sample.tsv");
        let scores: String = paths
            .lines()
            .map(|s| format!("{}\n", s.rsplit_once('\t').unwrap().0))
            .collect();
        for (name, args, expected) in [
            ("scores", &["--threads", "4"][..], scores.as_str()),
            ("paths", &["--threads", "1", "--cigar"][..], paths),
        ] {
            let out = check(
                files
                    .cmd()
                    .args(["--pairing", "order", "--mode", "global", "--backend", "cpu"])
                    .args(args)
                    .args(["--output", name]),
                0,
            );
            assert!(out.stdout.is_empty());
            assert_eq!(fs::read_to_string(files.0.join(name)).unwrap(), expected);
        }
        assert_eq!(check(&mut files.cmd(), 0).stdout, scores.as_bytes());
        assert_eq!(
            check(files.cmd().arg("--cigar"), 0).stdout,
            paths.as_bytes()
        );
    }

    #[test]
    fn repeated_ids_and_gzip_members_across_batches() {
        let query = format!(">  α\t{}\nac\n", "d".repeat(32768)).repeat(37);
        let mut reference = gzip(b">x\nA");
        reference.extend(gzip(format!("T\n{}", ">x\nAT\n".repeat(36)).as_bytes()));
        let files = Files::new(query.as_bytes(), &reference);
        for path in [false, true] {
            let mut cmd = files.cmd();
            if path {
                cmd.arg("--cigar");
            }
            let serial = check(cmd.args(["--batch-size", "1"]), 0).stdout;
            let text = std::str::from_utf8(&serial).unwrap();
            assert_eq!(text.lines().count(), 38);
            for (i, line) in text.lines().skip(1).enumerate() {
                let cigar = if path { "\t1=1X" } else { "" };
                assert_eq!(line, format!("{i}\tα\tx\t2\t2\t1\t2\t2{cigar}"));
            }
            for workers in ["4", "10"] {
                let mut cmd = files.cmd();
                if path {
                    cmd.arg("--cigar");
                }
                assert_eq!(
                    check(cmd.args(["--threads", workers, "--batch-size", "11"]), 0).stdout,
                    serial
                );
            }
        }
    }

    #[test]
    fn malformed_and_unpaired_records_never_publish() {
        let one = b">a\nA\n";
        for bad in [
            &b""[..],
            b"AC\n",
            b"> \t\nA",
            b">a",
            b">a\n>b\nC",
            b">\xff\nA",
            b">a\nA\n>b\nG",
        ] {
            Files::new(bad, one).failure();
        }
        Files::new(one, b">a\nA\n>b\nG").failure();
        let error = Files::new(b">a\nA\n>bad desc\nAG\nN", b">b\nA\n>c\nAGC").failure();
        for part in ["q.gz", "record 2", "bad", "N", "offset 2"] {
            assert!(error.contains(part), "{error}");
        }
        assert!(
            Files::new(one, b">ref\nA ")
                .failure()
                .contains("r.fa: record 1 (ref)")
        );
        let files = Files::new(one, one);
        fs::remove_file(files.0.join("q.gz")).unwrap();
        assert!(files.failure().contains("q.gz"));
    }

    #[test]
    fn corrupt_gzip_and_oversize_decompressed_records_fail() {
        let one = b">a\nA\n";
        let mut corrupt = gzip(one);
        let crc = corrupt.len() - 8;
        corrupt[crc] ^= 1;
        Files::new(one, &corrupt).failure();
        let mut truncated = gzip(one);
        truncated.pop();
        Files::new(one, &truncated).failure();
        Files::new(one, &[gzip(one), truncated].concat()).failure();
        let header = format!(">{}\nA", "x".repeat(65536));
        assert!(
            Files::new(&gzip(header.as_bytes()), one)
                .failure()
                .contains("header")
        );
        let blanks = format!(">x\nA\n{}", "\n".repeat(310000));
        assert!(
            Files::new(one, &gzip(blanks.as_bytes()))
                .failure()
                .contains("decompressed")
        );
    }

    #[test]
    fn sequence_limit_is_inclusive_and_can_be_raised() {
        let mut seq = format!(">a\n{}", "a".repeat(100_000));
        let files = Files::new(seq.as_bytes(), seq.as_bytes());
        assert!(
            check(files.cmd().arg("--cigar"), 0)
                .stdout
                .ends_with(b"\t100000=\n")
        );
        seq.push('A');
        let files = Files::new(seq.as_bytes(), &gzip(seq.as_bytes()));
        assert!(files.failure().contains("--max-bases 100000"));
        let out = check(files.cmd().args(["--max-bases", "100001", "--cigar"]), 0);
        assert!(out.stdout.ends_with(b"\t100001=\n"));
    }

    #[test]
    fn no_clobber_and_broken_stdout() {
        let files = Files::new(b">q\nAC", b">r\nAT");
        fs::write(files.0.join("out"), b"sentinel").unwrap();
        for dest in ["q.gz", "./r.fa", "out"] {
            let path = files.0.join(dest);
            let original = fs::read(&path).unwrap();
            check(files.cmd().args(["--output", dest]), 1);
            assert_eq!(fs::read(path).unwrap(), original);
        }
        let (read, write) = io::pipe().unwrap();
        drop(read);
        check(files.cmd().stdout(write), 1);
    }
}
