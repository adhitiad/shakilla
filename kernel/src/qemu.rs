//! QEMU `isa-debug-exit` device (port 0xF4) used to end automated runs.
//!
//! QEMU computes the host exit code as `(value << 1) | 1`, so writing 0x10
//! yields exit code 33 (success) and 0x11 yields 35 (failure).

use crate::arch::outl;

pub const QEMU_EXIT_SUCCESS: u32 = 0x10;
pub const QEMU_EXIT_FAILURE: u32 = 0x11;

/// Terminate QEMU with the given isa-debug-exit reason.
pub fn exit_qemu(code: u32) -> ! {
    unsafe {
        outl(0xF4, code);
    }
    // If the debug-exit device is absent (bare metal), stop the CPU.
    loop {
        crate::arch::hlt();
    }
}
