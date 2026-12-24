#![allow(clippy::unwrap_used, clippy::expect_used)]
// Build scripts run on the host with std (outside kernel's no_std).

use std::path::PathBuf;

fn main() {
    // `target/initramfs.img` is produced by xtask before the kernel is built.
    // Copy it into OUT_DIR so `include_bytes!` gets a stable path and plain
    // `cargo check` still works with an empty placeholder archive.
    let manifest = PathBuf::from(std::env::var_os("CARGO_MANIFEST_DIR").unwrap());
    let src = manifest
        .parent()
        .unwrap()
        .join("target")
        .join("initramfs.img");
    let out = PathBuf::from(std::env::var_os("OUT_DIR").unwrap());
    println!("cargo:rerun-if-changed={}", src.display());

    let data = if src.exists() {
        std::fs::read(&src).unwrap()
    } else {
        let mut empty = Vec::new();
        empty.extend_from_slice(b"SHAKFS01");
        empty.extend_from_slice(&0u32.to_le_bytes());
        empty
    };
    std::fs::write(out.join("initramfs.img"), data).unwrap();

    // Embed build metadata: commit SHA, profile, toolchain (Phase D).
    // Use git command if available, fall back to "unknown".
    let git_hash = std::process::Command::new("git")
        .args(["rev-parse", "--short", "HEAD"])
        .current_dir(&manifest.parent().unwrap())
        .output()
        .ok()
        .and_then(|o| if o.status.success() { String::from_utf8(o.stdout).ok() } else { None })
        .unwrap_or_else(|| "unknown".to_string());

    let profile = std::env::var("PROFILE").unwrap_or_else(|_| "unknown".to_string());
    let toolchain = std::env::var("TARGET").unwrap_or_else(|_| "unknown".to_string());
    
    // Get commit timestamp as fallback when `date` is unavailable
    let timestamp = std::process::Command::new("git")
        .args(["log", "-1", "--format=%cI"])
        .current_dir(&manifest.parent().unwrap())
        .output()
        .ok()
        .and_then(|o| if o.status.success() { String::from_utf8(o.stdout).ok() } else { None })
        .unwrap_or_else(|| "unknown".to_string());

    println!("cargo:rustc-env=BUILD_COMMIT={}", git_hash.trim());
    println!("cargo:rustc-env=BUILD_PROFILE={}", profile);
    println!("cargo:rustc-env=BUILD_TOOLCHAIN={}", toolchain);
    println!("cargo:rustc-env=BUILD_TIMESTAMP={}", timestamp.trim());
    println!("cargo:rerun-if-changed={}", manifest.join("build.rs").display());
}
