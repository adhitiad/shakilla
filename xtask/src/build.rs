use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::process::Command;

const ARCHIVE_MAGIC: &[u8; 8] = b"SHAKFS01";

pub fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .to_path_buf()
}

pub fn target_dir(release: bool) -> PathBuf {
    workspace_root()
        .join("target")
        .join("x86_64-unknown-none")
        .join(if release { "release" } else { "debug" })
}

pub fn image_dir(release: bool) -> PathBuf {
    let dir = workspace_root()
        .join("target")
        .join("images")
        .join(if release { "release" } else { "debug" });
    std::fs::create_dir_all(&dir).ok();
    dir
}

fn cargo() -> String {
    std::env::var("CARGO").unwrap_or_else(|_| "cargo".into())
}

fn run_command(cmd: &mut Command, what: &str) -> Result<()> {
    let status = cmd
        .status()
        .with_context(|| format!("failed to run {what}"))?;
    if !status.success() {
        bail!("{what} failed with {status}");
    }
    Ok(())
}

pub fn which(exe: &str) -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let candidate = dir.join(exe);
        if candidate.is_file() {
            return Some(candidate);
        }
        if cfg!(windows) {
            let with_exe = dir.join(format!("{exe}.exe"));
            if with_exe.is_file() {
                return Some(with_exe);
            }
        }
    }
    None
}

fn find_tool(name: &str) -> Result<PathBuf> {
    which(name).with_context(|| {
        format!("required tool `{name}` was not found in PATH (install MinGW-w64 gcc/dlltool)")
    })
}

/// Build the Rust userland DLLs, compile the C sample with MinGW, and pack
/// `target/initramfs.img` for the kernel build script to embed.
pub fn build_userland_and_initramfs() -> Result<()> {
    let root = workspace_root();
    let userland_target = root.join("target").join("userland");

    // Build ntdll and kernel32 from crates/wincompat/ (workspace members).
    let mut cmd = Command::new(cargo());
    cmd.arg("build")
        .arg("-p")
        .arg("ntdll")
        .arg("-p")
        .arg("kernel32")
        .args(["--target", "x86_64-pc-windows-msvc", "--release", "--target-dir"])
        .arg(&userland_target);
    run_command(&mut cmd, "userland build")?;

    let release_dir = userland_target
        .join("x86_64-pc-windows-msvc")
        .join("release");
    let ntdll = release_dir.join("ntdll.dll");
    let kernel32 = release_dir.join("kernel32.dll");
    for dll in [&ntdll, &kernel32] {
        if !dll.is_file() {
            bail!("expected DLL was not produced: {}", dll.display());
        }
    }

    let samples_dir = userland_target.join("samples");
    std::fs::create_dir_all(&samples_dir)?;
    let import_lib = samples_dir.join("libkernel32.a");
    let def_file = root.join("crates").join("wincompat").join("kernel32").join("kernel32.def");
    let dlltool = find_tool("dlltool")?;
    let mut cmd = Command::new(dlltool);
    cmd.args(["-m", "i386:x86-64", "-k", "-d"])
        .arg(&def_file)
        .arg("-l")
        .arg(&import_lib);
    run_command(&mut cmd, "dlltool (kernel32 import library)")?;

    let gcc = find_tool("gcc")?;
    let samples = root.join("userland").join("samples");
    let sample_source = samples.join("hello.c");
    let fpu_source = samples.join("fpu_test.c");
    let smp_scale_source = samples.join("smp_scale.c");
    let conformance_source = samples.join("conformance.c");
    let conformance_fs_source = samples.join("conformance_fs.c");
    let conformance_proc_source = samples.join("conformance_proc.c");
    let conformance_mem_source = samples.join("conformance_mem.c");
    let conformance_net_source = samples.join("conformance_net.c");
    let conformance_vol_source = samples.join("conformance_vol.c");
    let sample_exe = samples_dir.join("hello.exe");
    let mut cmd = Command::new(gcc);
    cmd.args([
        "-nostdlib",
        "-nodefaultlibs",
        "-fno-stack-protector",
        "-fno-asynchronous-unwind-tables",
        "-O2",
        "-Wl,--subsystem,console",
        "-Wl,--entry,entry",
        "-Wl,--image-base,0x140000000",
        "-Wl,--dynamicbase",
        "-o",
    ])
    .arg(&sample_exe)
    .arg(&sample_source)
    .arg(&fpu_source)
    .arg(&smp_scale_source)
    .arg(&conformance_source)
    .arg(&conformance_fs_source)
    .arg(&conformance_proc_source)
    .arg(&conformance_mem_source)
    .arg(&conformance_net_source)
    .arg(&conformance_vol_source)
    .arg(format!("-L{}", samples_dir.display()))
    .arg("-lkernel32");
    run_command(&mut cmd, "gcc (sample hello.exe)")?;

    let ntdll_data = std::fs::read(&ntdll)?;
    let kernel32_data = std::fs::read(&kernel32)?;
    let exe_data = std::fs::read(&sample_exe)?;
    let sample_text: &[u8] = b"SHAKILLA_FS_OK\r\n";

    // Build the child process sample.
    let gcc = find_tool("gcc")?;
    let child_source = root.join("userland").join("samples").join("child.c");
    let child_exe = samples_dir.join("child.exe");
    let mut cmd = Command::new(gcc);
    cmd.args([
        "-nostdlib",
        "-nodefaultlibs",
        "-fno-stack-protector",
        "-fno-asynchronous-unwind-tables",
        "-O2",
        "-Wl,--subsystem,console",
        "-Wl,--entry,entry",
        "-Wl,--image-base,0x150000000",
        "-Wl,--dynamicbase",
        "-o",
    ])
    .arg(&child_exe)
    .arg(&child_source)
    .arg(format!("-L{}", samples_dir.display()))
    .arg("-lkernel32");
    run_command(&mut cmd, "gcc (sample child.exe)")?;
    let child_exe_data = std::fs::read(&child_exe)?;

    // Build the network test sample.
    let gcc = find_tool("gcc")?;
    let network_source = root.join("userland").join("samples").join("network_test.c");
    let network_exe = samples_dir.join("network_test.exe");
    let mut cmd = Command::new(gcc);
    cmd.args([
        "-nostdlib",
        "-nodefaultlibs",
        "-fno-stack-protector",
        "-fno-asynchronous-unwind-tables",
        "-O2",
        "-Wl,--subsystem,console",
        "-Wl,--entry,entry",
        "-Wl,--image-base,0x160000000",
        "-Wl,--dynamicbase",
        "-o",
    ])
    .arg(&network_exe)
    .arg(&network_source)
    .arg(format!("-L{}", samples_dir.display()))
    .arg("-lkernel32");
    run_command(&mut cmd, "gcc (sample network_test.exe)")?;
    let network_exe_data = std::fs::read(&network_exe)?;

    // Build the TLS callback fixture (TASK-04 phase 3, closes K4): a
    // hand-built PE with a TLS directory that no toolchain in this repo can
    // emit. The generator self-validates the bytes with shakilla-pe.
    let tls_fixture = crate::tls_fixture::build().context("TLS fixture build failed")?;
    std::fs::write(samples_dir.join("tls_fixture.exe"), &tls_fixture)
        .context("failed to write the tls_fixture.exe inspection artifact")?;

    let entries: [(&str, &[u8]); 7] = [
        ("System32/ntdll.dll", &ntdll_data),
        ("System32/kernel32.dll", &kernel32_data),
        ("Apps/hello.exe", &exe_data),
        ("Apps/child.exe", &child_exe_data),
        ("Apps/network_test.exe", &network_exe_data),
        (crate::tls_fixture::FIXTURE_PATH, &tls_fixture),
        ("Data/sample.txt", sample_text),
    ];
    let mut archive = Vec::new();
    archive.extend_from_slice(ARCHIVE_MAGIC);
    archive.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    for (name, data) in entries {
        if name.is_empty() || name.len() > 256 {
            bail!("invalid initramfs entry name length: {name}");
        }
        archive.extend_from_slice(&(name.len() as u16).to_le_bytes());
        archive.extend_from_slice(name.as_bytes());
        archive.extend_from_slice(&(data.len() as u32).to_le_bytes());
        archive.extend_from_slice(data);
    }
    let archive_path = root.join("target").join("initramfs.img");
    std::fs::write(&archive_path, &archive)
        .with_context(|| format!("failed to write {}", archive_path.display()))?;
    println!(
        "[xtask] initramfs: {} files, {} bytes ({})",
        entries.len(),
        archive.len(),
        archive_path.display()
    );
    Ok(())
}

fn build_kernel(release: bool) -> Result<PathBuf> {
    let root = workspace_root();
    let mut cmd = Command::new(cargo());
    cmd.current_dir(&root)
        .args([
            "build",
            "-p",
            "shakilla-kernel",
            "--target",
            "x86_64-unknown-none",
            "--target-dir",
        ])
        .arg(root.join("target"));
    if release {
        cmd.arg("--release");
    }
    run_command(&mut cmd, "kernel build")?;
    let elf = target_dir(release).join("shakilla-kernel");
    if !elf.exists() {
        bail!("kernel ELF not found at {}", elf.display());
    }
    Ok(elf)
}

pub fn build_images(release: bool, firmware: &str) -> Result<PathBuf> {
    let kernel = build_kernel(release)?;
    let dir = image_dir(release);
    match firmware {
        "bios" => {
            let path = dir.join("shakilla-bios.img");
            bootloader::BiosBoot::new(&kernel)
                .create_disk_image(&path)
                .context("BIOS disk image creation failed")?;
            Ok(path)
        }
        "uefi" => {
            let path = dir.join("shakilla-uefi.img");
            bootloader::UefiBoot::new(&kernel)
                .create_disk_image(&path)
                .context("UEFI disk image creation failed")?;
            Ok(path)
        }
        other => bail!("unknown firmware {other:?}, expected bios or uefi"),
    }
}

pub fn run_timeout() -> u64 {
    std::env::var("SHAKILLA_QEMU_TIMEOUT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(30)
}
