// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! x87/SSE state handling for user threads.
//!
//! Policy: **eager** save/restore. Every context switch executes FXSAVE on the
//! outgoing thread and FXRSTOR on the incoming one (`sched::save_current` /
//! `sched::load_thread`); a preempted thread's live registers always belong to
//! it. CR0.TS is cleared at boot and never set again, so there is no lazy
//! switching and no #NM ownership protocol to race with.
//!
//! CR0.EM is clear and CR4.OSFXSR/OSXMMEXCPT are set (`arch::enable_sse`), and
//! each thread starts from the architectural default control words
//! (`FxSaveArea::new`: x87 CW `0x037F`, MXCSR `0x1F80`, all exceptions masked).
//!
//! The kernel is built for a soft-float target and must never execute SSE
//! while user FPU state is live: interrupt and syscall entry do not save the
//! registers again, because nothing in the kernel is allowed to clobber them.
//!
//! XSAVE/AVX is deliberately not enabled: CR4.OSXSAVE must stay clear until
//! the per-thread area is an XSAVE area sized for the enabled XCR0 and
//! initialized with proper XSTATE_BV semantics. `arch::cpu` only reports
//! AVX-family features when OSXSAVE and XCR0 already enable them, so no AVX
//! instruction can run against a 512-byte FXSAVE area.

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
