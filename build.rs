use std::{env, fs, path::PathBuf, process::Command};

fn main() {
    println!("cargo:rerun-if-changed=src");
    let out = PathBuf::from(env::var("OUT_DIR").unwrap());
    let wasm = out.join("player.wasm");
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") || env::var("CARGO_FEATURE_CLI").is_err() {
        return;
    }
    let dir = out.join("wasm");
    let ok = Command::new(env::var("CARGO").unwrap())
        .args(["build", "--release", "--lib", "--target", "wasm32-unknown-unknown", "--no-default-features", "--target-dir"])
        .arg(&dir)
        .args(["--config", "profile.release.opt-level='s'", "--config", "profile.release.lto=true", "--config", "profile.release.codegen-units=1"])
        .args(["--config", "profile.release.panic='abort'", "--config", "profile.release.strip=true"])
        .env_remove("CARGO_ENCODED_RUSTFLAGS")
        .status()
        .is_ok_and(|s| s.success());
    let built = dir.join("wasm32-unknown-unknown/release/fourier_trace.wasm");
    if !ok || fs::copy(&built, &wasm).is_err() {
        println!("cargo:warning=wasm player did not build, html export disabled (needs rustup target add wasm32-unknown-unknown)");
        fs::write(&wasm, b"").unwrap();
    }
}
