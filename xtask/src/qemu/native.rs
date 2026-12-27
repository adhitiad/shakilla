//! Native QEMU execution path (host `qemu-system-x86_64`).
//!
//! Used when QEMU is available on the host (CI runners, or `$QEMU`/PATH).
//! The command line must mirror the WSL path's test contract: COM1 serial to
//! the log file, COM2 as a TCP chardev socket for the injected stdin byte.
//! Without the COM2 chardev QEMU never creates the COM2 UART and the guest's
//! poll of port `0x2F8` reads a floating bus (`0xFF`), which fails the test
//! with a spurious `STDIN_FAIL`.

use anyhow::{Context, Result};
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use super::stdin;
use super::{strip_carriage_returns, QemuPlan};
use crate::build;

/// pflash drive arguments for UEFI boot. The writable VARS image is copied
/// into `target/` first so OVMF's persistent storage is never modified in
/// place; `SHAKILLA_OVMF_CODE`/`SHAKILLA_OVMF_VARS` override the firmware
/// asset locations (CI sets them to the distro OVMF package paths).
fn uefi_drive_args() -> Result<Vec<String>> {
    let ovmf_code = std::env::var("SHAKILLA_OVMF_CODE")
        .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_CODE_4M.fd".into());
    let vars = build::workspace_root()
        .join("target")
        .join("ovmf-vars.fd");
    let default_vars = std::env::var("SHAKILLA_OVMF_VARS")
        .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_VARS_4M.fd".into());
    std::fs::copy(&default_vars, &vars)
        .with_context(|| format!("failed to copy OVMF vars from {default_vars}"))?;
    Ok(vec![
        "-drive".to_string(),
        format!("if=pflash,format=raw,readonly=on,file={ovmf_code}"),
        "-drive".to_string(),
        format!("if=pflash,format=raw,file={}", vars.display()),
    ])
}

/// Run the capture QEMU command line, inject the stdin byte and wait for
/// QEMU to exit. Returns `(serial log, exit code)`; `-1` means the timeout
/// killed QEMU or the exit status was unavailable.
pub(crate) fn run_native_capture(
    qemu: &Path,
    plan: &QemuPlan,
    timeout_secs: u64,
) -> Result<(String, i32)> {
    let target_dir = build::workspace_root().join("target");
    let log_path = target_dir.join("serial.log");
    let err_path = target_dir.join("qemu-stderr.log");
    for path in [&log_path, &err_path] {
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    }

    let mut cmd = Command::new(qemu);
    cmd.args(["-machine", "pc", "-m", "256M", "-smp", &plan.smp.to_string(), "-display", "none", "-no-reboot"])
        .args(["-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"])
        .args(["-device", "piix3-usb-uhci,id=uhci"])
        .args(["-device", "usb-kbd,bus=uhci.0"])
        // xHCI (USB 3.x) controller with a keyboard on its first port so the
        // xHCI driver has a real device to enumerate (XHCI_OK marker).
        .args(["-device", "qemu-xhci,id=xhci"])
        .args(["-device", "usb-kbd,bus=xhci.0"])
        // QEMU monitor on TCP so the test injector can send real key events
        // (`sendkey h`) to the emulated USB keyboards.
        .args([
            "-monitor",
            &stdin::monitor_arg(stdin::monitor_port()),
        ])
        // COM2 test-input chardev, identical to the WSL path (see stdin.rs).
        .args(["-chardev", &stdin::chardev_arg(stdin::stdin_port())])
        .args(["-serial", &format!("file:{}", log_path.display())])
        .args(["-serial", "chardev:charstdin"]);
    if plan.firmware {
        cmd.args(uefi_drive_args()?);
    }
    cmd.args(["-drive", &format!("format=raw,file={}", plan.image.display())]);
    // Second drive: persistent block volume (FAT12) for the filesystem
    // persistence tests. `cache=writethrough` ensures QEMU flushes writes to
    // the disk image file before exiting, so a second QEMU run sees the data.
    // Only attached when the image exists.
    let virtio_same = plan.virtio_disk.as_ref() == plan.disk.as_ref();
    if let Some(disk) = &plan.disk {
        if disk.is_file() && !virtio_same {
            cmd.args([
                "-drive",
                &format!(
                    "format=raw,file={},cache=writethrough",
                    disk.display()
                ),
            ]);
        }
    }
    // Scratch virtio-blk-pci disk for the virtio driver test.
    if let Some(virtio) = &plan.virtio_disk {
        if virtio.is_file() {
            cmd.args([
                "-drive",
                &format!(
                    "if=none,id=vblk,format=raw,file={},cache=writethrough",
                    virtio.display()
                ),
                "-device",
                "virtio-blk-pci,drive=vblk",
            ]);
        }
    }
    // Scratch SATA disk on an AHCI controller for the AHCI driver test.
    if let Some(ahci) = &plan.ahci_disk {
        if ahci.is_file() {
            cmd.args([
                "-device",
                "ich9-ahci,id=ahci",
                "-drive",
                &format!(
                    "if=none,id=sata0,format=raw,file={},cache=writethrough",
                    ahci.display()
                ),
                "-device",
                "ide-hd,bus=ahci.0,drive=sata0",
            ]);
        }
    }
    // Scratch NVMe namespace for the NVMe driver test.
    if let Some(nvme) = &plan.nvme_disk {
        if nvme.is_file() {
            cmd.args([
                "-drive",
                &format!(
                    "if=none,id=nvme0,format=raw,file={},cache=writethrough",
                    nvme.display()
                ),
                "-device",
                "nvme,drive=nvme0,serial=shakilla",
            ]);
        }
    }
    // Opt-in physical USB device for passthrough enumeration tests.
    if let Some(specification) = &plan.usb_host {
        cmd.args([
            "-device",
            &format!("usb-host,bus=uhci.0,{specification}"),
        ]);
    }
    // AC'97 audio controller feeding a WAV backend so played samples are
    // captured as evidence.
    let audio_path = build::workspace_root().join("target").join("audio.wav");
    cmd.args([
        "-device",
        "AC97,audiodev=snd0",
        "-audiodev",
        &format!("wav,id=snd0,path={}", audio_path.display()),
    ]);
    // virtio-net device for network driver binding and packet I/O tests.
    cmd.args(["-device", "virtio-net-pci"]);
    // virtio-gpu for TASK-15 gpu driver probe (headless).
    cmd.args(["-device", "virtio-gpu-pci"]);
    // QEMU teaching device: the one emulated PCI function that signals MSI.
    cmd.args(["-device", "edu"]);
    cmd.args(&plan.extra_args);
    let err_file = std::fs::File::create(&err_path)
        .with_context(|| format!("failed to create {}", err_path.display()))?;
    cmd.stdout(Stdio::null()).stderr(Stdio::from(err_file));

    let mut child = cmd
        .spawn()
        .context("failed to spawn native qemu-system-x86_64")?;

    // One absolute deadline for injection and exit waiting: the guest must
    // reach STDIN_READY, consume the injected byte and exit within timeout.
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
    stdin::inject_stdin_byte(&log_path, deadline);

    let mut code = -1i32;
    loop {
        if let Some(status) = child.try_wait()? {
            code = status.code().unwrap_or(-1);
            break;
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let log = std::fs::read_to_string(&log_path).unwrap_or_default();
    Ok((strip_carriage_returns(&log), code))
}

/// Boot the image interactively with the serial console on the host terminal.
/// The COM2 chardev is attached so the guest sees the same hardware as in
/// tests, but no stdin byte is injected automatically.
pub(crate) fn run_interactive(qemu: &Path, plan: &QemuPlan) -> Result<()> {
    let mut cmd = Command::new(qemu);
    cmd.args(["-m", "256M", "-smp", &plan.smp.to_string(), "-serial", "stdio"]);
    cmd.args(["-chardev", &stdin::chardev_arg(stdin::stdin_port())])
        .args(["-serial", "chardev:charstdin"]);
    if plan.firmware {
        cmd.args(uefi_drive_args()?);
    }
    cmd.args(["-drive", &format!("format=raw,file={}", plan.image.display())]);
    let virtio_same = plan.virtio_disk.as_ref() == plan.disk.as_ref();
    if let Some(disk) = &plan.disk {
        if disk.is_file() && !virtio_same {
            cmd.args([
                "-drive",
                &format!(
                    "format=raw,file={},cache=writethrough",
                    disk.display()
                ),
            ]);
        }
    }
    if let Some(virtio) = &plan.virtio_disk {
        if virtio.is_file() {
            cmd.args([
                "-drive",
                &format!(
                    "if=none,id=vblk,format=raw,file={},cache=writethrough",
                    virtio.display()
                ),
                "-device",
                "virtio-blk-pci,drive=vblk",
            ]);
        }
    }
    if let Some(ahci) = &plan.ahci_disk {
        if ahci.is_file() {
            cmd.args([
                "-device",
                "ich9-ahci,id=ahci",
                "-drive",
                &format!(
                    "if=none,id=sata0,format=raw,file={},cache=writethrough",
                    ahci.display()
                ),
                "-device",
                "ide-hd,bus=ahci.0,drive=sata0",
            ]);
        }
    }
    if let Some(nvme) = &plan.nvme_disk {
        if nvme.is_file() {
            cmd.args([
                "-drive",
                &format!(
                    "if=none,id=nvme0,format=raw,file={},cache=writethrough",
                    nvme.display()
                ),
                "-device",
                "nvme,drive=nvme0,serial=shakilla",
            ]);
        }
    }
    let audio_path = build::workspace_root().join("target").join("audio.wav");
    cmd.args([
        "-device",
        "AC97,audiodev=snd0",
        "-audiodev",
        &format!("wav,id=snd0,path={}", audio_path.display()),
    ]);
    cmd.args(&plan.extra_args);
    let status = cmd.status().context("failed to spawn QEMU")?;
    if !status.success() {
        eprintln!("[xtask] QEMU exited with {status}");
    }
    Ok(())
}
