//! Test stdin injection for the automated QEMU boot test.
//!
//! The guest's `NtReadFile` on `HANDLE_STDIN` blocks on COM2 (`0x2F8`). Both
//! QEMU execution paths therefore expose COM2 as a TCP chardev socket and the
//! injector feeds the single test byte through it once the guest announces
//! `STDIN_READY`. The WSL path runs an equivalent Python injector inside its
//! script; this module is the native-path counterpart and the single source
//! of truth for the socket endpoint.

use std::io::Write;
use std::net::TcpStream;
use std::path::Path;
use std::time::{Duration, Instant};

/// COM2 chardev socket endpoint shared by the native and WSL QEMU command
/// lines. QEMU binds it at startup (`server=on,wait=off`).
pub(crate) const STDIN_SOCK_HOST: &str = "127.0.0.1";
pub(crate) const STDIN_SOCK_PORT: u16 = 45458;

/// The single byte the baseline test injects; `hello.exe` accepts `h` or `H`.
const TEST_STDIN_BYTE: &[u8] = b"h\n";

/// QEMU `-chardev` argument exposing COM2 as the test-input TCP socket.
pub(crate) fn chardev_arg() -> String {
    format!(
        "socket,host={STDIN_SOCK_HOST},port={STDIN_SOCK_PORT},server=on,wait=off,id=charstdin"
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
    let mut stream = None;
    let connect_deadline = Instant::now() + Duration::from_secs(5);
    while Instant::now() < connect_deadline {
        match TcpStream::connect((STDIN_SOCK_HOST, STDIN_SOCK_PORT)) {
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
            STDIN_SOCK_HOST, STDIN_SOCK_PORT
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