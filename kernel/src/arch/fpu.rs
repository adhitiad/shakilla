// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! FXSAVE/FXRSTOR helpers for per-thread x87/SSE state.

/// Save the live x87/SSE/MMX state into a 512-byte FXSAVE area.
///
/// # Safety
///
/// `area` must point to 512 writable bytes aligned to 16, and CR0.EM/CR0.TS
/// must be clear (the boot path clears them in `enable_sse`).
#[inline]
pub unsafe fn fxsave(area: *mut u8) {
    // SAFETY: guaranteed by the caller; FXSAVE writes exactly 512 bytes.
    unsafe {
        core::arch::asm!("fxsave [{}]", in(reg) area, options(nostack, preserves_flags));
    }
}

/// Restore x87/SSE/MMX state from a 512-byte FXSAVE area.
///
/// # Safety
///
/// `area` must point to 512 readable bytes aligned to 16 holding a state
/// previously written by FXSAVE (or a valid default), and CR0.EM/CR0.TS must
/// be clear.
#[inline]
pub unsafe fn fxrstor(area: *const u8) {
    // SAFETY: guaranteed by the caller; FXRSTOR reads exactly 512 bytes.
    unsafe {
        core::arch::asm!("fxrstor [{}]", in(reg) area, options(nostack, preserves_flags));
    }
}
