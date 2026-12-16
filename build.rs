use std::{env, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=Cargo.lock");
    let rustc = Command::new(env::var_os("RUSTC").unwrap())
        .arg("-V")
        .output()
        .unwrap();
    println!(
        "cargo:rustc-env=WK_RUSTC={}",
        String::from_utf8_lossy(&rustc.stdout).trim()
    );
    for key in [
        "TARGET",
        "PROFILE",
        "OPT_LEVEL",
        "DEBUG",
        "CARGO_ENCODED_RUSTFLAGS",
    ] {
        let value = env::var(key).unwrap_or_default().replace('\x1f', " ");
        println!("cargo:rustc-env=WK_{key}={value}");
    }
    for (key, name) in [("WGPU", "wgpu"), ("WFA2", "biodiff-wfa2-sys")] {
        let version = include_str!("Cargo.lock")
            .split_once(&format!("\nname = \"{name}\"\nversion = \""))
            .and_then(|(_, rest)| rest.split_once('"'))
            .expect("missing locked backend version")
            .0;
        println!("cargo:rustc-env=WK_{key}={version}");
    }
}
