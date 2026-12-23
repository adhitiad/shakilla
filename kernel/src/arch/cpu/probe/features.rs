// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Instruction-set feature bits decoded from CPUID leaves 1, 7 and
//! 0x80000001.

use crate::arch::{cpuid, xgetbv};

/// Optional instruction-set features tracked by the kernel.
///
/// A feature means "safe to use right now", not merely "the silicon has it":
/// AVX-family entries are only set when the OS has also enabled the XSAVE
/// state they require (CPUID.1:ECX.OSXSAVE and XCR0).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Feature {
    Sse,
    Sse2,
    Sse3,
    Ssse3,
    Sse4_1,
    Sse4_2,
    Popcnt,
    Fma,
    Avx,
    Avx2,
    Avx512F,
    Xsave,
    Osxsave,
    Rdrand,
    Rdseed,
    FsgsBase,
    Erms,
    Smep,
    Smap,
    Nx,
    Rdtscp,
}

impl Feature {
    /// Every tracked feature, in reporting order.
    pub const ALL: [Feature; 21] = [
        Feature::Sse,
        Feature::Sse2,
        Feature::Sse3,
        Feature::Ssse3,
        Feature::Sse4_1,
        Feature::Sse4_2,
        Feature::Popcnt,
        Feature::Fma,
        Feature::Avx,
        Feature::Avx2,
        Feature::Avx512F,
        Feature::Xsave,
        Feature::Osxsave,
        Feature::Rdrand,
        Feature::Rdseed,
        Feature::FsgsBase,
        Feature::Erms,
        Feature::Smep,
        Feature::Smap,
        Feature::Nx,
        Feature::Rdtscp,
    ];

    /// Stable display name used in boot logs.
    pub const fn name(self) -> &'static str {
        match self {
            Feature::Sse => "SSE",
            Feature::Sse2 => "SSE2",
            Feature::Sse3 => "SSE3",
            Feature::Ssse3 => "SSSE3",
            Feature::Sse4_1 => "SSE4.1",
            Feature::Sse4_2 => "SSE4.2",
            Feature::Popcnt => "POPCNT",
            Feature::Fma => "FMA",
            Feature::Avx => "AVX",
            Feature::Avx2 => "AVX2",
            Feature::Avx512F => "AVX512F",
            Feature::Xsave => "XSAVE",
            Feature::Osxsave => "OSXSAVE",
            Feature::Rdrand => "RDRAND",
            Feature::Rdseed => "RDSEED",
            Feature::FsgsBase => "FSGSBASE",
            Feature::Erms => "ERMS",
            Feature::Smep => "SMEP",
            Feature::Smap => "SMAP",
            Feature::Nx => "NX",
            Feature::Rdtscp => "RDTSCP",
        }
    }

    const fn mask(self) -> u32 {
        1 << self as u32
    }
}

/// Compact bit set of [`Feature`] values.
#[derive(Clone, Copy, Default)]
pub struct FeatureSet(u32);

impl FeatureSet {
    const fn empty() -> Self {
        Self(0)
    }

    /// True when the CPU reported `feature` as usable.
    pub const fn contains(self, feature: Feature) -> bool {
        self.0 & feature.mask() != 0
    }

    fn insert(&mut self, feature: Feature, present: bool) {
        if present {
            self.0 |= feature.mask();
        }
    }
}

pub(super) fn features(max_basic: u32, max_extended: u32) -> FeatureSet {
    let mut set = FeatureSet::empty();
    let mut osxsave = false;
    let mut xcr0 = 0u64;
    if max_basic >= 1 {
        let (_, _, ecx, edx) = cpuid(1, 0);
        osxsave = ecx & (1 << 27) != 0;
        // XGETBV is only legal once the OS set CR4.OSXSAVE, which the
        // OSXSAVE bit reflects.
        if osxsave {
            xcr0 = xgetbv(0);
        }
        set.insert(Feature::Sse, edx & (1 << 25) != 0);
        set.insert(Feature::Sse2, edx & (1 << 26) != 0);
        set.insert(Feature::Sse3, ecx & 1 != 0);
        set.insert(Feature::Ssse3, ecx & (1 << 9) != 0);
        // AVX needs YMM state (XCR0 bits 1 and 2) enabled by the OS, not
        // just the hardware bit, or the first VEX instruction faults.
        let avx = ecx & (1 << 28) != 0 && osxsave && xcr0 & 0x6 == 0x6;
        // FMA is VEX-encoded too: it is only usable together with AVX state.
        set.insert(Feature::Fma, ecx & (1 << 12) != 0 && avx);
        set.insert(Feature::Sse4_1, ecx & (1 << 19) != 0);
        set.insert(Feature::Sse4_2, ecx & (1 << 20) != 0);
        set.insert(Feature::Popcnt, ecx & (1 << 23) != 0);
        set.insert(Feature::Xsave, ecx & (1 << 26) != 0);
        set.insert(Feature::Osxsave, osxsave);
        set.insert(Feature::Rdrand, ecx & (1 << 30) != 0);
        set.insert(Feature::Avx, avx);
    }
    if max_basic >= 7 {
        let (_, ebx, _, _) = cpuid(7, 0);
        set.insert(Feature::FsgsBase, ebx & 1 != 0);
        set.insert(
            Feature::Avx2,
            ebx & (1 << 5) != 0 && set.contains(Feature::Avx),
        );
        set.insert(Feature::Smep, ebx & (1 << 7) != 0);
        set.insert(Feature::Erms, ebx & (1 << 9) != 0);
        set.insert(
            Feature::Avx512F,
            ebx & (1 << 16) != 0 && osxsave && xcr0 & 0xE6 == 0xE6,
        );
        set.insert(Feature::Rdseed, ebx & (1 << 18) != 0);
        set.insert(Feature::Smap, ebx & (1 << 20) != 0);
    }
    if max_extended >= 0x8000_0001 {
        let (_, _, _, edx) = cpuid(0x8000_0001, 0);
        set.insert(Feature::Nx, edx & (1 << 20) != 0);
        set.insert(Feature::Rdtscp, edx & (1 << 27) != 0);
    }
    set
}
