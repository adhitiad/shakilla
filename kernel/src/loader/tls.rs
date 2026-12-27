//! TLS callback invocation.
//!
//! Before entering a thread's entry point, all TLS callbacks from loaded
//! modules are invoked via a return-address chain on the user stack. For
//! N callbacks the stack at RSP (low to high addresses) holds:
//!
//!   [Callback_2]   <- callback 1 returns here via RET
//!   ...
//!   [Callback_N]   <- callback N-1 returns here
//!   [EntryPoint]   <- callback N returns here
//!
//! RIP starts at Callback_1; with a single callback RSP holds EntryPoint.
//!
//! At callback entry RCX = module base (DllHandle), RDX = reason,
//! R8 = 0 (Reserved). Each callback returns via RET to the next address on
//! the stack. Because `SYSRET` clobbers RCX with the user RIP, the chain is
//! entered through ntdll's `RtlTlsStartThunk`: the kernel passes DllHandle
//! in R10 and the first callback in R9, and the thunk rebuilds the
//! register contract from those SYSRET-surviving registers.

use crate::arch::syscall::SyscallFrame;
use crate::loader::LoadedModule;
use crate::memory::paging::AddressSpace;
use crate::syscalls::user;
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
        // IMAGE_TLS_DIRECTORY64 is 40 bytes (6 × 8-byte qwords plus two
        // 4-byte fields); AddressOfCallBacks lives at offset 24.
        let mut tls_bytes = [0u8; 40];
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
/// Returns the RIP to enter: the original entry point when there are no
/// callbacks, otherwise ntdll's `RtlTlsStartThunk`. On success,
/// `frame.user_rsp` points to the callback chain on the user stack. When
/// there are no callbacks, the frame is left untouched.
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
    // The TLS callback chain is written to a single page of user stack
    // (TLS_CALLBACK_STACK_SIZE = 4096 bytes = 512 entries). Reject callbacks
    // that would overflow it.
    if callbacks.len() > TLS_CALLBACK_STACK_SIZE as usize / 8 {
        return Err("tls: too many callback entries for stack");
    }

    let stack_top = frame.user_rsp & !(TLS_CALLBACK_STACK_SIZE - 1);
    let new_rsp = stack_top - TLS_CALLBACK_STACK_SIZE;

    // Build the return-address chain. RIP starts at the first callback;
    // the stack holds the remaining callbacks in order followed by the
    // entry point, so every callback's RET falls through to the next and
    // the last callback returns to the entry point.
    let mut chain: Vec<u64> = Vec::new();
    for (cb_addr, _) in callbacks.iter().skip(1) {
        chain.push(*cb_addr);
    }
    chain.push(frame.rip); // entry point as the final return address

    let chain_bytes = chain.len().saturating_mul(8);
    user::check_range(space, new_rsp, chain_bytes, true)
        .map_err(|_| "tls: user stack not writable")?;

    // Write chain to user stack.
    for (i, addr) in chain.iter().enumerate() {
        let va = new_rsp + i as u64 * 8;
        space
            .write_u64(va, *addr)
            .map_err(|_| "tls: cannot write chain entry")?;
    }

    // Enter the chain through `RtlTlsStartThunk`: every scheduled thread
    // (including a child's main thread) enters user mode via `SYSRET`,
    // which clobbers RCX with the user RIP. The thunk rebuilds the Windows
    // callback contract (RCX = DllHandle, RDX = reason, R8 = Reserved) from
    // the SYSRET-surviving registers R10/R9; callbacks is in load order and
    // callbacks[0] is called first.
    let thunk = crate::loader::find_export(space, modules, "ntdll.dll", "RtlTlsStartThunk")
        .map_err(|_| "tls: ntdll RtlTlsStartThunk export is missing")?;
    let (first_cb, first_module_base) = callbacks[0];
    frame.rip = thunk;
    frame.user_rsp = new_rsp; // chain head: Callback_2, or EntryPoint alone
    frame.r10 = first_module_base; // DllHandle (survives SYSRET)
    frame.r9 = first_cb; // first callback (survives SYSRET)
    frame.r8 = 0; // Reserved (the thunk zeroes it again)
    frame.rdx = reason as u64;

    Ok(frame.rip)
}
