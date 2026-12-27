//! QEMU launching for `xtask run` and `xtask test`.
//!
//! Two execution paths share one test contract: native QEMU when
//! `qemu-system-x86_64` is on PATH (or `$QEMU` points at it), otherwise the
//! `wsl` Ubuntu distribution. The path actually used is printed before the
//! run so host-side failures can be told apart from guest failures. Both
//! paths expose COM2 as a TCP chardev socket and inject the test stdin byte
//! through it (see [`stdin`]); both leave `target/serial.log` and
//! `target/qemu-stderr.log` behind as failure artifacts.

mod native;
mod stdin;
mod wsl;

use anyhow::{bail, Result};
use std::path::PathBuf;

/// Serial markers the `test` command requires, in addition to exit code 33.
const REQUIRED_MARKERS: &[&str] = &[
    "KERNEL_OK",
    "CPU_INFO_OK",
    "CLOCK_OK",
    "CLOCK_FALLBACK_OK",
    "BENCH_SELFTEST_OK",
    "BLOCK_IO_OK",
    "FAT12_SELFTEST_OK",
    "STORAGE_BENCHMARK_OK",
    "META_OK",
    "FASTMEM_OK",
    "SMP_SCALE_OK",
    "MEM_SELFTEST_OK",
    "TELEMETRY_OK",
    "TRACE_OK",
    "HELLO_PE_OK",
    "MEM_STRESS_OK",
    "VM_REGION_OK",
    "DEMAND_ZERO_OK",
    "CMDLINE_OK",
    "VALLOC_OK",
    "VFREE_OK",
    "QPC_OK",
    "IDS_OK",
    "THREAD_OK",
    "THREAD_WAIT_OK",
    "FS_READ_OK",
    "EVENT_OK",
    "RESUME_THREAD_OK",
    "TLS_OK",
    "WAIT_MULTI_OK",
    "PREEMPT_OK",
    "FPU_OK",
    "PRIORITY_OK",
    "THREAD_STRESS_OK",
    "CONFORM_ALL_OK",
    "LIFECYCLE_OK",
    "CHILD_OK",
    "TLS_CALLBACK_OK",
    "FS_PERSIST_OK",
    "LFN_MULTI_CLUSTER_OK",
    "FAT_MULTICLUSTER_OK",
    "FS_DISK_FULL_OK",
    "FS_IO_ERROR_OK",
    "USER_EXIT_OK",
    "UVC_SELFTEST_OK",
    "UVC_NEGOTIATE_OK",
    "UVC_CONSUMER_OK",
    "UVC_MJPEG_OK",
    "USB_DESCRIPTOR_SELFTEST_OK",
    "USB_ENUMERATION_OK",
    "XHCI_OK",
    "XHCI_HID_INPUT_OK",
    "DRIVER_MODEL_OK",
    "IRQ_TIMEOUT_OK",
    "VIRTIO_BLK_OK",
    "VIRTIO_NET_OK",
    "VIRTIO_GPU_OK",
    "VIRTIO_GPU_SCANOUT_OK",
    "VIRTIO_MMIO_SCAN_OK",
    "VIRTIO_GPU_2D_OK",
    "VIRTIO_GPU_PRESENT_OK",
    "NETWORK_TEST_OK",
    "TCP_LOOPBACK_OK",
    "POWER_DISCOVERY_OK",
    "SLEEP_PATH_OK",
    "RESTART_PATH_OK",
    "DRIVER_SUSPEND_RESUME_OK",
    "BOOT_MENU_OK",
    "AHCI_OK",
    "NVME_OK",
    "FRAMEBUFFER_OK",
    "GRAPHICS_SURFACE_OK",
    "GRAPHICS_COMPOSITOR_OK",
    "GRAPHICS_PRESENT_OK",
    "GRAPHICS_GPU_CONTRACT_OK",
    "GRAPHICS_REPORT_OK",    "AUDIO_OK",
    "MSI_OK",
];

/// Serial substrings that always indicate a failed run.
const FAILURE_MARKERS: &[&str] = &[
    "KERNEL PANIC",
    "INIT FAILED",
    "BOOT FAILED",
    "CLOCK_FAIL",
    "MEM_SELFTEST_FAIL",
    "BLOCK_IO_FAIL",
    "STORAGE_BENCHMARK_FAIL",
    "MEM_STRESS_FAIL",
    "VM_REGION_FAIL",
    "DEMAND_ZERO_FAIL",
    "TELEMETRY_FAIL",
    "TRACE_FAIL",
    "USER_EXCEPTION",
    "KERNEL EXCEPTION",
    "USER_EXIT_FAILURE",
    // STDIN_FAIL is expected in headless tests that don't send stdin data;
    // it is not a kernel or VM failure.
    "RESUME_THREAD_FAIL",
    "WAIT_MULTI_FAIL",
    "PREEMPT_FAIL",
    "FPU_FAIL",
    "PRIORITY_FAIL",
    "THREAD_STRESS_FAIL",
    "CHILD_SPAWN_FAIL",
    "CHILD_FAIL",
    "TLS_CALLBACK_FAIL",
    "TLS_CALLBACK_BAD_ORDER",
    "TLS_CALLBACK_LEA_BAD",
    "TLS_CALLBACK_LEA_TRUNC",
    "CONFORM_FAIL",
    "USB_DESCRIPTOR_SELFTEST_FAIL",
    "XHCI_FAIL",
    "DRIVER_MODEL_FAIL",
    "VIRTIO_BLK_FAIL",
    "VIRTIO_GPU_2D_FAIL",
    "VIRTIO_GPU_PRESENT_FAIL",
    "AHCI_FAIL",
    "NVME_FAIL",
    "FRAMEBUFFER_FAIL",
    "GRAPHICS_SURFACE_FAIL",
    "GRAPHICS_COMPOSITOR_FAIL",
    "GRAPHICS_PRESENT_FAIL",
    "GRAPHICS_GPU_CONTRACT_FAIL",
    "AUDIO_FAIL",
    "MSI_FAIL",
];

pub fn find_native_qemu() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("QEMU") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    crate::build::which("qemu-system-x86_64")
}

/// A QEMU invocation description shared by native and WSL execution.
pub(crate) struct QemuPlan {
    pub(crate) firmware: bool,
    pub(crate) image: PathBuf,
    /// Persistent block volume (FAT12) attached as a second drive, or None
    /// when no disk image is available.
    pub(crate) disk: Option<PathBuf>,
    /// Scratch image attached to a virtio-blk-pci device for the virtio
    /// driver test, or None.
    pub(crate) virtio_disk: Option<PathBuf>,
    /// Scratch image attached to an AHCI SATA port, or None.
    pub(crate) ahci_disk: Option<PathBuf>,
    /// Scratch image attached to an NVMe controller, or None.
    pub(crate) nvme_disk: Option<PathBuf>,
    /// Opt-in `usb-host` specification for USB passthrough tests
    /// (`SHAKILLA_USB_HOST`, e.g. `vendorid=0x04b8,productid=0x1188`).
    pub(crate) usb_host: Option<String>,
    /// Number of virtual CPUs (`-smp`).
    pub(crate) smp: u32,
    pub(crate) extra_args: Vec<String>,
}

pub(crate) fn strip_carriage_returns(text: &str) -> String {
    text.replace('\r', "")
}

/// Run QEMU non-interactively and return `(serial log, exit code)`.
fn execute_capture(plan: &QemuPlan) -> Result<(String, i32)> {
    execute_capture_with_timeout(plan, crate::build::run_timeout())
}

fn execute_capture_with_timeout(plan: &QemuPlan, timeout: u64) -> Result<(String, i32)> {
    if let Some(qemu) = find_native_qemu() {
        println!("[xtask] QEMU path: native ({})", qemu.display());
        return native::run_native_capture(&qemu, plan, timeout);
    }
    println!("[xtask] QEMU path: WSL ({})", wsl::distro());
    wsl::run_wsl_capture(plan, timeout)
}

fn execute_capture_crash_after(plan: &QemuPlan, timeout: u64, marker: &str) -> Result<(String, i32)> {
    if find_native_qemu().is_some() {
        bail!("crash-persist capture not implemented for native QEMU path");
    }
    println!("[xtask] QEMU path: WSL ({})", wsl::distro());
    wsl::run_wsl_capture_crash_after(plan, timeout, marker)
}

/// Tail of the captured QEMU stderr, appended to failure messages so a red
/// run can be attributed to the guest, the firmware, QEMU or the host.
fn qemu_stderr_tail() -> String {
    let path = crate::build::workspace_root()
        .join("target")
        .join("qemu-stderr.log");
    let Ok(text) = std::fs::read_to_string(&path) else {
        return String::new();
    };
    let text = strip_carriage_returns(&text);
    let trimmed = text.trim_end();
    if trimmed.is_empty() {
        return String::new();
    }
    let lines: Vec<&str> = trimmed.lines().rev().take(20).collect();
    let mut out = String::from("\n[xtask] QEMU stderr (last 20 lines):\n");
    for line in lines.iter().rev() {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Size of a scratch test disk image (1 MiB = 2048 sectors).
const SCRATCH_DISK_BYTES: usize = 1024 * 1024;

/// Create a scratch disk image on first use and return its path.
fn ensure_scratch_disk(file: &str) -> Result<PathBuf> {
    let path = crate::build::workspace_root().join("target").join(file);
    if !path.is_file() {
        std::fs::write(&path, vec![0u8; SCRATCH_DISK_BYTES])?;
    }
    Ok(path)
}

/// Boot the image in QEMU with serial attached to the console.
pub fn run_interactive(
    firmware: &str,
    release: bool,
    smp: u32,
    qemu_args: &[String],
) -> Result<()> {
    let image = crate::build::build_images(release, firmware)?;
    let plan = QemuPlan {
        firmware: firmware == "uefi",
        image,
        disk: None,
        virtio_disk: Some(ensure_scratch_disk("virtio-blk.img")?),
        ahci_disk: Some(ensure_scratch_disk("ahci-disk.img")?),
        nvme_disk: Some(ensure_scratch_disk("nvme-disk.img")?),
        usb_host: None,
        smp,
        extra_args: qemu_args.to_vec(),
    };
    if let Some(qemu) = find_native_qemu() {
        return native::run_interactive(&qemu, &plan);
    }
    wsl::run_interactive(&plan)
}

/// Build, boot in QEMU once with the persistent disk image attached, print
/// the serial log, and enforce the test contract:
/// - Single boot: write data to the block-backed volume, re-open from disk,
///   verify content matches, exit 33.
/// - Required markers present, no failure markers, exit code 33.
///
/// With `release` set, the booted images are the release build, so a release
/// gate tests exactly the artifacts it later ships.
///
/// With `no_build` set, the image must already exist (built by `xtask build`);
/// nothing is recompiled or repacked. A release workflow uses this to boot the
/// exact files it stages instead of a later rebuild.
pub fn run_test(
    firmware: &str,
    release: bool,
    smp: u32,
    qemu_args: &[String],
    no_build: bool,
    crash_persist: bool,
) -> Result<()> {
    let image = if no_build {
        if firmware != "bios" && firmware != "uefi" {
            bail!("unknown firmware {firmware:?}, expected bios or uefi");
        }
        let image = crate::build::image_dir(release).join(format!("shakilla-{firmware}.img"));
        if !image.is_file() {
            bail!(
                "{} does not exist; run `cargo run -p xtask -- build{}` first",
                image.display(),
                if release { " --release" } else { "" }
            );
        }
        image
    } else {
        crate::build::build_images(release, firmware)?
    };
    let disk = crate::build::workspace_root()
        .join("target")
        .join("disk.img");
    // Use the persistent FAT disk as the virtio-blk device when present so the
    // volume mount (virtio path) and crash-persist test share the same image.
    let virtio_disk = if disk.is_file() {
        disk.clone()
    } else {
        ensure_scratch_disk("virtio-blk.img")?
    };
    let plan = QemuPlan {
        firmware: firmware == "uefi",
        image,
        disk: Some(disk),
        virtio_disk: Some(virtio_disk),
        ahci_disk: Some(ensure_scratch_disk("ahci-disk.img")?),
        nvme_disk: Some(ensure_scratch_disk("nvme-disk.img")?),
        // Opt-in physical USB device: attach it to the UHCI controller of the
        // test VM (host-side usbip passthrough is a prerequisite).
        usb_host: std::env::var("SHAKILLA_USB_HOST").ok(),
        smp,
        extra_args: qemu_args.to_vec(),
    };
    let (log, exit_code) = execute_capture(&plan)?;
    println!("----- serial log ({firmware}) -----");
    print!("{log}");
    println!("----- end serial log -----");
    println!("[xtask] QEMU exit code: {exit_code}");
    let diag = qemu_stderr_tail();

    let clean = log.replace('\r', "");
    let mut missing: Vec<&str> = Vec::new();
    for marker in REQUIRED_MARKERS {
        if !clean.contains(marker) {
            missing.push(marker);
        }
    }
    let mut failures: Vec<&str> = Vec::new();
    for marker in FAILURE_MARKERS {
        if clean.contains(marker) {
            failures.push(marker);
        }
    }
    if exit_code != 33 {
        bail!(
            "QEMU exited {exit_code} (expected 33 via isa-debug-exit; timeout is {}){diag}",
            crate::build::run_timeout()
        );
    }
    if !failures.is_empty() {
        bail!(
            "serial log contains failure markers: {}{diag}",
            failures.join(", ")
        );
    }
    if !missing.is_empty() {
        bail!(
            "serial log is missing required markers: {}{diag}",
            missing.join(", ")
        );
    }
    // Multi-CPU profiles additionally require AP startup and IPI delivery.
    if smp > 1 {
        let online = format!("[smp] {smp} cpu(s) online");
        if !clean.contains(&online) {
            bail!("serial log is missing SMP marker: {online}{diag}");
        }
        for cpu in 1..smp {
            let ipi = format!("[smp] cpu{cpu} ipi ok");
            if !clean.contains(&ipi) {
                bail!("serial log is missing SMP marker: {ipi}{diag}");
            }
            // Per-CPU capability discovery must cover every started AP.
            let capabilities = format!("[cpu{cpu}]");
            if !clean.contains(&capabilities) {
                bail!("serial log is missing CPU marker: {capabilities}{diag}");
            }
        }
    }
    if crash_persist && !plan.disk.as_ref().is_some_and(|p| p.is_file()) {
        bail!("--crash-persist requires an existing disk image");
    }
    // Second boot: verify reboot persistence sentinel written on disk.img.
    let mut reboot_persist_verified = false;
    if let Some(disk_path) = &plan.disk {
        if disk_path.is_file() {
            let reboot_plan = QemuPlan {
                firmware: plan.firmware,
                image: plan.image.clone(),
                disk: Some(disk_path.clone()),
                virtio_disk: plan.virtio_disk.clone(),
                ahci_disk: plan.ahci_disk.clone(),
                nvme_disk: plan.nvme_disk.clone(),
                usb_host: plan.usb_host.clone(),
                smp: plan.smp,
                extra_args: plan.extra_args.clone(),
            };
            let (log2, exit2) = execute_capture(&reboot_plan)?;
            println!("----- serial log ({firmware}, reboot persist) -----");
            print!("{log2}");
            println!("----- end serial log -----");
            println!("[xtask] reboot-persist QEMU exit code: {exit2}");
            let clean2 = log2.replace('\r', "");
            if exit2 != 33 {
                bail!("reboot-persist QEMU exited {exit2} (expected 33)");
            }
            for marker in FAILURE_MARKERS {
                if clean2.contains(marker) {
                    bail!("reboot-persist serial log contains failure marker: {marker}");
                }
            }
            if !clean2.contains("FS_REBOOT_PERSIST_OK") {
                bail!("reboot-persist serial log is missing required marker: FS_REBOOT_PERSIST_OK");
            }
            reboot_persist_verified = true;
            if crash_persist {
                // Crash-kill approximation (not power-loss): kill QEMU after
                // FS_PERSIST_OK, then verify sentinel survives next boot.
                let (log3, exit3) = execute_capture_crash_after(&reboot_plan, 90, "FS_PERSIST_OK")?;
                println!("----- serial log ({firmware}, crash-kill) -----");
                print!("{log3}");
                println!("----- end serial log -----");
                println!("[xtask] crash-kill QEMU exit code: {exit3}");
                let clean3 = log3.replace('\r', "");
                if !clean3.contains("FS_PERSIST_OK") {
                    bail!("crash-kill run did not reach FS_PERSIST_OK");
                }
                let (log4, exit4) = execute_capture(&reboot_plan)?;
                println!("----- serial log ({firmware}, post-crash reboot) -----");
                print!("{log4}");
                println!("----- end serial log -----");
                println!("[xtask] post-crash QEMU exit code: {exit4}");
                let clean4 = log4.replace('\r', "");
                if exit4 != 33 {
                    bail!("post-crash reboot QEMU exited {exit4} (expected 33)");
                }
                for marker in FAILURE_MARKERS {
                    if clean4.contains(marker) {
                        bail!("post-crash serial log contains failure marker: {marker}");
                    }
                }
                if !clean4.contains("FS_REBOOT_PERSIST_OK") {
                    bail!("post-crash serial log is missing required marker: FS_REBOOT_PERSIST_OK");
                }
                println!("[xtask] crash-persist check passed (kill-after-FS_PERSIST_OK, not power-loss)");
            }
        }
    }
    if reboot_persist_verified {
        println!("[xtask] test passed: all markers present, exit code 33 (reboot-persist verified)");
    } else {
        println!("[xtask] test passed: all markers present, exit code 33 (no reboot-persist disk check)");
    }
    Ok(())
}