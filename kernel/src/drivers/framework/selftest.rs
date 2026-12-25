// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Boot self-test of the driver framework.
//!
//! Exercises matching, the lifecycle state machine, probe/start failure and
//! recovery, suspend/resume/stop/remove, exclusive binding, IRQ registration
//! and dispatch, deferred work and DMA address limits with a mock driver. Runs
//! before any real device is registered, so the mocks cannot disturb a real
//! driver binding.

use super::device::{Device, DeviceState, Match, PciAddress, Resource};
use super::dma::{DmaBuffer, DmaError};
use super::driver::{Driver, DriverError};
use super::irq::{self, IrqError};
use super::registry::{self, RegistryError};
use core::sync::atomic::{AtomicU32, AtomicU8, Ordering};

const MOCK_CLASS: u8 = 0xFF;
const MOCK_SUBCLASS: u8 = 0x15;
const MOCK_VENDOR: u16 = 0x1AF4;
const MOCK_PCI_DEVICE: u16 = 0x1000;
const TEST_IRQ: u8 = 3;

const PROBE_NO_DEVICE: u8 = 0;
const PROBE_UNSUPPORTED: u8 = 1;
const PROBE_OK: u8 = 2;

const START_OK: u8 = 0;
const START_TIMEOUT: u8 = 1;
const START_DMA_FAILURE: u8 = 2;

static PROBES: AtomicU32 = AtomicU32::new(0);
static STARTS: AtomicU32 = AtomicU32::new(0);
static SUSPENDS: AtomicU32 = AtomicU32::new(0);
static RESUMES: AtomicU32 = AtomicU32::new(0);
static STOPS: AtomicU32 = AtomicU32::new(0);
static REMOVES: AtomicU32 = AtomicU32::new(0);
static PROBE_MODE: AtomicU8 = AtomicU8::new(PROBE_NO_DEVICE);
static START_MODE: AtomicU8 = AtomicU8::new(START_OK);
static IRQ_CALLS: AtomicU32 = AtomicU32::new(0);
static DEFERRED_CALLS: AtomicU32 = AtomicU32::new(0);

struct MockDriver;

impl Driver for MockDriver {
    fn name(&self) -> &'static str {
        "selftest-mock"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: MOCK_CLASS,
            subclass: MOCK_SUBCLASS,
            prog_if: None,
        })
    }

    fn probe(&self, _device: &Device) -> Result<(), DriverError> {
        PROBES.fetch_add(1, Ordering::Relaxed);
        match PROBE_MODE.load(Ordering::Relaxed) {
            PROBE_NO_DEVICE => Err(DriverError::NoDevice),
            PROBE_UNSUPPORTED => Err(DriverError::Unsupported),
            _ => Ok(()),
        }
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        STARTS.fetch_add(1, Ordering::Relaxed);
        match START_MODE.load(Ordering::Relaxed) {
            START_TIMEOUT => Err(DriverError::Timeout),
            START_DMA_FAILURE => Err(DriverError::DmaFailure),
            _ => Ok(()),
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        SUSPENDS.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        RESUMES.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        STOPS.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }

    fn remove(&self, _device: &Device) {
        REMOVES.fetch_add(1, Ordering::Relaxed);
    }
}

static MOCK_DRIVER: MockDriver = MockDriver;

/// Second driver that matches everything, used to prove exclusive binding.
struct AnyDriver;

impl Driver for AnyDriver {
    fn name(&self) -> &'static str {
        "selftest-any"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::Any)
    }

    fn probe(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }

    fn start(&self, _device: &Device) -> Result<(), DriverError> {
        Ok(())
    }
}

static ANY_DRIVER: AnyDriver = AnyDriver;

fn mock_device() -> Device {
    Device::pci(
        PciAddress {
            bus: 255,
            device: 31,
            function: 7,
        },
        MOCK_VENDOR,
        MOCK_PCI_DEVICE,
        MOCK_CLASS,
        MOCK_SUBCLASS,
        0,
    )
    .with_resource(Resource::Mmio {
        bar: 0,
        base: 0xFEE0_0000,
        len: 0x1000,
    })
    .with_resource(Resource::Irq(TEST_IRQ))
    .with_resource(Resource::Dma {
        max_addr: 0x1_0000_0000,
    })
}

fn irq_handler() -> bool {
    IRQ_CALLS.fetch_add(1, Ordering::Relaxed);
    true
}

fn deferred_work() {
    DEFERRED_CALLS.fetch_add(1, Ordering::Relaxed);
}

fn check(condition: bool, case: &'static str) -> Result<(), &'static str> {
    if condition {
        Ok(())
    } else {
        Err(case)
    }
}

/// Run the self-test; a failure is a boot failure (the framework is not
/// trustworthy enough to continue).
pub fn run() {
    match run_inner() {
        Ok(()) => crate::kprintln!("DRIVER_MODEL_OK"),
        Err(case) => {
            crate::kprintln!("DRIVER_MODEL_FAIL {}", case);
            crate::init_failed("driver framework self-test failed");
        }
    }
}

fn run_inner() -> Result<(), &'static str> {
    lifecycle()?;
    interrupt_path()?;
    dma_path()?;
    check(timeout_path().is_ok(), "timeout-path")?;
    Ok(())
}

fn lifecycle() -> Result<(), &'static str> {
    let key = mock_device().key();

    // Identity matching: class rule (the driver's rule) and exact PCI ID.
    check(
        mock_device().matches(&Match::PciClass {
            class: MOCK_CLASS,
            subclass: MOCK_SUBCLASS,
            prog_if: None,
        }),
        "match-pci-class",
    )?;
    check(
        mock_device().matches(&Match::PciId {
            vendor: MOCK_VENDOR,
            device: MOCK_PCI_DEVICE,
        }),
        "match-pci-id",
    )?;

    // Discovery and duplicate rejection.
    registry::register_device(mock_device()).map_err(|_| "register-device")?;
    check(
        registry::register_device(mock_device()) == Err(RegistryError::Duplicate),
        "duplicate-device",
    )?;

    // No driver yet.
    check(
        registry::bind_device(key) == Err(RegistryError::NoDriver),
        "no-driver",
    )?;

    // Probe failure leaves the device Failed and never calls start.
    registry::register_driver(&MOCK_DRIVER).map_err(|_| "register-driver")?;
    check(
        registry::bind_device(key) == Err(RegistryError::Driver(DriverError::NoDevice)),
        "probe-failure",
    )?;
    check(
        registry::state_of(key) == Some(DeviceState::Failed),
        "failed-state",
    )?;
    check(
        registry::error_of(key) == Some(DriverError::NoDevice),
        "failed-error",
    )?;
    check(STARTS.load(Ordering::Relaxed) == 0, "start-after-probe-fail")?;

    // Unsupported is propagated and still recoverable.
    PROBE_MODE.store(PROBE_UNSUPPORTED, Ordering::Relaxed);
    check(
        registry::recover_device(key) == Err(RegistryError::Driver(DriverError::Unsupported)),
        "probe-unsupported",
    )?;

    // Start failure (timeout) is recorded and recoverable.
    PROBE_MODE.store(PROBE_OK, Ordering::Relaxed);
    START_MODE.store(START_TIMEOUT, Ordering::Relaxed);
    check(
        registry::recover_device(key) == Err(RegistryError::Driver(DriverError::Timeout)),
        "start-timeout",
    )?;
    check(
        registry::state_of(key) == Some(DeviceState::Failed),
        "timeout-state",
    )?;

    // A DMA allocation failure in start is also a recoverable failure.
    START_MODE.store(START_DMA_FAILURE, Ordering::Relaxed);
    check(
        registry::recover_device(key) == Err(RegistryError::Driver(DriverError::DmaFailure)),
        "start-dma-failure",
    )?;

    // Recovery reaches Started.
    START_MODE.store(START_OK, Ordering::Relaxed);
    check(
        registry::recover_device(key) == Ok(DeviceState::Started),
        "recover",
    )?;

    // Suspend/resume of the whole device set (sleep path) reaches Started again.
    check(registry::suspend_all() == 1, "suspend-all")?;
    check(
        registry::state_of(key) == Some(DeviceState::Suspended),
        "suspend",
    )?;
    check(registry::resume_all() == 1, "resume-all")?;
    check(
        registry::state_of(key) == Some(DeviceState::Started),
        "resume",
    )?;
    check(
        registry::stop_device(key) == Ok(DeviceState::Stopped),
        "stop",
    )?;
    check(
        registry::suspend_device(key) == Err(RegistryError::IllegalTransition),
        "illegal-transition",
    )?;

    // Exclusive binding: a second matching driver cannot bind.
    registry::register_driver(&ANY_DRIVER).map_err(|_| "register-any")?;
    check(
        registry::bind_device(key) == Err(RegistryError::AlreadyBound),
        "exclusive-binding",
    )?;
    registry::unregister_driver("selftest-any").map_err(|_| "unregister-any")?;

    // Removal runs the driver hook.
    registry::remove_device(key).map_err(|_| "remove")?;
    check(
        registry::state_of(key) == Some(DeviceState::Removed),
        "removed-state",
    )?;
    check(REMOVES.load(Ordering::Relaxed) == 1, "remove-hook")?;

    // Re-registration after removal reuses the entry: a lookup by key must
    // never resolve to the stale Removed entry.
    registry::register_device(mock_device()).map_err(|_| "re-register")?;
    check(
        registry::state_of(key) == Some(DeviceState::Discovered),
        "re-register-state",
    )?;
    registry::remove_device(key).map_err(|_| "re-remove")?;
    check(
        registry::state_of(key) == Some(DeviceState::Removed),
        "re-remove-state",
    )?;
    registry::unregister_driver("selftest-mock").map_err(|_| "unregister-mock")?;

    check(SUSPENDS.load(Ordering::Relaxed) == 1, "suspend-hook")?;
    check(RESUMES.load(Ordering::Relaxed) == 1, "resume-hook")?;
    check(STOPS.load(Ordering::Relaxed) == 1, "stop-hook")?;
    Ok(())
}

fn interrupt_path() -> Result<(), &'static str> {
    irq::register(TEST_IRQ, irq_handler).map_err(|_| "irq-register")?;
    check(
        irq::register(TEST_IRQ, irq_handler) == Err(IrqError::LineFull),
        "irq-duplicate",
    )?;
    check(irq::dispatch(TEST_IRQ) == 1, "irq-dispatch-count")?;
    check(IRQ_CALLS.load(Ordering::Relaxed) == 1, "irq-dispatch")?;
    irq::unregister(TEST_IRQ, irq_handler).map_err(|_| "irq-unregister")?;
    check(irq::dispatch(TEST_IRQ) == 0, "irq-after-unregister")?;
    check(
        irq::unregister(TEST_IRQ, irq_handler) == Err(IrqError::NotRegistered),
        "irq-unregister-twice",
    )?;
    check(
        irq::register(16, irq_handler) == Err(IrqError::InvalidLine),
        "irq-invalid-line",
    )?;

    irq::defer(deferred_work).map_err(|_| "defer")?;
    check(irq::pending_deferred() == 1, "defer-count")?;
    check(irq::drain_deferred() == 1, "drain-count")?;
    check(DEFERRED_CALLS.load(Ordering::Relaxed) == 1, "deferred-run")?;
    for _ in 0..irq::DEFERRED_CAPACITY {
        irq::defer(deferred_work).map_err(|_| "defer-fill")?;
    }
    check(
        irq::defer(deferred_work) == Err(IrqError::DeferredFull),
        "defer-overflow",
    )?;
    let _ = irq::drain_deferred();
    Ok(())
}

fn timeout_path() -> Result<(), &'static str> {
    use super::irq::{wait_for, TimeoutError, create_cancel_token};

    // Test: timeout expires (should fail).
    let result = wait_for(2, || false, || None);
    check(result == Err(TimeoutError::TimedOut), "timeout-expired")?;

    // Test: operation completes before timeout (should succeed).
    static COMPLETE_FLAG: AtomicU32 = AtomicU32::new(0);
    COMPLETE_FLAG.store(1, Ordering::Relaxed);
    let result = wait_for(10, || COMPLETE_FLAG.load(Ordering::Relaxed) == 1, || None);
    check(result.is_ok(), "timeout-success")?;

    // Test: cancellation token can cancel operation.
    COMPLETE_FLAG.store(0, Ordering::Relaxed);
    let token = create_cancel_token();
    let cancel_fn = || {
        if token.cancel() { Some(true) } else { None }
    };
    let result = wait_for(100, || false, cancel_fn);
    check(result == Err(TimeoutError::Cancelled), "timeout-cancelled")?;
    check(!token.is_cancelled(), "token-reset")?;

    // No active cancellation.
    check(!irq::is_cancelled(), "not-cancelled")?;

    // cancel_all when registry is 0: marks as cancelled (u64::MAX), returns true.
    check(irq::cancel_all(), "cancel-all-first")?;
    // Now registry = u64::MAX (cancelled); is_cancelled() is true.
    check(irq::is_cancelled(), "cancel-active")?;

    // cancel_all when registry is non-zero: returns false (active token exists).
    check(!irq::cancel_all(), "cancel-all-second")?;
    // Still cancelled.
    check(irq::is_cancelled(), "cancel-still-active")?;

    let _ = irq::drain_deferred();
    crate::kprintln!("IRQ_TIMEOUT_OK");
    Ok(())
}

fn dma_path() -> Result<(), &'static str> {
    let limit = mock_device().dma_limit().unwrap_or(u64::MAX);
    let before = crate::memory::frame::free_frames();
    {
        let mut buffer = DmaBuffer::new(8192, limit).map_err(|_| "dma-alloc")?;
        check(buffer.len() == 8192, "dma-len")?;
        check(!buffer.is_empty(), "dma-nonempty")?;
        check(buffer.phys_addr() & 0xFFF == 0, "dma-align")?;
        check(buffer.phys_addr() + 8192 <= limit, "dma-address-limit")?;
        buffer.as_mut_slice()[0] = 0xAA;
        buffer.as_mut_slice()[8191] = 0x55;
        check(
            buffer.as_slice()[0] == 0xAA && buffer.as_slice()[8191] == 0x55,
            "dma-access",
        )?;
        check(
            crate::memory::frame::free_frames() == before - 2,
            "dma-frames",
        )?;
    }
    check(
        crate::memory::frame::free_frames() == before,
        "dma-free",
    )?;
    check(
        matches!(DmaBuffer::new(0, 0x1_0000_0000), Err(DmaError::Empty)),
        "dma-empty",
    )?;
    // Intentional failure path: frames below 1 MiB are reserved, so no
    // buffer can satisfy a 4 KiB limit. This also increments the allocator's
    // contiguous-failure counter, which the memory diagnostics display.
    check(
        matches!(DmaBuffer::new(4096, 0x1000), Err(DmaError::OutOfMemory)),
        "dma-impossible-limit",
    )?;
    Ok(())
}
