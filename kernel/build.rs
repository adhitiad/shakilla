#![allow(clippy::unwrap_used, clippy::expect_used)]
// Build scripts run on the host with std; the kernel no-unwrap guard does not
// apply here.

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
}
