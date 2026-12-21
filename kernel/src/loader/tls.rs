//! TLS callback invocation.
//!
//! Before entering a thread's entry point, all TLS callbacks from loaded
//! modules are invoked via a return-address chain on the user stack:
//!
//! Stack (high to low addresses):
//!   [EntryPoint]   <- last callback returns here via RET
//!   [Callback_N]   <- callback N-1 returns here
//!   ...
//!   [Callback_1]   <- callback 0 returns here
//! RSP -> [Callback_0]   <- RIP starts here
//!
//! RCX = module base (DllHandle), RDX = reason, R8 = 0 (Reserved).
//! Each callback returns via RET to the next address on the stack.

use crate::arch::syscall::SyscallFrame;
use crate::loader::{self, LoadedModule};
use crate::memory::paging::AddressSpace;
use crate::syscalls::user;
use shakilla_abi::*;
use alloc::vec::Vec;

const TLS_CALLBACK_STACK_SIZE: u64 = 0x1000;

/// Read the TLS callback array from all loaded modules.
/// Returns (callback_address, module_base) pairs in load order.
fn collect_tls_callbacks(
    space: &AddressSpace,
    modules: &[LoadedModule],
) -> Result<Vec<(u64, u64)>, &'static str> {
    let mut callbacks: Vec<(u64, u64)> = Vec::new();
    for module in modules {
        let dir = match module.pe.tls_dir() {
            Ok(d) => d,
            Err(_) => continue,
        };
        if dir.virtual_address == 0 || dir.size == 0 {
            continue;
        }
        let tls_va = module.base + dir.virtual_address as u64;
        let mut tls_bytes = [0u8; 48];
        space
            .read_bytes(tls_va, &mut tls_bytes)
            .map_err(|_| "tls: cannot read TLS directory")?;
        let address_of_callbacks = u64::from_le_bytes([
            tls_bytes[24], tls_bytes[25], tls_bytes[26], tls_bytes[27],
            tls_bytes[28], tls_bytes[29], tls_bytes[30], tls_bytes[31],
        ]);
        if address_of_callbacks == 0 {
            continue;
        }
        let callbacks_va = module.base + address_of_callbacks;
        let mut offset = 0u64;
        loop {
            let entry = space
                .read_u64(callbacks_va + offset)
                .map_err(|_| "tls: cannot read callback entry")?;
            if entry == 0 {
                break;
            }
            callbacks.push((module.base + entry, module.base));
            offset += 8;
            if offset > 4096 {
                return Err("tls: too many callback entries");
            }
        }
    }
    Ok(callbacks)
}

/// Set up `frame` to call TLS callbacks before the entry point.
///
/// Returns the original entry-point RIP (unchanged). On success, `frame.rip`
/// is set to the first callback and `frame.user_rsp` points to the callback
/// chain on the user stack. When there are no callbacks, the frame is left
/// untouched and the original entry RIP is returned.
pub fn setup_tls_callbacks(
    space: &AddressSpace,
    frame: &mut SyscallFrame,
    modules: &[LoadedModule],
    reason: u32,
) -> Result<u64, &'static str> {
    let callbacks = collect_tls_callbacks(space, modules)?;
    if callbacks.is_empty() {
        return Ok(frame.rip);
    }

    let stack_top = frame.user_rsp & !(TLS_CALLBACK_STACK_SIZE - 1);
    let new_rsp = stack_top - TLS_CALLBACK_STACK_SIZE;

    user::check_range(space, new_rsp, TLS_CALLBACK_STACK_SIZE as usize, true)
        .map_err(|_| "tls: user stack not writable")?;

    // Build return-address chain:
    // [EntryPoint, Callback_N, ..., Callback_1]
    // RSP will point to Callback_1; RIP = Callback_0.
    let mut chain: Vec<u64> = Vec::new();
    chain.push(frame.rip); // entry point as final return address
    for (cb_addr, _) in callbacks.iter().rev() {
        chain.push(*cb_addr);
    }

    // Write chain to user stack.
    for (i, addr) in chain.iter().enumerate() {
        let va = new_rsp + i as u64 * 8;
        space
            .write_u64(va, *addr)
            .map_err(|_| "tls: cannot write chain entry")?;
    }

    // Set up frame to call the first callback.
    // callbacks is in load order; callbacks[0] is called first.
    let (first_cb, first_module_base) = callbacks[0];
    frame.rip = first_cb;
    frame.user_rsp = new_rsp; // points to Callback_1 (or EntryPoint if only one)
    frame.r8 = 0; // Reserved
    frame.rdx = reason as u64;
    frame.rcx = first_module_base; // DllHandle

    Ok(frame.rip)
}
