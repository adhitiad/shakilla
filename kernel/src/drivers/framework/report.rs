// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Registry reporting: per-device snapshot and aggregate counters.

use super::device::{DeviceKey, DeviceState};
use super::driver::DriverError;
use super::registry::REGISTRY;
use alloc::vec::Vec;

/// Immutable snapshot of one registry entry for reporting.
#[derive(Clone, Copy)]
pub struct EntrySummary {
    pub key: DeviceKey,
    pub state: DeviceState,
    pub driver: Option<&'static str>,
    pub error: Option<DriverError>,
}

/// Aggregate registry counters.
#[derive(Clone, Copy, Default)]
pub struct RegistryCounts {
    pub devices: usize,
    pub drivers: usize,
    pub started: usize,
    pub failed: usize,
    pub unbound: usize,
}

/// Snapshot of every registry entry.
pub fn entries() -> Vec<EntrySummary> {
    REGISTRY
        .lock()
        .devices
        .iter()
        .map(|entry| EntrySummary {
            key: entry.device.key(),
            state: entry.state,
            driver: entry.driver,
            error: entry.error,
        })
        .collect()
}

/// Aggregate counters.
pub fn counts() -> RegistryCounts {
    let registry = REGISTRY.lock();
    let mut counts = RegistryCounts {
        devices: registry.devices.len(),
        drivers: registry.drivers.len(),
        ..RegistryCounts::default()
    };
    for entry in &registry.devices {
        match entry.state {
            DeviceState::Started | DeviceState::Suspended => counts.started += 1,
            DeviceState::Failed => counts.failed += 1,
            DeviceState::Discovered => counts.unbound += 1,
            _ => {}
        }
    }
    counts
}

/// Print one line per device plus the aggregate counters.
pub fn log_summary() {
    for entry in entries() {
        if entry.state == DeviceState::Removed {
            continue;
        }
        match entry.error {
            Some(error) => crate::kprintln!(
                "[drivers] {} state={:?} driver={} error={}",
                entry.key,
                entry.state,
                entry.driver.unwrap_or("-"),
                error.as_str()
            ),
            None => crate::kprintln!(
                "[drivers] {} state={:?} driver={}",
                entry.key,
                entry.state,
                entry.driver.unwrap_or("-")
            ),
        }
    }
    let counts = counts();
    crate::kprintln!(
        "[drivers] registry: {} device(s), {} driver(s), started={} failed={} unbound={}",
        counts.devices,
        counts.drivers,
        counts.started,
        counts.failed,
        counts.unbound
    );
}
