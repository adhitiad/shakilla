// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Intel 82801AA AC'97 audio controller.
//!
//! Two I/O BARs: the mixer (NAM) and the bus-master engine (NABM). PCM out
//! plays from a buffer descriptor list: each 8-byte descriptor is
//! `{ addr: u32, ctl_len: u32 }` where `ctl_len & 0xFFFF` is the length in
//! 16-bit samples and bit 31 marks interrupt-on-completion. One descriptor is
//! used at a time and completion is polled through the PO status register.
//!
//! Reference: AC'97 Component Specification 2.3 and the Intel ICH AC'97
//! programmer's reference; register offsets match QEMU's `hw/audio/ac97.c`.

use crate::arch::{inb, inw, outb, outw};
use crate::drivers::framework::dma::DmaBuffer;
use crate::drivers::framework::driver::DriverError;

// Mixer (NAM) registers.
const MIXER_RESET: u16 = 0x00;
const MIXER_MASTER_VOLUME: u16 = 0x02;
const MIXER_PCM_OUT_VOLUME: u16 = 0x18;
const MIXER_VENDOR_ID1: u16 = 0x7C;

// Bus-master (NABM) registers, PCM out voice at 0x10.
const PO_BDBAR: u16 = 0x10;
const PO_CIV: u16 = 0x14;
const PO_LVI: u16 = 0x15;
const PO_SR: u16 = 0x16;
const PO_CR: u16 = 0x1B;

/// Control register bits.
const CR_RPBM: u8 = 1;
const CR_RR: u8 = 2;
/// Status register bits: buffer completion, last valid buffer, FIFO error.
const SR_BCIS: u16 = 1 << 3;
const SR_LVBCI: u16 = 1 << 2;
const SR_FIFOE: u16 = 1 << 4;
const SR_CLEAR: u16 = SR_BCIS | SR_LVBCI | SR_FIFOE;
/// Descriptor flag: interrupt on completion.
const BD_IOC: u32 = 1 << 31;

/// 50 ms of 16-bit stereo at 48 kHz.
const FRAMES: usize = 4800;
const BYTES_PER_FRAME: usize = 4;
const TONE_BYTES: usize = FRAMES * BYTES_PER_FRAME;
/// Descriptor list reserved at the start of the DMA buffer.
const DESCRIPTOR_BYTES: usize = 32;
const BUFFER_BYTES: usize = DESCRIPTOR_BYTES + TONE_BYTES;
const SAMPLE_RATE: u32 = 48_000;
const TONE_HZ: u32 = 440;
/// Bounded completion wait in spin iterations.
const WAIT_SPINS: u32 = 50_000_000;

/// Sine table, amplitude 8192.
const SINE: [i16; 32] = [
    0, 1598, 3135, 4551, 5793, 6811, 7568, 8035, 8192, 8035, 7568, 6811, 5793, 4551, 3135, 1598,
    0, -1598, -3135, -4551, -5793, -6811, -7568, -8035, -8192, -8035, -7568, -6811, -5793, -4551,
    -3135, -1598,
];

/// One AC'97 controller.
pub struct Ac97 {
    mixer: u16,
    bus_master: u16,
    buffer: DmaBuffer,
}

impl Ac97 {
    /// Reset the codec, unmute the output path and allocate the playback
    /// buffer.
    pub fn new(mixer: u16, bus_master: u16, max_addr: u64) -> Result<Self, DriverError> {
        let buffer = DmaBuffer::new(BUFFER_BYTES, max_addr).map_err(|_| DriverError::DmaFailure)?;
        let mut controller = Self {
            mixer,
            bus_master,
            buffer,
        };
        controller.codec_reset()?;
        controller.unmute();
        Ok(controller)
    }

    /// Codec vendor ID, valid after the reset handshake.
    pub fn codec_id(&self) -> u16 {
        read_mixer(self.mixer, MIXER_VENDOR_ID1)
    }

    fn codec_reset(&mut self) -> Result<(), DriverError> {
        write_mixer(self.mixer, MIXER_RESET, 0);
        // The codec answers 0xFFFF until it is ready.
        for _ in 0..1_000_000 {
            if read_mixer(self.mixer, MIXER_VENDOR_ID1) != 0xFFFF {
                return Ok(());
            }
            core::hint::spin_loop();
        }
        Err(DriverError::Timeout)
    }

    fn unmute(&mut self) {
        write_mixer(self.mixer, MIXER_MASTER_VOLUME, 0x0000);
        write_mixer(self.mixer, MIXER_PCM_OUT_VOLUME, 0x0000);
    }

    /// Play one 50 ms stereo sine descriptor and wait for completion.
    pub fn play_tone(&mut self) -> Result<(), DriverError> {
        fill_tone(self.buffer.as_mut_slice());

        // Reset the bus-master registers first.
        write_bm(self.bus_master, PO_CR, CR_RR);
        write_bm(self.bus_master, PO_CR, 0);

        // Descriptor 0: tone data, length in 16-bit samples, IOC set.
        let samples = (TONE_BYTES / 2) as u32;
        let tone_phys = self.buffer.phys_addr() + DESCRIPTOR_BYTES as u64;
        {
            let descriptor = self.buffer.as_mut_slice();
            descriptor[0..4].copy_from_slice(&(tone_phys as u32).to_le_bytes());
            descriptor[4..8].copy_from_slice(&(samples | BD_IOC).to_le_bytes());
        }

        // The bus-master BAR is granted to this driver and the descriptor
        // lives in DMA memory owned by the controller.
        outl_bm(self.bus_master, PO_BDBAR, self.buffer.phys_addr() as u32);
        write_bm(self.bus_master, PO_LVI, 0);
        write_bm_word(self.bus_master, PO_SR, SR_CLEAR);
        write_bm(self.bus_master, PO_CR, CR_RPBM);

        let mut completed = false;
        let mut failed = false;
        for _ in 0..WAIT_SPINS {
            let status = read_bm_word(self.bus_master, PO_SR);
            if status & SR_FIFOE != 0 {
                failed = true;
                break;
            }
            if status & (SR_BCIS | SR_LVBCI) != 0 {
                completed = true;
                break;
            }
            core::hint::spin_loop();
        }
        let status = read_bm_word(self.bus_master, PO_SR);
        write_bm(self.bus_master, PO_CR, 0);
        write_bm_word(self.bus_master, PO_SR, SR_CLEAR);
        if failed {
            return Err(DriverError::BusError);
        }
        if !completed {
            crate::kprintln!(
                "[audio] timeout: sr={:#06x} civ={}",
                status,
                read_civ(self.bus_master)
            );
            return Err(DriverError::Timeout);
        }
        Ok(())
    }
    /// Stop the PCM out engine and mute the output path.
    pub fn quiesce(&self) {
        write_bm(self.bus_master, PO_CR, 0);
        write_mixer(self.mixer, MIXER_MASTER_VOLUME, 0x8000);
        write_mixer(self.mixer, MIXER_PCM_OUT_VOLUME, 0x8000);
    }
}

/// Fill the tone area with interleaved stereo sine samples.
fn fill_tone(memory: &mut [u8]) {
    let step = ((TONE_HZ as u64 * SINE.len() as u64) << 16) / SAMPLE_RATE as u64;
    let step = step as u32;
    let mut phase = 0u32;
    let mut offset = DESCRIPTOR_BYTES;
    for _ in 0..FRAMES {
        let sample = SINE[((phase >> 16) as usize) % SINE.len()].to_le_bytes();
        // Left and right carry the same sample.
        for _ in 0..2 {
            memory[offset] = sample[0];
            memory[offset + 1] = sample[1];
            offset += 2;
        }
        phase = phase.wrapping_add(step);
    }
}

fn read_mixer(mixer: u16, register: u16) -> u16 {
    // SAFETY: the mixer BAR is granted to this driver.
    unsafe { inw(mixer + register) }
}

fn write_mixer(mixer: u16, register: u16, value: u16) {
    // SAFETY: as `read_mixer`.
    unsafe { outw(mixer + register, value) }
}

fn read_bm_word(bus_master: u16, register: u16) -> u16 {
    // SAFETY: the bus-master BAR is granted to this driver.
    unsafe { inw(bus_master + register) }
}

fn write_bm_word(bus_master: u16, register: u16, value: u16) {
    // SAFETY: as `read_bm_word`.
    unsafe { outw(bus_master + register, value) }
}

fn write_bm(bus_master: u16, register: u16, value: u8) {
    // SAFETY: as `read_bm_word`.
    unsafe { outb(bus_master + register, value) }
}

fn read_civ(bus_master: u16) -> u8 {
    // SAFETY: as `read_bm_word`.
    unsafe { inb(bus_master + PO_CIV) }
}

/// 32-bit write to a bus-master register (BDBAR).
fn outl_bm(bus_master: u16, register: u16, value: u32) {
    // SAFETY: the bus-master BAR is granted to this driver.
    unsafe { crate::arch::outl(bus_master + register, value) }
}
