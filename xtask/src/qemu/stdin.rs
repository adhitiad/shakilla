//! Test stdin injection for the automated QEMU boot test.
//!
//! The guest's `NtReadFile` on `HANDLE_STDIN` blocks on COM2 (`0x2F8`). Both
//! QEMU execution paths therefore expose COM2 as a TCP chardev socket and the
//! injector feeds the single test byte through it once the guest announces
//! `STDIN_READY`. The WSL path runs an equivalent Python injector inside its
//! script; this module is the native-path counterpart and the single source
//! of truth for the socket endpoint.

use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// COM2 chardev socket endpoint shared by the native and WSL QEMU command
/// lines. QEMU binds it at startup (`server=on,wait=off`).
pub(crate) const STDIN_SOCK_HOST: &str = "127.0.0.1";
/// Default COM2 chardev socket port. Overridable with `SHAKILLA_STDIN_PORT`
/// so parallel runs or hosts with a port conflict do not collide (TASK-08).
pub(crate) const STDIN_SOCK_PORT_DEFAULT: u16 = 45458;
/// Default QEMU HMP monitor TCP port used to inject `sendkey` events.
/// Overridable with `SHAKILLA_MONITOR_PORT`.
pub(crate) const MONITOR_PORT_DEFAULT: u16 = 45459;

/// Resolve the stdin socket port from the environment, falling back to the
/// default.
pub(crate) fn stdin_port() -> u16 {
    std::env::var("SHAKILLA_STDIN_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(STDIN_SOCK_PORT_DEFAULT)
}

/// Resolve the QEMU monitor port from the environment, falling back to the
/// default.
pub(crate) fn monitor_port() -> u16 {
    std::env::var("SHAKILLA_MONITOR_PORT")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(MONITOR_PORT_DEFAULT)
}

/// QEMU `-monitor` argument exposing the HMP monitor on a TCP socket.
pub(crate) fn monitor_arg(port: u16) -> String {
    format!("tcp:{STDIN_SOCK_HOST}:{port},server=on,wait=off")
}

/// Monitor command that injects one HID key event into the emulated
/// keyboards (both UHCI and xHCI devices receive it).
const TEST_XHCI_KEY_CMD: &[u8] = b"sendkey h\n";

/// The single byte the baseline test injects; `hello.exe` accepts `h` or `H`.
const TEST_STDIN_BYTE: &[u8] = b"h\n";

/// QEMU `-chardev` argument exposing COM2 as the test-input TCP socket.
pub(crate) fn chardev_arg(port: u16) -> String {
    format!(
        "socket,host={STDIN_SOCK_HOST},port={port},server=on,wait=off,id=charstdin"
    )
}

/// Feed the test stdin byte through the COM2 chardev socket.
///
/// Mirrors the WSL injector contract: wait for the guest's `STDIN_READY`
/// marker (the guest is then blocked in the stdin read), connect, send the
/// byte, and wait briefly for the `STDIN_OK` acknowledgement. Every wait is
/// bounded by `deadline`, the same absolute deadline the QEMU exit wait uses,
/// so injection can never extend the run beyond the configured timeout.
/// Failures are reported on stderr but never abort the run: the final marker
/// check in `run_test` produces the authoritative verdict.
pub(crate) fn inject_stdin_byte(log_path: &Path, deadline: Instant) {
    // The guest must reach STDIN_READY with time left for QEMU to exit.
    let ready_deadline = deadline
        .checked_sub(Duration::from_secs(5))
        .unwrap_or_else(Instant::now);
    if !wait_for_marker(log_path, "STDIN_READY", ready_deadline) {
        eprintln!("[xtask] stdin injection: STDIN_READY not observed before the deadline");
        return;
    }
    // Inject a real keyboard event through the QEMU monitor while the guest
    // is blocked in the stdin read loop, and wait for the xHCI-only HID
    // completion marker before releasing the COM2 byte that ends the read.
    inject_xhci_key(log_path, deadline);
    let port = stdin_port();
    let mut stream = None;
    let connect_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < connect_deadline {
        match TcpStream::connect((STDIN_SOCK_HOST, port)) {
            Ok(sock) => {
                stream = Some(sock);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let Some(mut stream) = stream else {
        eprintln!(
            "[xtask] stdin injection: could not connect to {}:{}",
            STDIN_SOCK_HOST, port
        );
        return;
    };
    if let Err(err) = stream.write_all(TEST_STDIN_BYTE).and_then(|()| stream.flush()) {
        eprintln!("[xtask] stdin injection: failed to send the test byte: {err}");
        return;
    }
    // Keep the connection until the guest acknowledges the byte; some chardev
    // setups only hand buffered data over while the socket is open.
    wait_for_marker(log_path, "STDIN_OK", Instant::now() + Duration::from_secs(5));
    drop(stream);
}

/// Send `sendkey h` through the QEMU monitor and wait for the guest's
/// `XHCI_HID_INPUT_OK` marker. Failures are logged, never fatal: the final
/// marker check in `run_test` reports the missing marker.
fn inject_xhci_key(log_path: &Path, deadline: Instant) {
    let port = monitor_port();
    let mut stream = None;
    let connect_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < connect_deadline {
        match TcpStream::connect((STDIN_SOCK_HOST, port)) {
            Ok(sock) => {
                stream = Some(sock);
                break;
            }
            Err(_) => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    let Some(mut stream) = stream else {
        eprintln!(
            "[xtask] xHCI key injection: could not connect to {}:{}",
            STDIN_SOCK_HOST, port
        );
        return;
    };
    // Drain the HMP banner so the command is not written while the monitor
    // is still sending its greeting.
    let _ = stream.set_read_timeout(Some(Duration::from_millis(300)));
    let mut banner = [0u8; 256];
    let _ = stream.read(&mut banner);
    if let Err(err) = stream
        .write_all(TEST_XHCI_KEY_CMD)
        .and_then(|()| stream.flush())
    {
        eprintln!("[xtask] xHCI key injection: failed to send monitor command: {err}");
        return;
    }
    let remaining = deadline.saturating_duration_since(Instant::now());
    let wait_deadline = Instant::now() + remaining.min(Duration::from_secs(5));
    if !wait_for_marker(log_path, "XHCI_HID_INPUT_OK", wait_deadline) {
        eprintln!("[xtask] xHCI key injection: XHCI_HID_INPUT_OK not observed");
    }
}

/// Poll `log_path` until `marker` appears or `deadline` passes. Read errors
/// (for example the log file not created yet) count as "not yet".
fn wait_for_marker(log_path: &Path, marker: &str, deadline: Instant) -> bool {
    while Instant::now() < deadline {
        if let Ok(text) = std::fs::read_to_string(log_path) {
            if text.contains(marker) {
                return true;
            }
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    false
}