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
    "DRIVER_MODEL_OK",
    "IRQ_TIMEOUT_OK",
    "VIRTIO_BLK_OK",
    "VIRTIO_NET_OK",
    "NETWORK_TEST_OK",
    "POWER_DISCOVERY_OK",
    "SLEEP_PATH_OK",
    "RESTART_PATH_OK",
    "DRIVER_SUSPEND_RESUME_OK",
    "BOOT_MENU_OK",
    "AHCI_OK",
    "NVME_OK",
    "FRAMEBUFFER_OK",
    "AUDIO_OK",
    "MSI_OK",
];

/// Serial substrings that always indicate a failed run.
const FAILURE_MARKERS: &[&str] = &[
    "KERNEL PANIC",
    "INIT FAILED",
    "BOOT FAILED",
    "CLOCK_FAIL",
    "MEM_SELFTEST_FAIL",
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
    "AHCI_FAIL",
    "NVME_FAIL",
    "FRAMEBUFFER_FAIL",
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
    let timeout = crate::build::run_timeout();
    if let Some(qemu) = find_native_qemu() {
        println!("[xtask] QEMU path: native ({})", qemu.display());
        return native::run_native_capture(&qemu, plan, timeout);
    }
    println!("[xtask] QEMU path: WSL ({})", wsl::distro());
    wsl::run_wsl_capture(plan, timeout)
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
    let plan = QemuPlan {
        firmware: firmware == "uefi",
        image,
        disk: Some(disk),
        virtio_disk: Some(ensure_scratch_disk("virtio-blk.img")?),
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
    println!("[xtask] test passed: all markers present, exit code 33");
    Ok(())
}