use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_wavekernel"))
        .args(args)
        .output()
        .expect("failed to launch wavekernel")
}

#[test]
fn help_is_available_without_a_backend() {
    for args in [&[][..], &["-h"], &["--help"]] {
        let output = run(args);
        assert!(output.status.success());
        let help = String::from_utf8(output.stdout).unwrap();
        assert!(help.contains("Usage: wavekernel"));
        assert!(help.contains("--version"));
        assert!(help.contains("wavekernel demo"));
    }
}

#[test]
fn version_matches_the_package() {
    let output = run(&["--version"]);
    assert!(output.status.success());
    assert_eq!(
        String::from_utf8(output.stdout).unwrap().trim(),
        concat!("wavekernel ", env!("CARGO_PKG_VERSION"))
    );
}

#[test]
fn invalid_arguments_report_usage_on_stderr() {
    for args in [
        &["--unknown"][..],
        &["--version", "extra"],
        &["demo", "--holdout"],
        &["bench", "--sweet-spot"],
        &["bench", "--sweet-spot-full", "3"],
        &["bench", "--sweet-spot", "1", "--maize"],
        &["bench", "--sweet-spot", "2", "--workers", "4"],
        &["bench", "--structural"],
        &["bench", "--structural-50k", "3"],
        &["bench", "--structural", "1", "--workers", "4"],
        &["bench", "--structural", "2", "--maize"],
        &["bench", "--preprocess"],
        &["bench", "--preprocess-50k", "0"],
        &["bench", "--preprocess", "3"],
        &["bench", "--preprocess", "1", "--maize"],
        &["bench", "--preprocess-50k", "2", "--workers", "4"],
        &["bench", "--preprocess", "1", "--full"],
        &["bench", "--sweet-spot", "1", "--structural", "2"],
        &["bench", "--structural", "1", "--preprocess", "1"],
        &["bench", "--preprocess", "2", "--prescreen"],
    ] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}

#[cfg(not(all(feature = "gpu", feature = "wfa2")))]
#[test]
fn demo_requires_real_backends() {
    let output = run(&["demo"]);
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("--features gpu,wfa2"));
}

#[cfg(all(feature = "gpu", feature = "wfa2"))]
#[test]
fn demo_ranks_both_founders_and_keeps_all_minima() {
    let output = run(&["demo"]);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8(output.stdout).unwrap();
    let costs: Vec<_> = stdout.lines().filter(|s| s.starts_with("cost=")).collect();
    assert_eq!(
        costs,
        [
            "cost=0 CML247 B73v5:1:15266600:150 same minimum",
            "cost=0 Oh43 B73v5:1:15266600:150 same minimum",
            "cost=106 CML247 B73v5:1:284922800:150 decoy",
            "cost=106 Oh43 B73v5:1:284922800:150 decoy",
        ]
    );
}
