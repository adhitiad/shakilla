// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Minimal virtio-gpu (2D) driver.
//!
//! Proves transport (legacy PCI / modern PCI MMIO), queue/DMA, lifecycle and a
//! controlq 2D command path (display info + resource/scanout/transfer/flush).

use super::modern_pci::VirtioModernPci;
use super::pci::VirtioPci;
use super::queue::{Buffer, VirtQueue, DESC_F_WRITE};
use super::transport::VirtioTransport;
use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::{Driver, DriverError};
use spin::Mutex;

const VIRTIO_VENDOR: u16 = 0x1AF4;
const VIRTIO_GPU_TRANSITIONAL_ID: u16 = 0x1010;
const VIRTIO_GPU_MODERN_ID: u16 = 0x1050;
const CTRLQ: u16 = 0;
const REQ_BYTES: usize = 4096;
const RESP_OFFSET: usize = 512;
const RESP_BYTES: u32 = 256;
const WAIT_SPINS: u32 = 20_000_000;
const PFN_ADDRESS_LIMIT: u64 = 1 << 44;
const MAX_QUEUE_SIZE: u16 = 256;

const CMD_GET_DISPLAY_INFO: u32 = 0x0100;
const CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const CMD_RESOURCE_FLUSH: u32 = 0x0104;
const CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const CMD_SET_SCANOUT: u32 = 0x0103;
const CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;

const RESP_OK_NODATA: u32 = 0x1100;
const RESP_OK_DISPLAY_INFO: u32 = 0x1101;
const FORMAT_B8G8R8A8_UNORM: u32 = 1;

const TEST_W: u32 = 64;
const TEST_H: u32 = 64;
const TEST_BYTES: usize = (TEST_W * TEST_H * 4) as usize;
const TEST_RESOURCE_ID: u32 = 1;
const TEST_SCANOUT_ID: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtrlHdr {
    type_: u32,
    flags: u32,
    fence_id: u64,
    ctx_id: u32,
    ring_idx: u8,
    padding: [u8; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Rect {
    x: u32,
    y: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ResourceCreate2d {
    hdr: CtrlHdr,
    resource_id: u32,
    format: u32,
    width: u32,
    height: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct MemEntry {
    addr: u64,
    length: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ResourceAttachBacking {
    hdr: CtrlHdr,
    resource_id: u32,
    nr_entries: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct SetScanout {
    hdr: CtrlHdr,
    r: Rect,
    scanout_id: u32,
    resource_id: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct TransferToHost2d {
    hdr: CtrlHdr,
    r: Rect,
    offset: u64,
    resource_id: u32,
    padding: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct ResourceFlush {
    hdr: CtrlHdr,
    r: Rect,
    resource_id: u32,
    padding: u32,
}

pub struct VirtioGpuDriver;
pub static VIRTIO_GPU_DRIVER: VirtioGpuDriver = VirtioGpuDriver;
static INSTANCE: Mutex<Option<VirtioGpu>> = Mutex::new(None);

struct VirtioGpu {
    transport: VirtioTransport,
    queue: VirtQueue,
    dma: DmaBuffer,
}

impl VirtioGpu {
    fn init(mut transport: VirtioTransport, max_addr: u64) -> Result<Self, DriverError> {
        transport.begin(0, 0).map_err(map_err)?;
        let qsize = transport.queue_max_size(CTRLQ);
        if qsize == 0 || qsize > MAX_QUEUE_SIZE {
            transport.mark_failed();
            return Err(DriverError::Unsupported);
        }
        let limit = max_addr.min(PFN_ADDRESS_LIMIT);
        let queue = match VirtQueue::new(qsize, limit) {
            Ok(q) => q,
            Err(e) => {
                transport.mark_failed();
                return Err(e);
            }
        };
        let dma = match DmaBuffer::new(REQ_BYTES, limit) {
            Ok(d) => d,
            Err(_) => {
                transport.mark_failed();
                return Err(DriverError::DmaFailure);
            }
        };
        transport.setup_queue(CTRLQ, &queue);
        transport.driver_ok();
        Ok(Self { transport, queue, dma })
    }

    fn zero_req(&mut self) {
        let buf = self.dma.as_mut_slice();
        for b in buf.iter_mut() {
            *b = 0;
        }
    }

    fn write_at<T: Copy>(&mut self, offset: usize, value: T) -> Result<(), DriverError> {
        let size = core::mem::size_of::<T>();
        let buf = self.dma.as_mut_slice();
        // Fixed command structs must fit in the request region before RESP_OFFSET.
        if offset.checked_add(size).ok_or(DriverError::Internal("gpu-cmd-oob"))? > RESP_OFFSET {
            return Err(DriverError::Internal("gpu-cmd-oob"));
        }
        // SAFETY: `T` is repr(C) plain data; offset+size is within the DMA buffer.
        unsafe {
            core::ptr::write_unaligned(buf.as_mut_ptr().add(offset) as *mut T, value);
        }
        Ok(())
    }

    fn submit(&mut self, req_len: usize, expect: u32, label: &'static str) -> Result<(), DriverError> {
        let phys = self.dma.phys_addr();
        let chain = [
            Buffer { addr: phys, len: req_len as u32, flags: 0 },
            Buffer {
                addr: phys + RESP_OFFSET as u64,
                len: RESP_BYTES,
                flags: DESC_F_WRITE,
            },
        ];
        let head = self.queue.prepare(&chain)?;
        self.queue.publish(head);
        self.transport.notify(CTRLQ);
        let used = self.queue.wait_used(WAIT_SPINS)?;
        if used != head {
            return Err(DriverError::Internal(label));
        }
        let buf = self.dma.as_slice();
        let resp = u32::from_le_bytes([
            buf[RESP_OFFSET],
            buf[RESP_OFFSET + 1],
            buf[RESP_OFFSET + 2],
            buf[RESP_OFFSET + 3],
        ]);
        if resp == expect {
            Ok(())
        } else {
            Err(DriverError::Internal(label))
        }
    }

    fn get_display_info(&mut self) -> Result<(), DriverError> {
        self.zero_req();
        self.write_at(0, CtrlHdr { type_: CMD_GET_DISPLAY_INFO, ..CtrlHdr::default() })?;
        self.submit(core::mem::size_of::<CtrlHdr>(), RESP_OK_DISPLAY_INFO, "gpu-display-info")
    }

    fn run_2d_selftest(&mut self, limit: u64) -> Result<(), DriverError> {
        let mut backing = DmaBuffer::new(TEST_BYTES, limit).map_err(|_| DriverError::DmaFailure)?;
        {
            let pixels = backing.as_mut_slice();
            for i in 0..(TEST_W * TEST_H) as usize {
                let off = i * 4;
                pixels[off] = (i & 0xFF) as u8;
                pixels[off + 1] = ((i >> 2) & 0xFF) as u8;
                pixels[off + 2] = 0x80;
                pixels[off + 3] = 0xFF;
            }
        }

        self.zero_req();
        self.write_at(
            0,
            ResourceCreate2d {
                hdr: CtrlHdr { type_: CMD_RESOURCE_CREATE_2D, ..CtrlHdr::default() },
                resource_id: TEST_RESOURCE_ID,
                format: FORMAT_B8G8R8A8_UNORM,
                width: TEST_W,
                height: TEST_H,
            },
        )?;
        self.submit(core::mem::size_of::<ResourceCreate2d>(), RESP_OK_NODATA, "gpu-create-2d")?;

        self.zero_req();
        self.write_at(
            0,
            ResourceAttachBacking {
                hdr: CtrlHdr { type_: CMD_RESOURCE_ATTACH_BACKING, ..CtrlHdr::default() },
                resource_id: TEST_RESOURCE_ID,
                nr_entries: 1,
            },
        )?;
        self.write_at(
            core::mem::size_of::<ResourceAttachBacking>(),
            MemEntry { addr: backing.phys_addr(), length: TEST_BYTES as u32, padding: 0 },
        )?;
        let attach_len = core::mem::size_of::<ResourceAttachBacking>() + core::mem::size_of::<MemEntry>();
        self.submit(attach_len, RESP_OK_NODATA, "gpu-attach-backing")?;

        let rect = Rect { x: 0, y: 0, width: TEST_W, height: TEST_H };
        self.zero_req();
        self.write_at(
            0,
            SetScanout {
                hdr: CtrlHdr { type_: CMD_SET_SCANOUT, ..CtrlHdr::default() },
                r: rect,
                scanout_id: TEST_SCANOUT_ID,
                resource_id: TEST_RESOURCE_ID,
            },
        )?;
        self.submit(core::mem::size_of::<SetScanout>(), RESP_OK_NODATA, "gpu-set-scanout")?;

        self.zero_req();
        self.write_at(
            0,
            TransferToHost2d {
                hdr: CtrlHdr { type_: CMD_TRANSFER_TO_HOST_2D, ..CtrlHdr::default() },
                r: rect,
                offset: 0,
                resource_id: TEST_RESOURCE_ID,
                padding: 0,
            },
        )?;
        self.submit(core::mem::size_of::<TransferToHost2d>(), RESP_OK_NODATA, "gpu-transfer")?;

        self.zero_req();
        self.write_at(
            0,
            ResourceFlush {
                hdr: CtrlHdr { type_: CMD_RESOURCE_FLUSH, ..CtrlHdr::default() },
                r: rect,
                resource_id: TEST_RESOURCE_ID,
                padding: 0,
            },
        )?;
        self.submit(core::mem::size_of::<ResourceFlush>(), RESP_OK_NODATA, "gpu-flush")
    }
}

impl Driver for VirtioGpuDriver {
    fn name(&self) -> &'static str {
        "virtio-gpu"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciId { vendor: VIRTIO_VENDOR, device: VIRTIO_GPU_TRANSITIONAL_ID })
            || device.matches(&Match::PciId { vendor: VIRTIO_VENDOR, device: VIRTIO_GPU_MODERN_ID })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.io_port_bar(0).is_some() || device.id.pci.is_some() {
            Ok(())
        } else {
            Err(DriverError::Unsupported)
        }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let transport = if let Some((io, _)) = device.io_port_bar(0) {
            VirtioTransport::Pci(VirtioPci::new(io))
        } else {
            VirtioTransport::ModernPci(VirtioModernPci::new(device)?)
        };
        let mut gpu = VirtioGpu::init(transport, max_addr)?;
        if let Err(e) = gpu.get_display_info() {
            crate::kprintln!("VIRTIO_GPU_2D_FAIL {}", e.as_str());
            gpu.transport.mark_failed();
            return Err(e);
        }
        crate::kprintln!("[gpu] virtio-gpu display info ok");
        let limit = max_addr.min(PFN_ADDRESS_LIMIT);
        if let Err(e) = gpu.run_2d_selftest(limit) {
            crate::kprintln!("VIRTIO_GPU_2D_FAIL {}", e.as_str());
            gpu.transport.mark_failed();
            return Err(e);
        }
        *INSTANCE.lock() = Some(gpu);
        crate::kprintln!("VIRTIO_GPU_OK");
        crate::kprintln!("VIRTIO_GPU_2D_OK");
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(mut gpu) = INSTANCE.lock().take() {
            gpu.transport.mark_failed();
        }
        Ok(())
    }

    fn remove(&self, _device: &Device) {
        if let Some(mut gpu) = INSTANCE.lock().take() {
            gpu.transport.mark_failed();
        }
    }
}

fn map_err(e: super::transport::TransportError) -> DriverError {
    match e {
        super::transport::TransportError::ResetTimeout => DriverError::Timeout,
        super::transport::TransportError::FeatureMissing => DriverError::Unsupported,
        super::transport::TransportError::BadMagic | super::transport::TransportError::BadVersion => {
            DriverError::Unsupported
        }
    }
}