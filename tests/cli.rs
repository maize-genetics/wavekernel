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
    for args in [&["--unknown"][..], &["--version", "extra"]] {
        let output = run(args);
        assert_eq!(output.status.code(), Some(2));
        assert!(output.stdout.is_empty());
        assert!(String::from_utf8(output.stderr).unwrap().contains("--help"));
    }
}
