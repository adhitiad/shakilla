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

#[repr(C)]
#[derive(Clone, Copy, Default)]
struct CtrlHdr { type_: u32, flags: u32, fence_id: u64, ctx_id: u32, ring_idx: u8, padding: [u8; 3] }

pub struct VirtioGpuDriver;
pub static VIRTIO_GPU_DRIVER: VirtioGpuDriver = VirtioGpuDriver;
static INSTANCE: Mutex<Option<VirtioGpu>> = Mutex::new(None);

struct VirtioGpu { transport: VirtioTransport, queue: VirtQueue, dma: DmaBuffer, scanout_fb: Option<DmaBuffer>, scanout_ready: bool }

impl VirtioGpu {
    fn init(mut transport: VirtioTransport, max_addr: u64) -> Result<Self, DriverError> {
        transport.begin(0, 0).map_err(map_err)?;
        let qsize = transport.queue_max_size(CTRLQ);
        if qsize == 0 || qsize > MAX_QUEUE_SIZE { transport.mark_failed(); return Err(DriverError::Unsupported); }
        let limit = max_addr.min(PFN_ADDRESS_LIMIT);
        let queue = match VirtQueue::new(qsize, limit) { Ok(q) => q, Err(e) => { transport.mark_failed(); return Err(e); } };
        let dma = match DmaBuffer::new(REQ_BYTES, limit) { Ok(d) => d, Err(_) => { transport.mark_failed(); return Err(DriverError::DmaFailure); } };
        transport.setup_queue(CTRLQ, &queue);
        transport.driver_ok();
        Ok(Self { transport, queue, dma, scanout_fb: None, scanout_ready: false })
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

    fn ensure_scanout(&mut self, w: u32, h: u32) -> Result<(), DriverError> {
        let bytes = (w * h * 4) as usize;
        if self.scanout_ready { return Ok(()); }
        let fb = DmaBuffer::new(bytes, PFN_ADDRESS_LIMIT).map_err(|_| DriverError::DmaFailure)?;
        let res_id = 2u32;
        self.write_hdr(CMD_RESOURCE_CREATE_2D);
        self.put_u32(24, res_id); self.put_u32(28, FORMAT_B8G8R8A8_UNORM); self.put_u32(32, w); self.put_u32(36, h);
        if self.send_cmd(40, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-create")); }
        self.write_hdr(CMD_RESOURCE_ATTACH_BACKING);
        self.put_u32(24, res_id); self.put_u32(28, 1);
        self.put_u64(32, fb.phys_addr()); self.put_u32(40, bytes as u32); self.put_u32(44, 0);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-attach")); }
        self.write_hdr(CMD_SET_SCANOUT);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u32(40, 0); self.put_u32(44, res_id);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-scanout")); }
        self.scanout_fb = Some(fb);
        self.scanout_ready = true;
        Ok(())
    }

    fn present_frame(&mut self, w: u32, h: u32, pixels: &[u8]) -> Result<(), DriverError> {
        self.ensure_scanout(w, h)?;
        let bytes = (w * h * 4) as usize;
        let fb = self.scanout_fb.as_mut().ok_or(DriverError::Internal("virtio-gpu-fb"))?;
        let dst = fb.as_mut_slice();
        let n = core::cmp::min(bytes, pixels.len());
        dst[..n].copy_from_slice(&pixels[..n]);
        let res_id = 2u32;
        self.write_hdr(CMD_TRANSFER_TO_HOST_2D);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u64(40, 0); self.put_u32(48, res_id);
        if self.send_cmd(56, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-transfer")); }
        self.write_hdr(CMD_RESOURCE_FLUSH);
        self.put_u32(24, 0); self.put_u32(28, 0); self.put_u32(32, w); self.put_u32(36, h);
        self.put_u32(40, res_id); self.put_u32(44, 0);
        if self.send_cmd(48, 64)? != RESP_OK_NODATA { return Err(DriverError::Internal("virtio-gpu-flush")); }
        Ok(())
    }

    fn scanout_test(&mut self) -> Result<(), DriverError> {
        let (w, h): (u32, u32) = (64, 64);
        let mut pixels = [0u8; 64 * 64 * 4];
        for px in pixels.chunks_exact_mut(4) { px.copy_from_slice(&[0xFF, 0x40, 0x20, 0xFF]); }
        self.present_frame(w, h, &pixels)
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
        crate::kprintln!("VIRTIO_GPU_SCANOUT_OK");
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

/// Returns true when a virtio-gpu device is initialized.
pub fn is_active() -> bool {
    INSTANCE.lock().is_some()
}

pub fn try_present_frame(
    info: crate::drivers::display::contract::SurfaceInfo,
    pixels: &[u8],
) -> Result<bool, crate::drivers::display::contract::DisplayError> {
    let mut guard = INSTANCE.lock();
    let Some(gpu) = guard.as_mut() else { return Ok(false); };
    gpu.present_frame(info.width as u32, info.height as u32, pixels)
        .map(|_| true)
        .map_err(|_| crate::drivers::display::contract::DisplayError::BufferTooSmall)
}

fn map_err(e: super::transport::TransportError) -> DriverError {
    match e {
        super::transport::TransportError::ResetTimeout => DriverError::Timeout,
        super::transport::TransportError::FeatureMissing => DriverError::Unsupported,
        super::transport::TransportError::BadMagic | super::transport::TransportError::BadVersion => DriverError::Unsupported,
    }
}