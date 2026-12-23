// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! SMT/core topology from the extended topology leaf (0x1F/0xB), the AMD
//! topology extension (0x8000001E) or the CPUID.1 fallback fields.

use super::Vendor;
use crate::arch::cpuid;

/// Package-relative topology of the calling logical processor.
#[derive(Clone, Copy)]
pub struct Topology {
    /// 8-bit APIC id from CPUID.1:EBX[31:24], matching the ACPI MADT ids.
    pub apic_id: u32,
    /// Hardware threads per core (SMT width).
    pub threads_per_core: u32,
    /// Physical cores in the package.
    pub cores_per_package: u32,
    /// Logical processors in the package.
    pub logical_per_package: u32,
    /// System-wide core id derived from the APIC id: unique across packages,
    /// which is what the scheduler mapping consumes.
    pub core_id: u32,
    /// SMT sibling index within the core.
    pub thread_id: u32,
}

pub(super) fn topology(
    max_basic: u32,
    max_extended: u32,
    vendor: &Vendor,
    l1_sharing: u32,
) -> Topology {
    let leaf1 = if max_basic >= 1 {
        Some(cpuid(1, 0))
    } else {
        None
    };
    let apic_id = leaf1.map(|(_, ebx, _, _)| ebx >> 24).unwrap_or(0);
    // CPUID.1:EBX[23:16] is the architecture's logical-processor count for
    // the package; the extended topology leaf can only refine it.
    let leaf1_logical = leaf1
        .map(|(_, ebx, _, _)| (ebx >> 16) & 0xFF)
        .unwrap_or(0);

    let mut smt_shift = None;
    let mut extended_logical = 0;
    if let Some(leaf) = extended_topology_leaf(max_basic) {
        for subleaf in 0..8 {
            let (eax, ebx, ecx, _) = cpuid(leaf, subleaf);
            let count = ebx & 0xFFFF;
            if count == 0 {
                break;
            }
            extended_logical = count;
            // EAX is the number of x2APIC id bits to drop to reach the next
            // level; the SMT level's shift therefore isolates the core id.
            if (ecx >> 8) & 0xFF == 1 {
                smt_shift = Some(eax & 0x1F);
            }
        }
    }
    let logical = leaf1_logical.max(extended_logical).max(1);
    // A shift wider than the reported logical count is inconsistent CPUID
    // data (seen with some hypervisors); ignore it instead of claiming
    // threads that cannot exist.
    let smt_shift = smt_shift.filter(|shift| *shift < 31 && (1u32 << shift) <= logical);

    // SMT width: extended topology, AMD compute-unit size, or the L1d
    // sharing count. Missing information means one thread per core.
    let mut threads = smt_shift.map(|shift| 1u32 << shift).unwrap_or(1);
    if threads == 1 && vendor.is_amd() && max_extended >= 0x8000_001E {
        threads = ((cpuid(0x8000_001E, 0).1 >> 8) & 0xFF) + 1;
    }
    if threads == 1 && l1_sharing > 1 && l1_sharing <= logical {
        threads = l1_sharing;
    }
    let threads = threads.clamp(1, logical);
    let cores = (logical / threads).max(1);

    // Globally unique core id: drop the SMT bits from the APIC id. Without
    // a reported SMT width, apic_id / threads relies on siblings being
    // consecutive in APIC id space (true for Intel and AMD SMT assignment).
    // AMD's 0x8000001E compute-unit id is package-relative and QEMU TCG
    // reports a static 0 for every CPU, so it is only trusted for the SMT
    // width, never for identity.
    let core_id = if let Some(shift) = smt_shift {
        apic_id >> shift.min(31)
    } else {
        apic_id / threads
    };
    let thread_id = if let Some(shift) = smt_shift {
        apic_id & ((1u32 << shift) - 1)
    } else {
        apic_id % threads
    };

    Topology {
        apic_id,
        threads_per_core: threads,
        cores_per_package: cores,
        logical_per_package: logical,
        core_id,
        thread_id,
    }
}

/// Extended topology leaf: 0x1F when the CPU implements it, else 0xB.
fn extended_topology_leaf(max_basic: u32) -> Option<u32> {
    if max_basic >= 0x1F && cpuid(0x1F, 0).1 & 0xFFFF != 0 {
        Some(0x1F)
    } else if max_basic >= 0xB && cpuid(0xB, 0).1 & 0xFFFF != 0 {
        Some(0xB)
    } else {
        None
    }
}
