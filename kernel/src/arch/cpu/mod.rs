// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Per-CPU capability registry.
//!
//! Each logical CPU probes itself once during bring-up (BSP in `kernel_main`,
//! APs in `smp::ap_entry`) and publishes the result into its own slot. Slots
//! are write-once and read-mostly: the owner writes before setting `ready`
//! with Release, readers load `ready` with Acquire. No locks are taken on the
//! query path.
//!
//! Consumers must treat a missing capability as absent: [`has`] returns
//! `false` for a CPU that has not reported, which keeps the scalar fallback
//! path authoritative. AVX-family features are already gated on OS-managed
//! XSAVE state inside [`probe`].

pub mod probe;

use self::probe::{CpuProbe, Feature};
use super::MAX_CPUS;
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicBool, Ordering};

/// One CPU's probe result.
#[derive(Clone, Copy)]
pub struct CpuInfo {
    /// Logical CPU index (0 = bootstrap processor).
    pub index: usize,
    pub probe: CpuProbe,
}

/// Write-once storage for one CPU.
struct Slot {
    ready: AtomicBool,
    info: UnsafeCell<MaybeUninit<CpuInfo>>,
}

// SAFETY: `info` is written only by the CPU that owns the slot and only
// before `ready` is stored with Release. Readers first observe `ready` with
// Acquire, so the write happens-before any read, and `CpuInfo` is `Copy`, so
// readers take a snapshot instead of aliasing the slot.
unsafe impl Sync for Slot {}

static SLOTS: [Slot; MAX_CPUS] = [const {
    Slot {
        ready: AtomicBool::new(false),
        info: UnsafeCell::new(MaybeUninit::uninit()),
    }
}; MAX_CPUS];

/// Probe and publish the calling CPU's capabilities under `index`.
///
/// Idempotent: a second call for an already published slot is ignored.
/// `index` must be the CPU's own logical index (each CPU owns one slot).
pub fn init_this_cpu(index: usize) {
    let Some(slot) = SLOTS.get(index) else {
        return;
    };
    if slot.ready.load(Ordering::Acquire) {
        return;
    }
    let info = CpuInfo {
        index,
        probe: probe::probe(),
    };
    // SAFETY: the owning CPU writes its own slot at most once, before
    // publishing it; no other CPU writes this slot.
    unsafe { (*slot.info.get()).write(info) };
    slot.ready.store(true, Ordering::Release);
}

/// Snapshot of CPU `index`'s probe result, or `None` before it reported.
pub fn info(index: usize) -> Option<CpuInfo> {
    let slot = SLOTS.get(index)?;
    if !slot.ready.load(Ordering::Acquire) {
        return None;
    }
    // SAFETY: `ready` was published with Release after the write, so the
    // value is initialized; `CpuInfo` is `Copy`, so this reads a snapshot.
    Some(unsafe { *(*slot.info.get()).assume_init_ref() })
}

/// True when CPU `index` reported `feature` as usable.
///
/// Unreported CPUs return `false`, so callers keep their scalar fallback.
pub fn has(index: usize, feature: Feature) -> bool {
    info(index)
        .map(|info| info.probe.features.contains(feature))
        .unwrap_or(false)
}

/// Package-level topology the scheduler and parallel runtime map threads on.
#[derive(Clone, Copy)]
pub struct TopologyView {
    /// Logical processors in one package.
    pub logical: u32,
    /// Physical cores in one package.
    pub cores: u32,
    /// Hardware threads per core.
    pub threads_per_core: u32,
}

/// Package topology reported by the bootstrap processor, if it has run.
pub fn topology() -> Option<TopologyView> {
    let info = info(0)?;
    Some(TopologyView {
        logical: info.probe.topology.logical_per_package,
        cores: info.probe.topology.cores_per_package,
        threads_per_core: info.probe.topology.threads_per_core,
    })
}

/// Package-relative core id of logical CPU `index`.
pub fn core_of(index: usize) -> Option<u32> {
    info(index).map(|info| info.probe.topology.core_id)
}

/// Fill `out` with the logical CPU indices sharing `core` and return the
/// count. CPUs that have not reported are skipped.
pub fn siblings_of(core: u32, out: &mut [usize]) -> usize {
    let mut count = 0;
    for index in 0..MAX_CPUS {
        if count == out.len() {
            break;
        }
        if core_of(index) == Some(core) {
            out[count] = index;
            count += 1;
        }
    }
    count
}

/// Print one block per reported CPU plus the logical-to-core mapping.
/// Emits `CPU_INFO_OK` when at least the bootstrap processor reported.
pub fn print_summary() {
    let mut reported = false;
    for index in 0..MAX_CPUS {
        let Some(cpu_info) = info(index) else {
            continue;
        };
        reported = true;
        let probe = &cpu_info.probe;
        let topology = &probe.topology;
        crate::kprintln!(
            "[cpu{}] {} family {} model {} stepping {} apic {} core {} thread {}",
            cpu_info.index,
            probe.vendor.as_str(),
            probe.family_model.family,
            probe.family_model.model,
            probe.family_model.stepping,
            topology.apic_id,
            topology.core_id,
            topology.thread_id
        );
        crate::kprintln!(
            "[cpu{}] package: {} core(s) x {} thread(s) = {} logical; caches: line {} B, L1d {} KiB, L2 {} KiB, L3 {} KiB",
            cpu_info.index,
            topology.cores_per_package,
            topology.threads_per_core,
            topology.logical_per_package,
            probe.caches.line_size,
            probe.caches.l1d / 1024,
            probe.caches.l2 / 1024,
            probe.caches.l3 / 1024
        );
        crate::kprint!("[cpu{}] features:", cpu_info.index);
        for feature in Feature::ALL {
            if probe.features.contains(feature) {
                crate::kprint!(" {}", feature.name());
            }
        }
        crate::kprintln!();
        if probe.xsave.cpu_supported {
            crate::kprintln!(
                "[cpu{}] xsave: os_enabled={} xcr0={:#x} supported={:#x} area={} B",
                cpu_info.index,
                probe.xsave.os_enabled,
                probe.xsave.xcr0,
                probe.xsave.xcr0_supported,
                probe.xsave.area_size
            );
        }
    }
    if !reported {
        return;
    }
    if let Some(view) = topology() {
        crate::kprintln!(
            "[cpu] package topology: {} core(s) x {} thread(s) = {} logical",
            view.cores,
            view.threads_per_core,
            view.logical
        );
    }
    print_mapping();
    crate::kprintln!("CPU_INFO_OK");
}

/// Report how the reported logical CPUs map onto cores, through the same
/// accessors the scheduler consumes.
fn print_mapping() {
    let mut cores = [0u32; MAX_CPUS];
    let mut core_count = 0;
    for index in 0..MAX_CPUS {
        let Some(core) = core_of(index) else {
            continue;
        };
        if !cores[..core_count].contains(&core) && core_count < MAX_CPUS {
            cores[core_count] = core;
            core_count += 1;
        }
    }
    let mut mapped = 0;
    for &core in &cores[..core_count] {
        let mut siblings = [0usize; MAX_CPUS];
        mapped += siblings_of(core, &mut siblings);
    }
    crate::kprintln!(
        "[cpu] {} logical cpu(s) mapped onto {} core(s)",
        mapped,
        core_count
    );
}
