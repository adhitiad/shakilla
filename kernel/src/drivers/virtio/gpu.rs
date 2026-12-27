// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Minimal virtio-gpu 2D driver: controlq, display info, and scanout.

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
const WAIT_SPINS: u32 = 20_000_000;
const PFN_ADDRESS_LIMIT: u64 = 1 << 44;
const MAX_QUEUE_SIZE: u16 = 256;

const CMD_GET_DISPLAY_INFO: u32 = 0x0100;
const CMD_RESOURCE_CREATE_2D: u32 = 0x0101;
const CMD_SET_SCANOUT: u32 = 0x0103;
const CMD_RESOURCE_FLUSH: u32 = 0x0104;
const CMD_TRANSFER_TO_HOST_2D: u32 = 0x0105;
const CMD_RESOURCE_ATTACH_BACKING: u32 = 0x0106;
const RESP_OK_NODATA: u32 = 0x1100;
const RESP_OK_DISPLAY_INFO: u32 = 0x1101;
const FORMAT_B8G8R8A8_UNORM: u32 = 1;

const SCANOUT_W: u32 = 64;
const SCANOUT_H: u32 = 64;
const SCANOUT_BYTES: usize = (SCANOUT_W * SCANOUT_H * 4) as usize;
const SCANOUT_RESOURCE_ID: u32 = 1;
const SCANOUT_ID: u32 = 0;

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtrlHdr { type_: u32, flags: u32, fence_id: u64, ctx_id: u32, ring_idx: u8, padding: [u8; 3] }

pub struct VirtioGpuDriver;
pub static VIRTIO_GPU_DRIVER: VirtioGpuDriver = VirtioGpuDriver;
static INSTANCE: Mutex<Option<VirtioGpu>> = Mutex::new(None);

struct VirtioGpu {
    transport: VirtioTransport,
    queue: VirtQueue,
    dma: DmaBuffer,
    backing: DmaBuffer,
}

impl VirtioGpu {
    fn init(mut transport: VirtioTransport, max_addr: u64) -> Result<Self, DriverError> {
        transport.begin(0, 0).map_err(map_err)?;
        let qsize = transport.queue_max_size(CTRLQ);
        if qsize == 0 || qsize > MAX_QUEUE_SIZE { transport.mark_failed(); return Err(DriverError::Unsupported); }
        let limit = max_addr.min(PFN_ADDRESS_LIMIT);
        let queue = match VirtQueue::new(qsize, limit) { Ok(q) => q, Err(e) => { transport.mark_failed(); return Err(e); } };
        let dma = match DmaBuffer::new(REQ_BYTES, limit) { Ok(d) => d, Err(_) => { transport.mark_failed(); return Err(DriverError::DmaFailure); } };
        let backing = match DmaBuffer::new(SCANOUT_BYTES, limit) { Ok(d) => d, Err(_) => { transport.mark_failed(); return Err(DriverError::DmaFailure); } };
        transport.setup_queue(CTRLQ, &queue);
        transport.driver_ok();
        Ok(Self { transport, queue, dma, backing })
    }

    fn send_cmd(&mut self, req_len: u32, resp_len: u32) -> Result<u32, DriverError> {
        let phys = self.dma.phys_addr();
        let chain = [Buffer { addr: phys, len: req_len, flags: 0 }, Buffer { addr: phys + RESP_OFFSET as u64, len: resp_len, flags: DESC_F_WRITE }];
        let head = self.queue.prepare(&chain)?;
        self.queue.publish(head);
        self.transport.notify(CTRLQ);
        let used = self.queue.wait_used(WAIT_SPINS)?;
        if used != head { return Err(DriverError::Internal("virtio-gpu-used-id")); }
        let buf = self.dma.as_slice();
        Ok(u32::from_le_bytes([buf[RESP_OFFSET], buf[RESP_OFFSET + 1], buf[RESP_OFFSET + 2], buf[RESP_OFFSET + 3]]))
    }

    fn write_hdr(&mut self, type_: u32) {
        let buf = self.dma.as_mut_slice();
        for b in buf.iter_mut() { *b = 0; }
        let hdr = CtrlHdr { type_, ..CtrlHdr::default() };
        unsafe { core::ptr::write_unaligned(buf.as_mut_ptr() as *mut CtrlHdr, hdr); }
    }

    fn put_u32(&mut self, off: usize, v: u32) { let b = self.dma.as_mut_slice(); b[off..off + 4].copy_from_slice(&v.to_le_bytes()); }
    fn put_u64(&mut self, off: usize, v: u64) { let b = self.dma.as_mut_slice(); b[off..off + 8].copy_from_slice(&v.to_le_bytes()); }

    fn get_display_info(&mut self) -> Result<u32, DriverError> {
        self.write_hdr(CMD_GET_DISPLAY_INFO);
        let resp = self.send_cmd(core::mem::size_of::<CtrlHdr>() as u32, 256)?;
        if resp == RESP_OK_DISPLAY_INFO { Ok(resp) } else { Err(DriverError::Internal("virtio-gpu-resp")) }
    }

    fn setup_scanout(&mut self) -> Result<(), DriverError> {
        let (w, h) = (SCANOUT_W, SCANOUT_H);
        let bytes = SCANOUT_BYTES as u32;
        self.write_hdr(CMD_RESOURCE_CREATE_2D);
        self.put_u32(24, SCANOUT_RESOURCE_ID); self.put_u32(28, FORMAT_B8G8R8A8_UNORM);
        self.put_u32(32, w); self.put_u32(36, h);
        if self.send_cmd(40, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-create")); }

        self.write_hdr(CMD_RESOURCE_ATTACH_BACKING);
        self.put_u32(24, SCANOUT_RESOURCE_ID); self.put_u32(28, 1);
        self.put_u64(32, self.backing.phys_addr()); self.put_u32(40, bytes); self.put_u32(44, 0);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-attach")); }

        self.write_hdr(CMD_SET_SCANOUT);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u32(40, SCANOUT_ID); self.put_u32(44, SCANOUT_RESOURCE_ID);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-scanout")); }
        Ok(())
    }

    fn transfer_and_flush(&mut self) -> Result<(), DriverError> {
        let (w, h) = (SCANOUT_W, SCANOUT_H);
        self.write_hdr(CMD_TRANSFER_TO_HOST_2D);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u64(40, 0); self.put_u32(48, SCANOUT_RESOURCE_ID);
        if self.send_cmd(56, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-transfer")); }

        self.write_hdr(CMD_RESOURCE_FLUSH);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u32(40, SCANOUT_RESOURCE_ID); self.put_u32(44, 0);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-flush")); }
        Ok(())
    }

    fn scanout_test(&mut self) -> Result<(), DriverError> {
        // Fill with a deterministic B8G8R8A8 pattern as a real 2D self-test.
        let pixels = self.backing.as_mut_slice();
        for px in pixels.chunks_exact_mut(4) { px.copy_from_slice(&[0xFF, 0x40, 0x20, 0xFF]); }
        self.setup_scanout()?;
        self.transfer_and_flush()
    }

    fn present_frame(
        &mut self,
        info: crate::drivers::display::contract::SurfaceInfo,
        bytes: &[u8],
    ) -> Result<(), DriverError> {
        info.validate().map_err(|_| DriverError::Internal("gpu-invalid-input"))?;
        if bytes.len() < info.byte_len { return Err(DriverError::Internal("gpu-invalid-input")); }
        let min_bpp = match info.format {
            crate::drivers::display::contract::PixelFormat::Rgb
            | crate::drivers::display::contract::PixelFormat::Bgr => 3,
            crate::drivers::display::contract::PixelFormat::Gray => 1,
        };
        if info.bytes_per_pixel < min_bpp { return Err(DriverError::Internal("gpu-invalid-input")); }
        let dst = self.backing.as_mut_slice();
        for b in dst.iter_mut() { *b = 0; }
        let copy_w = core::cmp::min(info.width, SCANOUT_W as usize);
        let copy_h = core::cmp::min(info.height, SCANOUT_H as usize);
        for y in 0..copy_h {
            let src_row = y.checked_mul(info.pitch).ok_or(DriverError::Internal("gpu-invalid-input"))?;
            let dst_row = y * (SCANOUT_W as usize) * 4;
            for x in 0..copy_w {
                let si = src_row
                    .checked_add(x.checked_mul(info.bytes_per_pixel).ok_or(DriverError::Internal("gpu-invalid-input"))?)
                    .ok_or(DriverError::Internal("gpu-invalid-input"))?;
                let di = dst_row + x * 4;
                if si + info.bytes_per_pixel > bytes.len() || di + 4 > dst.len() {
                    return Err(DriverError::Internal("gpu-invalid-input"));
                }
                let (r, g, b) = match info.format {
                    crate::drivers::display::contract::PixelFormat::Rgb => (bytes[si], bytes[si + 1], bytes[si + 2]),
                    crate::drivers::display::contract::PixelFormat::Bgr => (bytes[si + 2], bytes[si + 1], bytes[si]),
                    crate::drivers::display::contract::PixelFormat::Gray => { let v = bytes[si]; (v, v, v) }
                };
                // Virtio-gpu B8G8R8A8_UNORM byte order: B, G, R, A.
                dst[di] = b; dst[di + 1] = g; dst[di + 2] = r; dst[di + 3] = 0xFF;
            }
        }
        self.transfer_and_flush()
    }
}

impl Driver for VirtioGpuDriver {
    fn name(&self) -> &'static str { "virtio-gpu" }
    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciId { vendor: VIRTIO_VENDOR, device: VIRTIO_GPU_TRANSITIONAL_ID })
            || device.matches(&Match::PciId { vendor: VIRTIO_VENDOR, device: VIRTIO_GPU_MODERN_ID })
    }
    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.io_port_bar(0).is_some() || device.id.pci.is_some() { Ok(()) } else { Err(DriverError::Unsupported) }
    }
    fn start(&self, device: &Device) -> Result<(), DriverError> {
        if INSTANCE.lock().is_some() { return Err(DriverError::ResourceBusy); }
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let transport = if let Some((io, _)) = device.io_port_bar(0) { VirtioTransport::Pci(VirtioPci::new(io)) }
        else { VirtioTransport::ModernPci(VirtioModernPci::new(device)?) };
        let mut gpu = VirtioGpu::init(transport, max_addr)?;
        let _ = gpu.get_display_info()?;
        crate::kprintln!("[gpu] virtio-gpu display info ok resp={:#x}", RESP_OK_DISPLAY_INFO);
        gpu.scanout_test()?;
        crate::kprintln!("VIRTIO_GPU_2D_OK");
        *INSTANCE.lock() = Some(gpu);
        crate::kprintln!("VIRTIO_GPU_OK");
        Ok(())
    }
    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(mut gpu) = INSTANCE.lock().take() { gpu.transport.mark_failed(); }
        Ok(())
    }
    fn remove(&self, _device: &Device) {
        if let Some(mut gpu) = INSTANCE.lock().take() { gpu.transport.mark_failed(); }
    }
}

/// Present a composed frame to the virtio-gpu 2D scanout.
///
/// Returns `Ok(false)` when no virtio-gpu device is active.
pub fn try_present_frame(
    info: crate::drivers::display::contract::SurfaceInfo,
    bytes: &[u8],
) -> Result<bool, crate::drivers::display::contract::DisplayError> {
    let mut guard = INSTANCE.lock();
    let Some(gpu) = guard.as_mut() else {
        return Ok(false);
    };
    match gpu.present_frame(info, bytes) {
        Ok(()) => Ok(true),
        Err(DriverError::Internal("gpu-invalid-input")) => Err(crate::drivers::display::contract::DisplayError::BufferTooSmall),
        Err(_) => Err(crate::drivers::display::contract::DisplayError::SelfTestFailed),
    }
}

fn map_err(e: super::transport::TransportError) -> DriverError {
    match e {
        super::transport::TransportError::ResetTimeout => DriverError::Timeout,
        super::transport::TransportError::FeatureMissing => DriverError::Unsupported,
        super::transport::TransportError::BadMagic | super::transport::TransportError::BadVersion => DriverError::Unsupported,
    }
}