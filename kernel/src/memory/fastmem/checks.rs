// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Differential tests and variant comparison for the fast memory routines.
//!
//! Every variant must produce byte-identical output to the scalar reference
//! for aligned, unaligned, zero-length, boundary and pseudo-random inputs,
//! and must not touch bytes outside the requested range.

use super::{
    copy, copy_rep, copy_scalar, copy_sse2, zero, zero_rep, zero_scalar, zero_sse2,
};
use crate::bench::{measure, report};
use core::arch::asm;

const CAPACITY: usize = 8192 + 64;
const BENCH_BYTES: usize = 4096;

/// Lengths around word/16-byte/string boundaries and a page.
const LENGTHS: [usize; 24] = [
    0, 1, 2, 3, 7, 8, 9, 15, 16, 17, 31, 32, 33, 63, 64, 65, 127, 128, 129, 1000, 4095, 4096, 4097,
    8192,
];

/// Destination and source displacements inside the aligned buffer.
const OFFSETS: [usize; 8] = [0, 1, 2, 3, 4, 5, 7, 8];

type ZeroFn = unsafe fn(*mut u8, usize);
type CopyFn = unsafe fn(*mut u8, *const u8, usize);

const ZERO_VARIANTS: [(&str, ZeroFn); 3] = [
    ("fastmem zero 4 KiB scalar", zero_scalar),
    ("fastmem zero 4 KiB rep", zero_rep),
    ("fastmem zero 4 KiB sse2", zero_sse2),
];

const COPY_VARIANTS: [(&str, CopyFn); 3] = [
    ("fastmem copy 4 KiB scalar", copy_scalar),
    ("fastmem copy 4 KiB rep", copy_rep),
    ("fastmem copy 4 KiB sse2", copy_sse2),
];

/// 64-byte aligned scratch buffer, matching the alignment a page-sized
/// destination actually has.
#[repr(C, align(64))]
struct Buffer([u8; CAPACITY]);

/// xorshift64: deterministic pseudo-random content for the differential test.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> u64 {
        let mut value = self.0;
        value ^= value << 13;
        value ^= value >> 7;
        value ^= value << 17;
        self.0 = value;
        value
    }
}

/// Check that bytes outside `offset..offset + len` still hold the guard byte.
fn guards_intact(buffer: &[u8], offset: usize, len: usize) -> bool {
    buffer[..offset].iter().all(|&byte| byte == 0xAA)
        && buffer[offset + len..].iter().all(|&byte| byte == 0xAA)
}

fn zero_cases(target: &mut [u8]) -> Result<(), &'static str> {
    for len in LENGTHS {
        for offset in OFFSETS {
            for (_, variant) in ZERO_VARIANTS {
                target.fill(0xAA);
                // SAFETY: `offset + len` stays inside the buffer.
                unsafe { variant(target.as_mut_ptr().add(offset), len) };
                if !target[offset..offset + len].iter().all(|&byte| byte == 0) {
                    return Err("fastmem: zero variant left non-zero bytes");
                }
                if !guards_intact(target, offset, len) {
                    return Err("fastmem: zero variant wrote outside its range");
                }
            }
            // The dispatched entry point must agree with the variants.
            target.fill(0xAA);
            // SAFETY: as above.
            unsafe { zero(target.as_mut_ptr().add(offset), len) };
            if !target[offset..offset + len].iter().all(|&byte| byte == 0) {
                return Err("fastmem: dispatched zero left non-zero bytes");
            }
        }
    }
    Ok(())
}

fn copy_cases(source: &[u8], expected: &mut [u8], target: &mut [u8]) -> Result<(), &'static str> {
    for len in LENGTHS {
        for (position, offset) in OFFSETS.iter().copied().enumerate() {
            // Pair every destination alignment with a different source
            // alignment so unaligned loads and stores are both exercised.
            let src_offset = OFFSETS[OFFSETS.len() - 1 - position];
            // Scalar reference result used as the expected image.
            expected.fill(0xAA);
            // SAFETY: `offset + len` and `src_offset + len` stay inside the
            // buffers.
            unsafe {
                copy_scalar(
                    expected.as_mut_ptr().add(offset),
                    source.as_ptr().add(src_offset),
                    len,
                )
            };
            for (_, variant) in COPY_VARIANTS {
                target.fill(0xAA);
                // SAFETY: disjoint buffers, both ranges inside them.
                unsafe {
                    variant(
                        target.as_mut_ptr().add(offset),
                        source.as_ptr().add(src_offset),
                        len,
                    )
                };
                if target[offset..offset + len] != expected[offset..offset + len] {
                    return Err("fastmem: copy variant differs from scalar reference");
                }
                if !guards_intact(target, offset, len) {
                    return Err("fastmem: copy variant wrote outside its range");
                }
            }
            target.fill(0xAA);
            // SAFETY: as above.
            unsafe {
                copy(
                    target.as_mut_ptr().add(offset),
                    source.as_ptr().add(src_offset),
                    len,
                )
            };
            if target[offset..offset + len] != expected[offset..offset + len] {
                return Err("fastmem: dispatched copy differs from scalar reference");
            }
        }
    }
    Ok(())
}

/// The SSE2 variants must not leak their XMM0 use into the running thread.
/// XMM0 is loaded with a known pattern, the variants run, and XMM0 is read
/// back before the thread's original value is restored.
fn xmm_preserved() -> bool {
    let pattern: [u8; 16] = [
        0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88, 0x99, 0xAA, 0xBB, 0xCC, 0xDD, 0xEE,
        0xFF, 0x00,
    ];
    let mut original = [0u8; 16];
    let mut observed = [0u8; 16];
    let mut target = [0u8; 64];
    // SAFETY: XMM0 belongs to the running thread; it is saved first and
    // restored last. Both buffers are 16 bytes and the variants stay inside
    // `target`.
    unsafe {
        asm!(
            "movdqu [{slot}], xmm0",
            slot = in(reg) original.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
        asm!(
            "movdqu xmm0, [{source}]",
            source = in(reg) pattern.as_ptr(),
            options(nostack, preserves_flags),
        );
        zero_sse2(target.as_mut_ptr(), target.len());
        copy_sse2(target.as_mut_ptr(), pattern.as_ptr(), pattern.len());
        asm!(
            "movdqu [{slot}], xmm0",
            slot = in(reg) observed.as_mut_ptr(),
            options(nostack, preserves_flags),
        );
        asm!(
            "movdqu xmm0, [{slot}]",
            slot = in(reg) original.as_ptr(),
            options(nostack, preserves_flags),
        );
    }
    observed == pattern
}

/// Run the differential suite and print `FASTMEM_OK` on success.
pub fn run_selftest() -> Result<(), &'static str> {
    let mut source = Buffer([0; CAPACITY]);
    let mut expected = Buffer([0; CAPACITY]);
    let mut target = Buffer([0; CAPACITY]);
    let mut rng = Rng(0x1234_5678_9ABC_DEF0);
    for chunk in source.0.chunks_mut(8) {
        let bytes = rng.next().to_le_bytes();
        for (slot, byte) in chunk.iter_mut().zip(bytes.iter()) {
            *slot = *byte;
        }
    }
    copy_cases(&source.0, &mut expected.0, &mut target.0)?;
    zero_cases(&mut target.0)?;
    if !xmm_preserved() {
        return Err("fastmem: SSE2 variants clobbered XMM0");
    }
    crate::kprintln!("FASTMEM_OK");
    Ok(())
}

/// Print the variant comparison the dispatch rule is based on.
pub fn run_benchmark() {
    let mut target = Buffer([0; CAPACITY]);
    let source = Buffer([0x5A; CAPACITY]);
    for (name, variant) in ZERO_VARIANTS {
        let mut op = || {
            let pointer = core::hint::black_box(target.0.as_mut_ptr());
            // SAFETY: `target` holds CAPACITY bytes, more than BENCH_BYTES.
            unsafe { variant(pointer, BENCH_BYTES) };
        };
        if let Some(stats) = measure(&mut op) {
            report(name, &stats);
        }
    }
    for (name, variant) in COPY_VARIANTS {
        let mut op = || {
            let from = core::hint::black_box(source.0.as_ptr());
            let to = core::hint::black_box(target.0.as_mut_ptr());
            // SAFETY: two distinct CAPACITY buffers, BENCH_BYTES copied.
            unsafe { variant(to, from, BENCH_BYTES) };
        };
        if let Some(stats) = measure(&mut op) {
            report(name, &stats);
        }
    }
}
