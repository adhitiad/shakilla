// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Fast memory fill and copy with runtime dispatch.
//!
//! The frame allocator zeroes every page it hands out, so zeroing 4 KiB is a
//! real hot path. Three implementations share one contract:
//!
//! - scalar reference routines (`zero_scalar`, `copy_scalar`): unaligned
//!   word-sized accesses plus a byte tail;
//! - SSE2 (`movdqu`), selected when the CPU reports SSE2 (the x86-64
//!   baseline);
//! - string instructions (`rep stosb`/`rep movsb`), selected only when SSE2
//!   is unavailable and the CPU reports ERMS.
//!
//! The SSE2 variants save and restore XMM0 before returning: the kernel
//! borrows the running thread's FPU registers and must never leak its own use
//! into user state. They do not touch MXCSR or x87 state.
//!
//! Dispatch is decided once per boot from CPU 0's capability record and
//! cached in an atomic. Concurrent first calls on different CPUs may all
//! compute the same value; the store is idempotent, so no lock is needed.
//! Callers must run after `arch::enable_sse` (CR4.OSFXSR) and keep the scalar
//! path authoritative when a capability is not reported.

mod checks;

pub use checks::{run_benchmark, run_selftest};

use crate::arch::cpu::probe::Feature;
use core::arch::asm;
use core::sync::atomic::{AtomicU8, Ordering};

const UNINIT: u8 = 0;
const SCALAR: u8 = 1;
const REP: u8 = 2;
const SSE2: u8 = 3;

static KIND: AtomicU8 = AtomicU8::new(UNINIT);

fn kind() -> u8 {
    let cached = KIND.load(Ordering::Relaxed);
    if cached != UNINIT {
        return cached;
    }
    // Capabilities may not be published yet during very early boot. Do not
    // cache a decision in that case: it would pin the scalar path for the
    // whole boot even after the CPU reports its features.
    if crate::arch::cpu::info(0).is_none() {
        return SCALAR;
    }
    let erms = crate::arch::cpu::has(0, Feature::Erms);
    let sse2 = crate::arch::cpu::has(0, Feature::Sse2);
    // Preference from the Phase D measurements in QEMU: SSE2 is roughly 2x
    // the scalar reference for 4 KiB zero/copy and beats `rep stosb`/`movsb`
    // both with and without ERMS. ERMS string instructions are therefore
    // only the fallback when SSE2 is unavailable. On real hardware `rep` may
    // win for large transfers, but that cannot be proven in this
    // environment and is not assumed.
    let chosen = if sse2 {
        SSE2
    } else if erms {
        REP
    } else {
        SCALAR
    };
    KIND.store(chosen, Ordering::Relaxed);
    chosen
}

/// Fill `len` bytes at `dst` with zero.
///
/// # Safety
/// `dst` must be valid for `len` writes.
pub unsafe fn zero(dst: *mut u8, len: usize) {
    match kind() {
        // SAFETY: forwarded caller contract; each variant writes exactly
        // `len` bytes.
        REP => unsafe { zero_rep(dst, len) },
        SSE2 => unsafe { zero_sse2(dst, len) },
        _ => unsafe { zero_scalar(dst, len) },
    }
}

/// Copy `len` bytes from `src` to `dst`.
///
/// # Safety
/// `src` must be valid for `len` reads and `dst` for `len` writes; the
/// regions must not overlap.
pub unsafe fn copy(dst: *mut u8, src: *const u8, len: usize) {
    match kind() {
        // SAFETY: forwarded caller contract; each variant reads and writes
        // exactly `len` bytes.
        REP => unsafe { copy_rep(dst, src, len) },
        SSE2 => unsafe { copy_sse2(dst, src, len) },
        _ => unsafe { copy_scalar(dst, src, len) },
    }
}

/// Scalar reference fill: unaligned 8-byte stores then a byte tail.
unsafe fn zero_scalar(dst: *mut u8, len: usize) {
    let mut pointer = dst;
    let mut remaining = len;
    while remaining >= 8 {
        // SAFETY: the caller guarantees `len` writable bytes and
        // `write_unaligned` needs no alignment.
        unsafe {
            core::ptr::write_unaligned(pointer as *mut u64, 0);
            pointer = pointer.add(8);
        }
        remaining -= 8;
    }
    while remaining > 0 {
        // SAFETY: one byte of the caller's region remains.
        unsafe {
            *pointer = 0;
            pointer = pointer.add(1);
        }
        remaining -= 1;
    }
}

/// Scalar reference copy: unaligned 8-byte moves then a byte tail.
unsafe fn copy_scalar(dst: *mut u8, src: *const u8, len: usize) {
    let mut to = dst;
    let mut from = src;
    let mut remaining = len;
    while remaining >= 8 {
        // SAFETY: the caller guarantees 8 readable and 8 writable bytes at
        // the two pointers.
        unsafe {
            let value = core::ptr::read_unaligned(from as *const u64);
            core::ptr::write_unaligned(to as *mut u64, value);
            from = from.add(8);
            to = to.add(8);
        }
        remaining -= 8;
    }
    while remaining > 0 {
        // SAFETY: one byte of both regions remains.
        unsafe {
            *to = *from;
            from = from.add(1);
            to = to.add(1);
        }
        remaining -= 1;
    }
}

/// Fill through the ERMS string instruction.
unsafe fn zero_rep(dst: *mut u8, len: usize) {
    // SAFETY: the caller guarantees `len` writable bytes at `dst` and DF is
    // clear per the kernel ABI. RCX/RDI are declared `inout` because
    // `rep stosb` exhausts and advances them.
    unsafe {
        asm!(
            "rep stosb",
            inout("rcx") len => _,
            inout("rdi") dst => _,
            in("al") 0u8,
            options(nostack, preserves_flags),
        );
    }
}

/// Copy through the ERMS string instruction.
unsafe fn copy_rep(dst: *mut u8, src: *const u8, len: usize) {
    // SAFETY: the caller guarantees disjoint readable/writable regions of
    // `len` bytes and DF is clear. RCX/RSI/RDI are `inout` because
    // `rep movsb` exhausts and advances them.
    unsafe {
        asm!(
            "rep movsb",
            inout("rcx") len => _,
            inout("rsi") src => _,
            inout("rdi") dst => _,
            options(nostack, preserves_flags),
        );
    }
}

/// Fill 16 bytes at a time with SSE2 stores, preserving XMM0.
unsafe fn zero_sse2(dst: *mut u8, len: usize) {
    let mut saved = [0u8; 16];
    // SAFETY: the caller guarantees `len` writable bytes. XMM0 holds the
    // running thread's live FPU state; it is saved before the first use and
    // restored before returning. The scalar tail adds no SSE use.
    unsafe {
        asm!(
            "movdqu [{slot}], xmm0",
            slot = in(reg) saved.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
        asm!("xorps xmm0, xmm0", options(nostack, preserves_flags));
        let mut pointer = dst;
        let mut remaining = len;
        while remaining >= 16 {
            asm!(
                "movdqu [{pointer}], xmm0",
                pointer = in(reg) pointer,
                options(nostack, preserves_flags),
            );
            pointer = pointer.add(16);
            remaining -= 16;
        }
        asm!(
            "movdqu xmm0, [{slot}]",
            slot = in(reg) saved.as_ptr(),
            options(nostack, preserves_flags),
        );
        while remaining > 0 {
            *pointer = 0;
            pointer = pointer.add(1);
            remaining -= 1;
        }
    }
}

/// Copy 16 bytes at a time with SSE2 moves, preserving XMM0.
unsafe fn copy_sse2(dst: *mut u8, src: *const u8, len: usize) {
    let mut saved = [0u8; 16];
    // SAFETY: the caller guarantees disjoint readable/writable regions of
    // `len` bytes. XMM0 is the running thread's live state, saved and
    // restored around the loop.
    unsafe {
        asm!(
            "movdqu [{slot}], xmm0",
            slot = in(reg) saved.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
        let mut to = dst;
        let mut from = src;
        let mut remaining = len;
        while remaining >= 16 {
            asm!(
                "movdqu xmm0, [{from}]",
                from = in(reg) from,
                options(nostack, preserves_flags),
            );
            asm!(
                "movdqu [{to}], xmm0",
                to = in(reg) to,
                options(nostack, preserves_flags),
            );
            from = from.add(16);
            to = to.add(16);
            remaining -= 16;
        }
        asm!(
            "movdqu xmm0, [{slot}]",
            slot = in(reg) saved.as_ptr(),
            options(nostack, preserves_flags),
        );
        while remaining > 0 {
            *to = *from;
            from = from.add(1);
            to = to.add(1);
            remaining -= 1;
        }
    }
}
