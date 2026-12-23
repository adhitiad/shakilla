// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Cache geometry from the deterministic cache parameter leaf (Intel 4,
//! AMD 0x8000001D) with legacy AMD leaves as fallback.

use super::Vendor;
use crate::arch::cpuid;

/// Cache geometry in bytes. Zero means "not reported".
#[derive(Clone, Copy, Default)]
pub struct Caches {
    /// Coherency line size (`CLFLUSH` granularity).
    pub line_size: u32,
    /// L1 data cache size.
    pub l1d: u32,
    /// L2 cache size.
    pub l2: u32,
    /// L3 cache size.
    pub l3: u32,
}

/// Cache probe result: the geometry plus the L1d sharing count, which
/// equals the SMT width and feeds the topology fallback.
#[derive(Default)]
pub(super) struct CacheProbe {
    pub(super) caches: Caches,
    pub(super) l1_sharing: u32,
}

pub(super) fn caches(max_basic: u32, max_extended: u32, vendor: &Vendor) -> CacheProbe {
    let mut line_size = 0;
    if max_basic >= 1 {
        // CPUID.1:EBX[15:8] is the CLFLUSH line size in 8-byte units.
        line_size = ((cpuid(1, 0).1 >> 8) & 0xFF) * 8;
    }
    let mut probe = if max_basic >= 4 && cpuid(4, 0).0 & 0x1F != 0 {
        deterministic_caches(4)
    } else if vendor.is_amd() && max_extended >= 0x8000_001D && cpuid(0x8000_001D, 0).0 & 0x1F != 0
    {
        deterministic_caches(0x8000_001D)
    } else if vendor.is_amd() && max_extended >= 0x8000_0005 {
        amd_legacy_caches(max_extended)
    } else {
        CacheProbe::default()
    };
    if probe.caches.line_size == 0 {
        probe.caches.line_size = line_size;
    }
    probe
}

/// Decode the deterministic cache parameter leaf: one subleaf per cache,
/// EAX type 0 terminates the list.
fn deterministic_caches(leaf: u32) -> CacheProbe {
    let mut probe = CacheProbe::default();
    for subleaf in 0..16 {
        let (eax, ebx, ecx, _) = cpuid(leaf, subleaf);
        let cache_type = eax & 0x1F;
        if cache_type == 0 {
            break;
        }
        let level = (eax >> 5) & 0x7;
        let sharing = ((eax >> 14) & 0xFFF) + 1;
        let line = (ebx & 0xFFF) + 1;
        let partitions = ((ebx >> 12) & 0x3FF) + 1;
        let ways = ((ebx >> 22) & 0x3FF) + 1;
        // Hypervisors have been known to return nonsense here; saturate so a
        // malformed value cannot overflow in a debug build.
        let sets = ecx.saturating_add(1);
        let size = ways
            .saturating_mul(partitions)
            .saturating_mul(line)
            .saturating_mul(sets);
        if probe.caches.line_size == 0 {
            probe.caches.line_size = line;
        }
        // Type 1 is a data cache, type 3 unified; type 2 (instruction) has
        // no data-cache relevance here.
        match (cache_type, level) {
            (1 | 3, 1) => {
                probe.caches.l1d = size;
                probe.l1_sharing = sharing;
            }
            (1 | 3, 2) => probe.caches.l2 = size,
            (1 | 3, 3) => probe.caches.l3 = size,
            _ => {}
        }
    }
    probe
}

/// Legacy AMD cache leaves 0x80000005 (L1) and 0x80000006 (L2/L3).
fn amd_legacy_caches(max_extended: u32) -> CacheProbe {
    let mut probe = CacheProbe::default();
    let (_, _, ecx, _) = cpuid(0x8000_0005, 0);
    probe.caches.line_size = ecx & 0xFF;
    probe.caches.l1d = ((ecx >> 24) & 0xFF) * 1024;
    if max_extended >= 0x8000_0006 {
        let (_, _, ecx, edx) = cpuid(0x8000_0006, 0);
        probe.caches.l2 = ((ecx >> 16) & 0xFFFF) * 1024;
        // L3 size is in 512 KiB units at EDX[31:18]; the product can exceed
        // u32 (a full field is ~8 GiB), so saturate instead of overflowing.
        let l3_kib = ((edx >> 18) & 0x3FFF).saturating_mul(512);
        probe.caches.l3 = l3_kib.saturating_mul(1024);
    }
    probe
}
