// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Device/driver registry and lifecycle state machine.
//!
//! A device owns its resources; the registry permits exactly one driver to be
//! bound to a device, which is what makes resource ownership exclusive.
//! Driver callbacks run without the registry lock held, so a driver may call
//! back into the registry (for example to log or register an IRQ).

use super::device::{Device, DeviceKey, DeviceState};
use super::driver::{Driver, DriverError};
use alloc::vec::Vec;
use spin::Mutex;

/// Registry failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RegistryError {
    NotFound,
    Duplicate,
    NoDriver,
    AlreadyBound,
    NotBound,
    IllegalTransition,
    Driver(DriverError),
}

pub(super) struct Entry {
    pub(super) device: Device,
    pub(super) state: DeviceState,
    pub(super) driver: Option<&'static str>,
    pub(super) error: Option<DriverError>,
}

pub(super) struct Registry {
    pub(super) devices: Vec<Entry>,
    pub(super) drivers: Vec<&'static dyn Driver>,
}

pub(super) static REGISTRY: Mutex<Registry> = Mutex::new(Registry {
    devices: Vec::new(),
    drivers: Vec::new(),
});

/// Register a driver implementation. Names are unique.
pub fn register_driver(driver: &'static dyn Driver) -> Result<(), RegistryError> {
    let mut registry = REGISTRY.lock();
    if registry
        .drivers
        .iter()
        .any(|registered| registered.name() == driver.name())
    {
        return Err(RegistryError::Duplicate);
    }
    registry.drivers.push(driver);
    Ok(())
}

/// Remove a driver. Rejected while it is still bound to a device.
pub fn unregister_driver(name: &str) -> Result<(), RegistryError> {
    let mut registry = REGISTRY.lock();
    if registry
        .devices
        .iter()
        .any(|entry| entry.driver == Some(name) && entry.state != DeviceState::Removed)
    {
        return Err(RegistryError::AlreadyBound);
    }
    let index = registry
        .drivers
        .iter()
        .position(|driver| driver.name() == name)
        .ok_or(RegistryError::NotFound)?;
    registry.drivers.remove(index);
    Ok(())
}

/// Register a discovered device. PCI addresses and platform names are unique.
pub fn register_device(device: Device) -> Result<(), RegistryError> {
    let mut registry = REGISTRY.lock();
    match registry
        .devices
        .iter_mut()
        .find(|entry| entry.device.key() == device.key())
    {
        // Re-registration after removal reuses the entry, so a lookup by key
        // can never resolve to a stale Removed entry.
        Some(entry) if entry.state == DeviceState::Removed => {
            *entry = Entry {
                device,
                state: DeviceState::Discovered,
                driver: None,
                error: None,
            };
            Ok(())
        }
        Some(_) => Err(RegistryError::Duplicate),
        None => {
            registry.devices.push(Entry {
                device,
                state: DeviceState::Discovered,
                driver: None,
                error: None,
            });
            Ok(())
        }
    }
}

/// Bind the matching driver to one discovered device and run probe/start.
pub fn bind_device(key: DeviceKey) -> Result<DeviceState, RegistryError> {
    let device = {
        let registry = REGISTRY.lock();
        let entry = registry
            .devices
            .iter()
            .find(|entry| entry.device.key() == key)
            .ok_or(RegistryError::NotFound)?;
        if entry.driver.is_some() {
            return Err(RegistryError::AlreadyBound);
        }
        if entry.state != DeviceState::Discovered {
            return Err(RegistryError::IllegalTransition);
        }
        entry.device
    };
    let driver = matching_driver(&device).ok_or(RegistryError::NoDriver)?;
    set_matched(key, driver.name())?;
    run_probe_start(key, device, driver)
}

/// Bind every discovered device that has a matching driver. Returns the
/// number of devices that reached the Started state.
pub fn bind_all() -> usize {
    let candidates: Vec<DeviceKey> = {
        let registry = REGISTRY.lock();
        registry
            .devices
            .iter()
            .filter(|entry| entry.state == DeviceState::Discovered && entry.driver.is_none())
            .filter(|entry| {
                registry
                    .drivers
                    .iter()
                    .any(|driver| driver.matches(&entry.device))
            })
            .map(|entry| entry.device.key())
            .collect()
    };
    let mut started = 0;
    for key in candidates {
        if bind_device(key) == Ok(DeviceState::Started) {
            started += 1;
        }
    }
    started
}

fn matching_driver(device: &Device) -> Option<&'static dyn Driver> {
    let registry = REGISTRY.lock();
    registry
        .drivers
        .iter()
        .copied()
        .find(|driver| driver.matches(device))
}

fn run_probe_start(
    key: DeviceKey,
    device: Device,
    driver: &'static dyn Driver,
) -> Result<DeviceState, RegistryError> {
    if let Err(error) = driver.probe(&device) {
        record_failure(key, error);
        return Err(RegistryError::Driver(error));
    }
    set_state(key, DeviceState::Probed)?;
    if let Err(error) = driver.start(&device) {
        record_failure(key, error);
        return Err(RegistryError::Driver(error));
    }
    set_state(key, DeviceState::Started)?;
    Ok(DeviceState::Started)
}

/// Retry a failed device: Failed -> Matched -> probe -> start.
pub fn recover_device(key: DeviceKey) -> Result<DeviceState, RegistryError> {
    let (device, driver_name) = {
        let mut registry = REGISTRY.lock();
        let entry = registry
            .devices
            .iter_mut()
            .find(|entry| entry.device.key() == key)
            .ok_or(RegistryError::NotFound)?;
        if entry.state != DeviceState::Failed {
            return Err(RegistryError::IllegalTransition);
        }
        let driver_name = entry.driver.ok_or(RegistryError::NotBound)?;
        entry.state = DeviceState::Matched;
        entry.error = None;
        (entry.device, driver_name)
    };
    let driver = {
        let registry = REGISTRY.lock();
        registry
            .drivers
            .iter()
            .copied()
            .find(|driver| driver.name() == driver_name)
            .ok_or(RegistryError::NoDriver)?
    };
    run_probe_start(key, device, driver)
}

/// Suspend a started device.
pub fn suspend_device(key: DeviceKey) -> Result<DeviceState, RegistryError> {
    let (device, driver) = bound(key, DeviceState::Started)?;
    if let Err(error) = driver.suspend(&device) {
        record_failure(key, error);
        return Err(RegistryError::Driver(error));
    }
    set_state(key, DeviceState::Suspended)?;
    Ok(DeviceState::Suspended)
}

/// Resume a suspended device.
pub fn resume_device(key: DeviceKey) -> Result<DeviceState, RegistryError> {
    let (device, driver) = bound(key, DeviceState::Suspended)?;
    if let Err(error) = driver.resume(&device) {
        record_failure(key, error);
        return Err(RegistryError::Driver(error));
    }
    set_state(key, DeviceState::Started)?;
    Ok(DeviceState::Started)
}

/// Stop a started or suspended device.
pub fn stop_device(key: DeviceKey) -> Result<DeviceState, RegistryError> {
    let (device, driver, state) = {
        let registry = REGISTRY.lock();
        let entry = registry
            .devices
            .iter()
            .find(|entry| entry.device.key() == key)
            .ok_or(RegistryError::NotFound)?;
        if !matches!(entry.state, DeviceState::Started | DeviceState::Suspended) {
            return Err(RegistryError::IllegalTransition);
        }
        let driver_name = entry.driver.ok_or(RegistryError::NotBound)?;
        let driver = registry
            .drivers
            .iter()
            .copied()
            .find(|driver| driver.name() == driver_name)
            .ok_or(RegistryError::NoDriver)?;
        (entry.device, driver, entry.state)
    };
    if let Err(error) = driver.stop(&device) {
        record_failure(key, error);
        return Err(RegistryError::Driver(error));
    }
    if state == DeviceState::Suspended {
        set_state(key, DeviceState::Started)?;
    }
    set_state(key, DeviceState::Stopped)?;
    Ok(DeviceState::Stopped)
}

/// Remove a device. Started devices must be stopped first.
pub fn remove_device(key: DeviceKey) -> Result<(), RegistryError> {
    let (device, driver_name) = {
        let mut registry = REGISTRY.lock();
        let entry = registry
            .devices
            .iter_mut()
            .find(|entry| entry.device.key() == key)
            .ok_or(RegistryError::NotFound)?;
        if !entry.state.can_transition(DeviceState::Removed) {
            return Err(RegistryError::IllegalTransition);
        }
        entry.state = DeviceState::Removed;
        (entry.device, entry.driver)
    };
    let driver = match driver_name {
        Some(name) => {
            let registry = REGISTRY.lock();
            registry
                .drivers
                .iter()
                .copied()
                .find(|driver| driver.name() == name)
        }
        None => None,
    };
    if let Some(driver) = driver {
        driver.remove(&device);
    }
    Ok(())
}

/// Suspend every started device (sleep path). Returns the number suspended.
pub fn suspend_all() -> usize {
    let keys: Vec<DeviceKey> = REGISTRY
        .lock()
        .devices
        .iter()
        .filter(|entry| entry.state == DeviceState::Started)
        .map(|entry| entry.device.key())
        .collect();
    let mut suspended = 0;
    for key in keys {
        if suspend_device(key).is_ok() {
            suspended += 1;
        }
    }
    suspended
}

/// Resume every suspended device. Returns the number resumed.
pub fn resume_all() -> usize {
    let keys: Vec<DeviceKey> = REGISTRY
        .lock()
        .devices
        .iter()
        .filter(|entry| entry.state == DeviceState::Suspended)
        .map(|entry| entry.device.key())
        .collect();
    let mut resumed = 0;
    for key in keys {
        if resume_device(key).is_ok() {
            resumed += 1;
        }
    }
    resumed
}

fn bound(
    key: DeviceKey,
    expected: DeviceState,
) -> Result<(Device, &'static dyn Driver), RegistryError> {
    let registry = REGISTRY.lock();
    let entry = registry
        .devices
        .iter()
        .find(|entry| entry.device.key() == key)
        .ok_or(RegistryError::NotFound)?;
    if entry.state != expected {
        return Err(RegistryError::IllegalTransition);
    }
    let driver_name = entry.driver.ok_or(RegistryError::NotBound)?;
    let driver = registry
        .drivers
        .iter()
        .copied()
        .find(|driver| driver.name() == driver_name)
        .ok_or(RegistryError::NoDriver)?;
    Ok((entry.device, driver))
}

fn set_matched(key: DeviceKey, driver_name: &'static str) -> Result<(), RegistryError> {
    let mut registry = REGISTRY.lock();
    let entry = registry
        .devices
        .iter_mut()
        .find(|entry| entry.device.key() == key)
        .ok_or(RegistryError::NotFound)?;
    if !entry.state.can_transition(DeviceState::Matched) {
        return Err(RegistryError::IllegalTransition);
    }
    entry.state = DeviceState::Matched;
    entry.driver = Some(driver_name);
    entry.error = None;
    Ok(())
}

fn set_state(key: DeviceKey, next: DeviceState) -> Result<(), RegistryError> {
    let mut registry = REGISTRY.lock();
    let entry = registry
        .devices
        .iter_mut()
        .find(|entry| entry.device.key() == key)
        .ok_or(RegistryError::NotFound)?;
    if !entry.state.can_transition(next) {
        return Err(RegistryError::IllegalTransition);
    }
    entry.state = next;
    Ok(())
}

fn record_failure(key: DeviceKey, error: DriverError) {
    let mut registry = REGISTRY.lock();
    if let Some(entry) = registry
        .devices
        .iter_mut()
        .find(|entry| entry.device.key() == key)
    {
        entry.state = DeviceState::Failed;
        entry.error = Some(error);
    }
}

/// Current state of a device.
pub fn state_of(key: DeviceKey) -> Option<DeviceState> {
    REGISTRY
        .lock()
        .devices
        .iter()
        .find(|entry| entry.device.key() == key)
        .map(|entry| entry.state)
}

/// Last lifecycle error recorded for a device.
pub fn error_of(key: DeviceKey) -> Option<DriverError> {
    REGISTRY
        .lock()
        .devices
        .iter()
        .find(|entry| entry.device.key() == key)
        .and_then(|entry| entry.error)
}

/// Iterate over all discovered devices, calling `f` for each.
/// Devices in Removed or Failed state are still iterated.
///
/// Extension point (Phase C) for task list enumeration and device status UI.
///
/// Device identities are snapshotted under the registry lock and the lock is
/// released before `f` runs. `REGISTRY` is a non-reentrant spin lock, so a
/// callback that calls back into the registry (for example `state_of`) would
/// otherwise deadlock; this honours the module contract that callbacks run
/// without the lock held. The snapshot means devices registered *during* the
/// iteration are not visited by this pass.
pub fn for_each_device<F>(mut f: F)
where
    F: FnMut(&Device),
{
    let snapshot: Vec<Device> = {
        let registry = REGISTRY.lock();
        registry.devices.iter().map(|entry| entry.device).collect()
    };
    for device in &snapshot {
        f(device);
    }
}


/// Counts (total, started, failed) for boot inventory.
pub fn device_state_counts() -> (usize, usize, usize) {
    let registry = REGISTRY.lock();
    let mut started = 0usize;
    let mut failed = 0usize;
    for e in &registry.devices {
        if e.state == DeviceState::Started { started += 1; }
        if e.state == DeviceState::Failed { failed += 1; }
    }
    (registry.devices.len(), started, failed)
}