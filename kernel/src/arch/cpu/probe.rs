// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Raw CPUID probing of features, vendor, topology and cache geometry.
//!
//! Decoding follows the architecture manuals (Intel SDM vol. 2A "CPUID",
//! AMD64 APM vol. 3). Every value a CPU does not report stays zero or
//! `false`: consumers must keep a scalar fallback and never assume an
//! optional instruction exists.

mod cache;
mod features;
mod topology;

pub use cache::Caches;
pub use features::{Feature, FeatureSet};
pub use topology::Topology;

use crate::arch::{cpuid, xgetbv};

/// CPUID vendor identification string (leaf 0).
#[derive(Clone, Copy)]
pub struct Vendor {
    bytes: [u8; 12],
}

impl Vendor {
    /// ASCII vendor name such as `GenuineIntel` or `AuthenticAMD`.
    pub fn as_str(&self) -> &str {
        core::str::from_utf8(&self.bytes).unwrap_or("unknown")
    }

    /// True for AMD-family CPUs, whose topology leaves differ from Intel's.
    pub fn is_amd(&self) -> bool {
        &self.bytes == b"AuthenticAMD"
    }
}

/// Base family/model/stepping decoded from CPUID.1:EAX.
#[derive(Clone, Copy)]
pub struct FamilyModel {
    pub family: u32,
    pub model: u32,
    pub stepping: u32,
}

/// XSAVE/AVX state: what the CPU supports versus what the OS has enabled.
#[derive(Clone, Copy, Default)]
pub struct XsaveState {
    /// CPUID reports XSAVE support.
    pub cpu_supported: bool,
    /// CR4.OSXSAVE is set (CPUID.1:ECX.OSXSAVE), so XGETBV/XRSTOR are legal.
    pub os_enabled: bool,
    /// Current XCR0 value; zero when the OS did not enable XSAVE.
    pub xcr0: u64,
    /// XCR0 bits the CPU supports (CPUID.0xD:0 EAX/EDX).
    pub xcr0_supported: u64,
    /// Size in bytes of the XSAVE area for the current XCR0.
    pub area_size: u32,
}

/// Everything one CPU reports through CPUID.
#[derive(Clone, Copy)]
pub struct CpuProbe {
    pub vendor: Vendor,
    pub family_model: FamilyModel,
    pub features: FeatureSet,
    pub topology: Topology,
    pub caches: Caches,
    pub xsave: XsaveState,
}

/// Probe the calling CPU. Must run in 64-bit mode with the architecture
/// leaves available; it has no side effects other than the CPUID/XGETBV
/// reads themselves.
pub fn probe() -> CpuProbe {
    let max_basic = cpuid(0, 0).0;
    let max_extended = cpuid(0x8000_0000, 0).0;
    let vendor = read_vendor();
    let family_model = family_model(max_basic);
    let features = features::features(max_basic, max_extended);
    let cache_probe = cache::caches(max_basic, max_extended, &vendor);
    let topology = topology::topology(max_basic, max_extended, &vendor, cache_probe.l1_sharing);
    let xsave = xsave(max_basic, features);
    CpuProbe {
        vendor,
        family_model,
        features,
        topology,
        caches: cache_probe.caches,
        xsave,
    }
}

fn read_vendor() -> Vendor {
    let (_, ebx, ecx, edx) = cpuid(0, 0);
    let mut bytes = [0u8; 12];
    // Leaf 0 returns the vendor string as EBX, EDX, ECX (in that order).
    bytes[..4].copy_from_slice(&ebx.to_le_bytes());
    bytes[4..8].copy_from_slice(&edx.to_le_bytes());
    bytes[8..].copy_from_slice(&ecx.to_le_bytes());
    Vendor { bytes }
}

fn family_model(max_basic: u32) -> FamilyModel {
    if max_basic < 1 {
        return FamilyModel {
            family: 0,
            model: 0,
            stepping: 0,
        };
    }
    let (eax, _, _, _) = cpuid(1, 0);
    let stepping = eax & 0xF;
    let base_model = (eax >> 4) & 0xF;
    let base_family = (eax >> 8) & 0xF;
    let ext_model = (eax >> 16) & 0xF;
    let ext_family = (eax >> 20) & 0xFF;
    let family = if base_family == 0xF {
        base_family + ext_family
    } else {
        base_family
    };
    let model = if base_family == 0x6 || base_family == 0xF {
        (ext_model << 4) | base_model
    } else {
        base_model
    };
    FamilyModel {
        family,
        model,
        stepping,
    }
}

fn xsave(max_basic: u32, features: FeatureSet) -> XsaveState {
    let mut state = XsaveState {
        cpu_supported: features.contains(Feature::Xsave),
        os_enabled: features.contains(Feature::Osxsave),
        xcr0: 0,
        xcr0_supported: 0,
        area_size: 512,
    };
    if max_basic >= 0xD {
        let (eax, ebx, _, edx) = cpuid(0xD, 0);
        state.xcr0_supported = (eax as u64) | ((edx as u64) << 32);
        if ebx != 0 {
            state.area_size = ebx;
        }
    }
    if state.os_enabled {
        state.xcr0 = xgetbv(0);
    }
    state
}
