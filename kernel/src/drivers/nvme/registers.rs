// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! NVMe controller registers and enable/disable sequence.
//!
//! Register offsets follow the NVMe 1.4 specification, figure 3: CAP at
//! 0x00, CC at 0x14, CSTS at 0x1C, AQA/ASQ/ACQ at 0x24/0x28/0x30, and the
//! doorbell array at 0x1000.

use crate::drivers::framework::driver::DriverError;
use crate::memory::frame::phys_to_virt;

pub const REG_CAP: u64 = 0x00;
pub const REG_CC: u64 = 0x14;
pub const REG_CSTS: u64 = 0x1C;
pub const REG_AQA: u64 = 0x24;
pub const REG_ASQ: u64 = 0x28;
pub const REG_ACQ: u64 = 0x30;
pub const DOORBELL_BASE: u64 = 0x1000;

pub const CC_ENABLE: u32 = 1;
/// I/O SQ entry size 2^6 = 64 bytes.
pub const CC_IOSQES: u32 = 6 << 16;
/// I/O CQ entry size 2^4 = 16 bytes.
pub const CC_IOCQES: u32 = 4 << 20;
pub const CSTS_READY: u32 = 1;
pub const CSTS_FATAL: u32 = 1 << 1;

pub fn read32(bar0: u64, offset: u64) -> u32 {
    // SAFETY: `bar0` is the MMIO window granted by the registry; offsets stay
    // inside the controller register space.
    unsafe { core::ptr::read_volatile((phys_to_virt(bar0) + offset) as *const u32) }
}

pub fn write32(bar0: u64, offset: u64, value: u32) {
    // SAFETY: as `read32`; volatile MMIO write.
    unsafe { core::ptr::write_volatile((phys_to_virt(bar0) + offset) as *mut u32, value) }
}

pub fn read64(bar0: u64, offset: u64) -> u64 {
    (read32(bar0, offset) as u64) | ((read32(bar0, offset + 4) as u64) << 32)
}

pub fn write64(bar0: u64, offset: u64, value: u64) {
    write32(bar0, offset, value as u32);
    write32(bar0, offset + 4, (value >> 32) as u32);
}

/// Doorbell stride in bytes: `4 << CAP.DSTRD`.
pub fn doorbell_stride(bar0: u64) -> u64 {
    4 << ((read64(bar0, REG_CAP) >> 32) & 0xF)
}

/// Maximum number of entries per queue: `CAP.MQES + 1`.
pub fn max_queue_entries(bar0: u64) -> u16 {
    ((read64(bar0, REG_CAP) & 0xFFFF) as u16).saturating_add(1)
}

/// Minimum memory page size supported by the controller: `2^(12 + MPSMIN)`.
pub fn min_page_shift(bar0: u64) -> u64 {
    12 + ((read64(bar0, REG_CAP) >> 48) & 0xF)
}

/// Submission queue tail doorbell offset for queue `qid`.
pub fn sq_doorbell(bar0: u64, qid: u16) -> u64 {
    DOORBELL_BASE + 2 * qid as u64 * doorbell_stride(bar0)
}

/// Completion queue head doorbell offset for queue `qid`.
pub fn cq_doorbell(bar0: u64, qid: u16) -> u64 {
    DOORBELL_BASE + (2 * qid as u64 + 1) * doorbell_stride(bar0)
}

/// Disable the controller and wait for it to become not ready.
pub fn disable(bar0: u64) -> Result<(), DriverError> {
    let cc = read32(bar0, REG_CC);
    if cc & CC_ENABLE != 0 {
        write32(bar0, REG_CC, cc & !CC_ENABLE);
    }
    wait_ready(bar0, false)
}

/// Program the admin queues and enable the controller.
pub fn enable(bar0: u64, aqa: u32, asq: u64, acq: u64) -> Result<(), DriverError> {
    write32(bar0, REG_AQA, aqa);
    write64(bar0, REG_ASQ, asq);
    write64(bar0, REG_ACQ, acq);
    write32(bar0, REG_CC, CC_ENABLE | CC_IOSQES | CC_IOCQES);
    wait_ready(bar0, true)?;
    if read32(bar0, REG_CSTS) & CSTS_FATAL != 0 {
        return Err(DriverError::BusError);
    }
    Ok(())
}

fn wait_ready(bar0: u64, ready: bool) -> Result<(), DriverError> {
    for _ in 0..1_000_000 {
        if (read32(bar0, REG_CSTS) & CSTS_READY != 0) == ready {
            return Ok(());
        }
        core::hint::spin_loop();
    }
    Err(DriverError::Timeout)
}
