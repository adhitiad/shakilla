//! QEMU launching for `xtask run` and `xtask test`.
//!
//! On Windows there is usually no native QEMU, so the runner falls back to the
//! `wsl` Ubuntu distribution (`qemu-system-x86_64` installed inside WSL). Disk
//! images are copied to `/tmp` inside WSL before booting because QEMU's raw
//! block layer fails to read images directly from `/mnt/<drive>`.

use anyhow::{bail, Context, Result};
use std::path::{Path, PathBuf};
use std::io::Write;
use std::net::TcpStream;
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const WSL_DEFAULT_DISTRO: &str = "Ubuntu";
const WSL_QEMU: &str = "qemu-system-x86_64";
const WSL_OVMF_CODE: &str = "/usr/share/OVMF/OVMF_CODE_4M.fd";
const WSL_OVMF_VARS: &str = "/usr/share/OVMF/OVMF_VARS_4M.fd";
const EXIT_MARKER: &str = "__SHAKILLA_EXIT=";
/// COM2 TCP socket endpoint inside WSL, used to feed test keyboard input
/// to the guest serial port (COM2). More reliable than QEMU monitor `sendkey`
/// when running with `-display none`.
const STDIN_SOCK: &str = "127.0.0.1:45458";
/// QEMU monitor port used by `test` to inject keyboard input (native mode).
const MONITOR_PORT: u16 = 44444;
/// Keys sent through the QEMU monitor after boot (native mode).
const TEST_KEYS: &str = "sendkey h\r\n";

/// Serial markers the `test` command requires, in addition to exit code 33.
const REQUIRED_MARKERS: &[&str] = &[
    "KERNEL_OK",
    "HELLO_PE_OK",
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
    "USER_EXIT_OK",
    "UVC_SELFTEST_OK",
    "UVC_NEGOTIATE_OK",
    "UVC_CONSUMER_OK",
    "UVC_MJPEG_OK",
];

/// Serial substrings that always indicate a failed run.
const FAILURE_MARKERS: &[&str] = &[
    "KERNEL PANIC",
    "INIT FAILED",
    "BOOT FAILED",
    "USER_EXCEPTION",
    "KERNEL EXCEPTION",
    "USER_EXIT_FAILURE",
    "STDIN_FAIL",
    "RESUME_THREAD_FAIL",
    "WAIT_MULTI_FAIL",
    "CHILD_SPAWN_FAIL",
];

fn wsl_distro() -> String {
    std::env::var("SHAKILLA_WSL_DISTRO").unwrap_or_else(|_| WSL_DEFAULT_DISTRO.to_string())
}

pub fn find_native_qemu() -> Option<PathBuf> {
    if let Ok(path) = std::env::var("QEMU") {
        let candidate = PathBuf::from(path);
        if candidate.is_file() {
            return Some(candidate);
        }
    }
    super::build::which("qemu-system-x86_64")
}

/// Translate `E:\code\shakilla\...` into `/mnt/e/code/shakilla/...` for WSL.
fn to_wsl_path(path: &Path) -> Result<String> {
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

/// A QEMU invocation description shared by native and WSL execution.
struct QemuPlan {
    firmware: bool,
    image: PathBuf,
    extra_args: Vec<String>,
}

/// Run a bash script file inside WSL. The script is written to `target/` and
/// passed by path so shell metacharacters never cross the Windows/WSL boundary.
fn wsl_script(distro: &str, script_path_wsl: &str) -> Command {
    let mut cmd = Command::new("wsl");
    cmd.args(["-d", distro, "-u", "root", "--", "bash", script_path_wsl]);
    cmd
}

fn write_wsl_script(file_name: &str, script: &str) -> Result<String> {
    let dir = super::build::workspace_root().join("target");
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

fn strip_carriage_returns(text: &str) -> String {
    text.replace('\r', "")
}

/// Connect to the QEMU monitor and inject the test keyboard keys. Retries for
/// up to five seconds while QEMU starts.
fn send_monitor_keys() {
    let deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < deadline {
        if let Ok(mut stream) = TcpStream::connect(("127.0.0.1", MONITOR_PORT)) {
            let _ = stream.write_all(TEST_KEYS.as_bytes());
            let _ = stream.flush();
            return;
        }
        std::thread::sleep(Duration::from_millis(100));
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

/// Run QEMU non-interactively and return `(serial log, exit code)`.
fn execute_capture(plan: &QemuPlan) -> Result<(String, i32)> {
    let timeout = super::build::run_timeout();
    if let Some(qemu) = find_native_qemu() {
        return run_native_capture(&qemu, plan, timeout);
    }
    run_wsl_capture(plan, timeout)
}

fn run_wsl_capture(plan: &QemuPlan, timeout_secs: u64) -> Result<(String, i32)> {
    let distro = wsl_distro();
    let image = to_wsl_path(&plan.image)?;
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
    let firmware_args = wsl_firmware_args(plan.firmware, "/tmp/shakilla-boot.img");
    let send_keys = r#"python3 - <<'PY'
import os, socket, time, sys
# Wait until the guest is blocked in the stdin read before injecting the key.
# The wait must cover slow TCG boots under WSL (observed up to ~25 s), but stay
# below the QEMU timeout that starts after this script returns.
for _ in range(1200):
    try:
        if b"STDIN_READY" in open("/tmp/shakilla-serial.log", "rb").read():
            break
    except OSError:
        pass
    time.sleep(0.05)
else:
    sys.exit(1)
path = ("127.0.0.1", 45458)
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
# Wait briefly for the guest to consume the key. Some QEMU chardev setups
# only hand buffered data over when the socket closes, so the wait is bounded
# and the socket is always closed well before the QEMU test timeout.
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
"#;
    let script = format!(
        "#!/bin/bash\n\
         cp {} /tmp/shakilla-boot.img || {{ echo '{EXIT_MARKER}99'; exit 1; }}\n\
         {prepare}\
         rm -f /tmp/shakilla-serial.log /tmp/shakilla-monitor.sock\n\
         setsid {WSL_QEMU} -machine pc -m 256M -smp 1 -display none \\\n\
         -no-reboot -device isa-debug-exit,iobase=0xf4,iosize=0x04 \\\n\
         -chardev socket,host=127.0.0.1,port=45458,server=on,wait=off,id=charstdin \
         -device piix3-usb-uhci,id=uhci \
         -device usb-kbd,bus=uhci.0 \
         -serial file:/tmp/shakilla-serial.log -serial chardev:charstdin {firmware_args} {extra} \\\n\
         </dev/null >/tmp/shakilla-qemu.err 2>&1 &\n\
         qemu_pid=$!\n\
         sleep 2\n\
         {send_keys}\
         # Wait for QEMU to exit (up to {timeout_secs}s)\n\
         deadline=$(( $(date +%s) + {timeout_secs} ))\n\
         rc=-1\n\
         while [ $(date +%s) -lt $deadline ]; do\n\
             if ! kill -0 $qemu_pid 2>/dev/null; then\n\
                 wait $qemu_pid 2>/dev/null\n\
                 rc=$?\n\
                 break\n\
             fi\n\
             sleep 0.1\n\
         done\n\
         # Never leave a stale QEMU behind: it would keep the chardev port\n\
         # bound and break every following run.\n\
         if kill -0 $qemu_pid 2>/dev/null; then\n\
             kill $qemu_pid 2>/dev/null\n\
             wait $qemu_pid 2>/dev/null\n\
         fi\n\
         cat /tmp/shakilla-serial.log 2>/dev/null\n\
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
    if !output.status.success() {
        bail!(
            "WSL command failed ({}):\n{}\n{}",
            output.status,
            stdout.trim(),
            stderr.trim()
        );
    }
    parse_wsl_result(&stdout, &stderr)
}

fn run_native_capture(
    qemu: &Path,
    plan: &QemuPlan,
    timeout_secs: u64,
) -> Result<(String, i32)> {
    let log_path = super::build::workspace_root().join("target").join("serial.log");
    if log_path.exists() {
        let _ = std::fs::remove_file(&log_path);
    }
    let log_arg = format!("file:{}", log_path.display());
    let mut cmd = Command::new(qemu);
    cmd.args(["-machine", "pc", "-m", "256M", "-smp", "1", "-display", "none", "-no-reboot"])
        .args(["-device", "isa-debug-exit,iobase=0xf4,iosize=0x04"])
        .args(["-device", "piix3-usb-uhci,id=uhci"])
        .args(["-device", "usb-kbd,bus=uhci.0"])
        .args(["-monitor", &format!("telnet:127.0.0.1:{MONITOR_PORT},server,nowait")])
        .args(["-serial", &log_arg]);
    if plan.firmware {
        let ovmf_code = std::env::var("SHAKILLA_OVMF_CODE")
            .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_CODE_4M.fd".into());
        let vars = super::build::workspace_root()
            .join("target")
            .join("ovmf-vars.fd");
        let default_vars = std::env::var("SHAKILLA_OVMF_VARS")
            .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_VARS_4M.fd".into());
        std::fs::copy(&default_vars, &vars)
            .with_context(|| format!("failed to copy OVMF vars from {default_vars}"))?;
        let code_arg = format!("if=pflash,format=raw,readonly=on,file={ovmf_code}");
        let vars_arg = format!("if=pflash,format=raw,file={}", vars.display());
        cmd.args(["-drive", &code_arg, "-drive", &vars_arg]);
    }
    let disk_arg = format!("format=raw,file={}", plan.image.display());
    cmd.args(["-drive", &disk_arg]);
    cmd.args(&plan.extra_args);
    cmd.stdout(Stdio::null()).stderr(Stdio::null());
    let mut child = cmd.spawn().context("failed to spawn native qemu-system-x86_64")?;
    send_monitor_keys();
    let deadline = Instant::now() + Duration::from_secs(timeout_secs);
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

/// Boot the image in QEMU with serial attached to the console.
pub fn run_interactive(firmware: &str, release: bool, qemu_args: &[String]) -> Result<()> {
    let image = super::build::build_images(release, firmware)?;
    let is_uefi = firmware == "uefi";
    if let Some(qemu) = find_native_qemu() {
        let mut cmd = Command::new(qemu);
        cmd.args(["-m", "256M", "-smp", "1", "-serial", "stdio"]);
        if is_uefi {
            let ovmf_code = std::env::var("SHAKILLA_OVMF_CODE")
                .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_CODE_4M.fd".into());
            let vars = super::build::workspace_root()
                .join("target")
                .join("ovmf-vars.fd");
            let default_vars = std::env::var("SHAKILLA_OVMF_VARS")
                .unwrap_or_else(|_| "C:\\Program Files\\qemu\\share\\OVMF_VARS_4M.fd".into());
            std::fs::copy(&default_vars, &vars)
                .with_context(|| format!("failed to copy OVMF vars from {default_vars}"))?;
            let code_arg = format!("if=pflash,format=raw,readonly=on,file={ovmf_code}");
            let vars_arg = format!("if=pflash,format=raw,file={}", vars.display());
            cmd.args(["-drive", &code_arg, "-drive", &vars_arg]);
        }
        let disk_arg = format!("format=raw,file={}", image.display());
        cmd.args(["-drive", &disk_arg]);
        cmd.args(qemu_args);
        let status = cmd.status().context("failed to spawn QEMU")?;
        if !status.success() {
            eprintln!("[xtask] QEMU exited with {status}");
        }
        return Ok(());
    }

    let distro = wsl_distro();
    let image_wsl = to_wsl_path(&image)?;
    let prepare = if is_uefi {
        format!("{}\n", uefi_copy_snippet())
    } else {
        String::new()
    };
    let firmware_args = wsl_firmware_args(is_uefi, "/tmp/shakilla-boot.img");
    let extra = qemu_args
        .iter()
        .map(|arg| shell_quote(arg))
        .collect::<Vec<_>>()
        .join(" ");
    let script = format!(
        "#!/bin/bash\n\
         cp {} /tmp/shakilla-boot.img || exit 1\n\
         {prepare}\
         exec {WSL_QEMU} -m 256M -smp 1 -serial stdio {firmware_args} {extra}\n",
        shell_quote(&image_wsl)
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

/// Build, boot in QEMU, print the serial log, and enforce the test contract:
/// required markers present, no failure markers, and QEMU exit code 33.
pub fn run_test(firmware: &str) -> Result<()> {
    let image = super::build::build_images(false, firmware)?;
    let plan = QemuPlan {
        firmware: firmware == "uefi",
        image,
        extra_args: Vec::new(),
    };
    let (log, exit_code) = execute_capture(&plan)?;
    println!("----- serial log ({firmware}) -----");
    print!("{log}");
    println!("----- end serial log -----");
    println!("[xtask] QEMU exit code: {exit_code}");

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
            "QEMU exited {exit_code} (expected 33 via isa-debug-exit; timeout is {})",
            super::build::run_timeout()
        );
    }
    if !failures.is_empty() {
        bail!("serial log contains failure markers: {}", failures.join(", "));
    }
    if !missing.is_empty() {
        bail!("serial log is missing required markers: {}", missing.join(", "));
    }
    println!("[xtask] test passed: all markers present, exit code 33");
    Ok(())
}


