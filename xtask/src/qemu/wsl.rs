//! WSL QEMU execution path (fallback for hosts without native QEMU).
//!
//! Disk images are copied to `/tmp` inside WSL before booting because QEMU's
//! raw block layer fails to read images directly from `/mnt/<drive>`. The
//! guest command line mirrors the native path: COM1 serial to a log file,
//! COM2 as the test-input chardev socket (see [`super::stdin`]).

use anyhow::{bail, Context, Result};
use std::path::Path;
use std::process::Command;

use super::stdin::{self, STDIN_SOCK_HOST};
use super::{strip_carriage_returns, QemuPlan};
use crate::build;

const WSL_DEFAULT_DISTRO: &str = "Ubuntu";
const WSL_QEMU: &str = "qemu-system-x86_64";
const WSL_OVMF_CODE: &str = "/usr/share/OVMF/OVMF_CODE_4M.fd";
const WSL_OVMF_VARS: &str = "/usr/share/OVMF/OVMF_VARS_4M.fd";
const EXIT_MARKER: &str = "__SHAKILLA_EXIT=";

pub(crate) fn distro() -> String {
    std::env::var("SHAKILLA_WSL_DISTRO").unwrap_or_else(|_| WSL_DEFAULT_DISTRO.to_string())
}

/// Translate `E:\code\shakilla\...` into `/mnt/e/code/shakilla/...` for WSL.
pub(crate) fn to_wsl_path(path: &Path) -> Result<String> {
    let text = path.to_string_lossy().replace('\\', "/");
    let bytes = text.as_bytes();
    if bytes.len() >= 3 && bytes[0].is_ascii_alphabetic() && bytes[1] == b':' && bytes[2] == b'/' {
        let drive = (bytes[0] as char).to_ascii_lowercase();
        return Ok(format!("/mnt/{drive}{}", &text[2..]));
    }
    if text.starts_with('/') {
        return Ok(text);
    }
    bail!("cannot translate path to WSL form: {}", path.display())
}

/// Run a bash script file inside WSL. The script is written to `target/` and
/// passed by path so shell metacharacters never cross the Windows/WSL boundary.
fn wsl_script(distro: &str, script_path_wsl: &str) -> Command {
    let mut cmd = Command::new("wsl");
    cmd.args(["-d", distro, "-u", "root", "--", "bash", script_path_wsl]);
    cmd
}

fn write_wsl_script(file_name: &str, script: &str) -> Result<String> {
    let dir = build::workspace_root().join("target");
    std::fs::create_dir_all(&dir)?;
    let path = dir.join(file_name);
    std::fs::write(&path, script.as_bytes())
        .with_context(|| format!("failed to write {}", path.display()))?;
    to_wsl_path(&path)
}

fn shell_quote(arg: &str) -> String {
    format!("'{}'", arg.replace('\'', "'\\''"))
}

fn uefi_copy_snippet() -> String {
    format!("cp {WSL_OVMF_VARS} /tmp/shakilla-ovmf-vars.fd")
}

fn wsl_firmware_args(firmware: bool, image_in_wsl: &str) -> String {
    let disk = format!("-drive format=raw,file={image_in_wsl}");
    if firmware {
        format!(
            "-drive if=pflash,format=raw,readonly=on,file={WSL_OVMF_CODE} \
             -drive if=pflash,format=raw,file=/tmp/shakilla-ovmf-vars.fd {disk}"
        )
    } else {
        disk
    }
}

fn parse_wsl_result(stdout: &str, stderr: &str) -> Result<(String, i32)> {
    let clean = strip_carriage_returns(stdout);
    let mut log = String::new();
    let mut exit_code = None;
    for line in clean.lines() {
        if let Some(value) = line.strip_prefix(EXIT_MARKER) {
            exit_code = value.trim().parse::<i32>().ok();
            continue;
        }
        log.push_str(line);
        log.push('\n');
    }
    if let Some(code) = exit_code {
        return Ok((log, code));
    }
    if clean.trim().is_empty() && !stderr.trim().is_empty() {
        bail!("WSL/QEMU produced no output:\n{}", stderr.trim());
    }
    let _ = stderr;
    Ok((log, -1))
}

/// Remove stale run artifacts so a failed WSL invocation can never be
/// diagnosed against the previous run's logs.
fn reset_artifacts() {
    let target_dir = build::workspace_root().join("target");
    for name in ["serial.log", "qemu-stderr.log"] {
        let path = target_dir.join(name);
        if path.exists() {
            let _ = std::fs::remove_file(path);
        }
    }
}

pub(crate) fn run_wsl_capture_crash_after(
    plan: &QemuPlan,
    timeout_secs: u64,
    marker: &str,
) -> Result<(String, i32)> {
    run_wsl_capture_impl(plan, timeout_secs, Some(marker))
}

pub(crate) fn run_wsl_capture(plan: &QemuPlan, timeout_secs: u64) -> Result<(String, i32)> {
    run_wsl_capture_impl(plan, timeout_secs, None)
}

fn run_wsl_capture_impl(plan: &QemuPlan, timeout_secs: u64, crash_after: Option<&str>) -> Result<(String, i32)> {
    reset_artifacts();
    let distro = distro();
    let image = to_wsl_path(&plan.image)?;
    // Mirror the native path: a missing disk image means the run continues
    // without persistent storage instead of failing the whole test.
    let virtio_same_disk = plan.virtio_disk.as_ref() == plan.disk.as_ref();
    let disk = if virtio_same_disk {
        None
    } else {
        plan.disk
            .as_ref()
            .filter(|d| d.is_file())
            .map(|d| to_wsl_path(d))
            .transpose()?
    };
    let extra = plan
        .extra_args
        .iter()
        .map(|arg| shell_quote(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let prepare = if plan.firmware {
        format!("{}\n", uefi_copy_snippet())
    } else {
        String::new()
    };
    let disk_prepare = match &disk {
        Some(d) => format!("cp {} /tmp/shakilla-disk.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n", shell_quote(d)),
        None => String::new(),
    };
    let disk_drive = match &disk {
        Some(_) => {
            " -drive format=raw,file=/tmp/shakilla-disk.img,cache=writethrough".to_string()
        }
        None => String::new(),
    };
    let virtio = plan
        .virtio_disk
        .as_ref()
        .filter(|d| d.is_file())
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let virtio_prepare = match &virtio {
        Some(d) => format!("cp {} /tmp/shakilla-virtio.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n", shell_quote(d)),
        None => String::new(),
    };
    let virtio_drive = match &virtio {
        Some(_) => " -drive if=none,id=vblk,format=raw,file=/tmp/shakilla-virtio.img,cache=writethrough -device virtio-blk-pci,drive=vblk".to_string(),
        None => String::new(),
    };
    let ahci = plan
        .ahci_disk
        .as_ref()
        .filter(|d| d.is_file())
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let ahci_prepare = match &ahci {
        Some(d) => format!("cp {} /tmp/shakilla-ahci.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n", shell_quote(d)),
        None => String::new(),
    };
    let ahci_drive = match &ahci {
        Some(_) => " -device ich9-ahci,id=ahci -drive if=none,id=sata0,format=raw,file=/tmp/shakilla-ahci.img,cache=writethrough -device ide-hd,bus=ahci.0,drive=sata0".to_string(),
        None => String::new(),
    };
    let nvme = plan
        .nvme_disk
        .as_ref()
        .filter(|d| d.is_file())
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let nvme_prepare = match &nvme {
        Some(d) => format!("cp {} /tmp/shakilla-nvme.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n", shell_quote(d)),
        None => String::new(),
    };
    let nvme_drive = match &nvme {
        Some(_) => " -drive if=none,id=nvme0,format=raw,file=/tmp/shakilla-nvme.img,cache=writethrough -device nvme,drive=nvme0,serial=shakilla".to_string(),
        None => String::new(),
    };
    // Opt-in physical USB device, shell-quoted because the specification
    // comes from the environment.
    let usb_host = match &plan.usb_host {
        Some(specification) => format!(
            " -device {}",
            shell_quote(&format!("usb-host,bus=uhci.0,{specification}"))
        ),
        None => String::new(),
    };
    let firmware_args = wsl_firmware_args(plan.firmware, "/tmp/shakilla-boot.img");
    let stdin_port = stdin::stdin_port();
    let stdin_chardev = stdin::chardev_arg(stdin_port);
    let monitor_port = stdin::monitor_port();
    let monitor_arg = stdin::monitor_arg(monitor_port);
    let send_keys = format!(
        r#"python3 - <<'PY'
import os, socket, time, sys
for _ in range(1200):
    try:
        if b"STDIN_READY" in open("/tmp/shakilla-serial.log", "rb").read():
            break
    except OSError:
        pass
    time.sleep(0.05)
else:
    sys.exit(1)
# Inject a real key event through the QEMU monitor and wait for the guest to
# report xHCI HID completion before sending the COM2 stdin byte.
mon = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
for _ in range(50):
    try:
        mon.connect(("{STDIN_SOCK_HOST}", {monitor_port}))
        break
    except OSError:
        time.sleep(0.1)
else:
    sys.exit(1)
mon.settimeout(0.3)
try:
    mon.recv(4096)
except OSError:
    pass
mon.sendall(b"sendkey h\n")
for _ in range(100):
    try:
        if b"XHCI_HID_INPUT_OK" in open("/tmp/shakilla-serial.log", "rb").read():
            break
    except OSError:
        pass
    time.sleep(0.05)
mon.close()
path = ("{STDIN_SOCK_HOST}", {stdin_port})
sock = socket.socket(socket.AF_INET, socket.SOCK_STREAM)
for _ in range(100):
    try:
        sock.connect(path)
        break
    except OSError:
        time.sleep(0.1)
else:
    sys.exit(1)
sock.sendall(b"h\n")
for _ in range(100):
    try:
        if b"STDIN_OK" in open("/tmp/shakilla-serial.log", "rb").read():
            break
    except OSError:
        pass
    time.sleep(0.05)
time.sleep(0.2)
sock.close()
PY
"#
    );
    let host_disk_wsl = if virtio_same_disk {
        match plan.disk.as_ref().filter(|d| d.is_file()) {
            Some(d) => shell_quote(&to_wsl_path(d)?),
            None => String::new(),
        }
    } else {
        disk.as_ref().map(|d| shell_quote(d)).unwrap_or_default()
    };
    // Give QEMU time to release the disk file and WSL time to flush the page
    // cache before the image is copied back to the host. Skipped when no disk
    // was attached, so a fresh checkout never gains a stray image.
    let smp = plan.smp;
    let disk_copy_back = if host_disk_wsl.is_empty() {
        String::new()
    } else {
        let src = if virtio_same_disk { "/tmp/shakilla-virtio.img" } else { "/tmp/shakilla-disk.img" };
        format!(
            "sleep 2\n\
             sync; sync\n\
             cp {src} {host_disk_wsl}\n"
        )
    };
    let crash_check = match crash_after {
        Some(marker) => format!(
            "if grep -Fq -- {} /tmp/shakilla-serial.log 2>/dev/null; then\n             kill -9 $qemu_pid 2>/dev/null\n             wait $qemu_pid 2>/dev/null\n             rc=99\n             break\n         fi\n             ",
            shell_quote(marker)
        ),
        None => String::new(),
    };
    let script = format!(
        "#!/bin/bash\n\
         cp {} /tmp/shakilla-boot.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n\
         {disk_prepare}\
         {virtio_prepare}\
         {ahci_prepare}\
         {nvme_prepare}\
         {prepare}\
         rm -f /tmp/shakilla-serial.log\n\
         setsid {WSL_QEMU} -machine pc -m 256M -smp {smp} -display none \\\n\
         -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 \\\n\
         -monitor {monitor_arg} \\\n\
         -chardev {stdin_chardev} \\\n\
         -device piix3-usb-uhci,id=uhci \\\n\
         -device usb-kbd,bus=uhci.0 \\\n\
         -device qemu-xhci,id=xhci \\\n\
         -device usb-kbd,bus=xhci.0 \\\n\
         {usb_host} \\\n\
         -serial file:/tmp/shakilla-serial.log -serial chardev:charstdin {firmware_args}{disk_drive}{virtio_drive}{ahci_drive}{nvme_drive} \\\n\
         -device AC97,audiodev=snd0 -audiodev wav,id=snd0,path=/tmp/shakilla-audio.wav \\\n\
         -device virtio-net-pci \\\n\
         -device edu {extra} \\\n\
         </dev/null >/tmp/shakilla-qemu.err 2>&1 &\n\
         qemu_pid=$!\n\
         {send_keys}\
         deadline=$(( $(date +%s) + {timeout_secs} ))\n\
         rc=-1\n\
         while [ $(date +%s) -lt $deadline ]; do\n\
             {crash_check}if ! kill -0 $qemu_pid 2>/dev/null; then\n\
                 wait $qemu_pid 2>/dev/null\n\
                 rc=$?\n\
                 break\n\
             fi\n\
             sleep 0.1\n\
         done\n\
         if kill -0 $qemu_pid 2>/dev/null; then\n\
             kill $qemu_pid 2>/dev/null\n\
             wait $qemu_pid 2>/dev/null\n\
          fi\n\
          cat /tmp/shakilla-serial.log 2>/dev/null\n\
          if [ -s /tmp/shakilla-qemu.err ]; then cat /tmp/shakilla-qemu.err >&2; fi\n\
          {disk_copy_back}\
          echo\n\
          echo '{EXIT_MARKER}'$rc\n",
        shell_quote(&image)
    );
    let script_wsl = write_wsl_script("run-qemu-test.sh", &script)?;
    let output = wsl_script(&distro, &script_wsl)
        .output()
        .context("failed to launch QEMU through WSL (is WSL + Ubuntu installed?)")?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let target_dir = build::workspace_root().join("target");
    let _ = std::fs::write(target_dir.join("qemu-stderr.log"), stderr.as_bytes());
    if !output.status.success() {
        bail!(
            "WSL command failed ({}):\n{}\n{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        );
    }
    let (log, code) = parse_wsl_result(&stdout, &stderr)?;
    let _ = std::fs::write(target_dir.join("serial.log"), log.as_bytes());
    Ok((log, code))
}

pub(crate) fn run_interactive(plan: &QemuPlan) -> Result<()> {
    let distro = distro();
    let image_wsl = to_wsl_path(&plan.image)?;
    let disk_wsl = plan
        .disk
        .as_ref()
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let prepare = if plan.firmware {
        format!("{}\n", uefi_copy_snippet())
    } else {
        String::new()
    };
    let disk_prepare = match &disk_wsl {
        Some(d) => format!("cp {} /tmp/shakilla-disk.img || exit 1\n", shell_quote(d)),
        None => String::new(),
    };
    let disk_drive = match &disk_wsl {
        Some(_) => " -drive format=raw,file=/tmp/shakilla-disk.img,cache=writethrough".to_string(),
        None => String::new(),
    };
    let virtio_wsl = plan
        .virtio_disk
        .as_ref()
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let virtio_prepare = match &virtio_wsl {
        Some(d) => format!("cp {} /tmp/shakilla-virtio.img || exit 1\n", shell_quote(d)),
        None => String::new(),
    };
    let virtio_drive = match &virtio_wsl {
        Some(_) => " -drive if=none,id=vblk,format=raw,file=/tmp/shakilla-virtio.img,cache=writethrough -device virtio-blk-pci,drive=vblk".to_string(),
        None => String::new(),
    };
    let ahci_wsl = plan
        .ahci_disk
        .as_ref()
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let ahci_prepare = match &ahci_wsl {
        Some(d) => format!("cp {} /tmp/shakilla-ahci.img || exit 1\n", shell_quote(d)),
        None => String::new(),
    };
    let ahci_drive = match &ahci_wsl {
        Some(_) => " -device ich9-ahci,id=ahci -drive if=none,id=sata0,format=raw,file=/tmp/shakilla-ahci.img,cache=writethrough -device ide-hd,bus=ahci.0,drive=sata0".to_string(),
        None => String::new(),
    };
    let nvme_wsl = plan
        .nvme_disk
        .as_ref()
        .map(|d| to_wsl_path(d))
        .transpose()?;
    let nvme_prepare = match &nvme_wsl {
        Some(d) => format!("cp {} /tmp/shakilla-nvme.img || exit 1\n", shell_quote(d)),
        None => String::new(),
    };
    let nvme_drive = match &nvme_wsl {
        Some(_) => " -drive if=none,id=nvme0,format=raw,file=/tmp/shakilla-nvme.img,cache=writethrough -device nvme,drive=nvme0,serial=shakilla".to_string(),
        None => String::new(),
    };
    let firmware_args = wsl_firmware_args(plan.firmware, "/tmp/shakilla-boot.img");
    let extra = plan
        .extra_args
        .iter()
        .map(|arg| shell_quote(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let stdin_port = stdin::stdin_port();
    let stdin_chardev = stdin::chardev_arg(stdin_port);
    let host_disk_wsl = disk_wsl.as_ref().map(|d| shell_quote(d)).unwrap_or_default();
    let smp = plan.smp;
    let script = format!(
        "#!/bin/bash\n\
         cp {} /tmp/shakilla-boot.img || exit 1\n\
         {disk_prepare}\
         {virtio_prepare}\
         {ahci_prepare}\
         {nvme_prepare}\
         {prepare}\
         exec {WSL_QEMU} -m 256M -smp {smp} -serial stdio \
         -chardev {stdin_chardev} -serial chardev:charstdin {firmware_args}{disk_drive}{virtio_drive}{ahci_drive}{nvme_drive} \
         -device AC97,audiodev=snd0 -audiodev wav,id=snd0,path=/tmp/shakilla-audio.wav \\\n\
         -device virtio-net-pci {extra}\n\
         sleep 2\n\
         sync; sync\n\
         cp /tmp/shakilla-disk.img {} 2>/dev/null\n",
        shell_quote(&image_wsl),
        host_disk_wsl
    );
    let script_wsl = write_wsl_script("run-qemu.sh", &script)?;
    let status = wsl_script(&distro, &script_wsl)
        .status()
        .context("failed to launch QEMU through WSL")?;
    if !status.success() {
        eprintln!("[xtask] QEMU exited with {status}");
    }
    Ok(())
}
