// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! AC'97 audio driver adapter for the driver framework.

use super::ac97::Ac97;
use crate::drivers::framework::device::{Device, Match};
use crate::drivers::framework::driver::{Driver, DriverError};
use spin::Mutex;

const AUDIO_CLASS: u8 = 0x04;
const AUDIO_SUBCLASS: u8 = 0x01;
const AUDIO_PROG_IF: u8 = 0x00;
/// Mixer (NAM) and bus-master (NABM) I/O BARs.
const MIXER_BAR: u8 = 0;
const BUS_MASTER_BAR: u8 = 1;

pub static AC97_DRIVER: Ac97Driver = Ac97Driver;

/// Polled AC'97 driver: one codec, one PCM-out voice.
pub struct Ac97Driver;

static INSTANCE: Mutex<Option<Ac97>> = Mutex::new(None);

impl Driver for Ac97Driver {
    fn name(&self) -> &'static str {
        "ac97"
    }

    fn matches(&self, device: &Device) -> bool {
        device.matches(&Match::PciClass {
            class: AUDIO_CLASS,
            subclass: AUDIO_SUBCLASS,
            prog_if: Some(AUDIO_PROG_IF),
        })
    }

    fn probe(&self, device: &Device) -> Result<(), DriverError> {
        if device.io_port_bar(MIXER_BAR).is_some() && device.io_port_bar(BUS_MASTER_BAR).is_some()
        {
            Ok(())
        } else {
            Err(DriverError::NoDevice)
        }
    }

    fn start(&self, device: &Device) -> Result<(), DriverError> {
        match self.try_start(device) {
            Ok(codec) => {
                crate::kprintln!("AUDIO_OK codec={:#06x}", codec);
                Ok(())
            }
            Err(error) => {
                crate::kprintln!("AUDIO_FAIL {}", error.as_str());
                Err(error)
            }
        }
    }

    fn suspend(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_mut() {
            controller.quiesce();
        }
        Ok(())
    }

    fn resume(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().as_mut() {
            controller.play_tone()?;
        }
        Ok(())
    }

    fn stop(&self, _device: &Device) -> Result<(), DriverError> {
        if let Some(controller) = INSTANCE.lock().take() {
            controller.quiesce();
        }
        Ok(())
    }
}

impl Ac97Driver {
    fn try_start(&self, device: &Device) -> Result<u16, DriverError> {
        if INSTANCE.lock().is_some() {
            return Err(DriverError::ResourceBusy);
        }
        let (mixer, _) = device.io_port_bar(MIXER_BAR).ok_or(DriverError::NoDevice)?;
        let (bus_master, _) = device
            .io_port_bar(BUS_MASTER_BAR)
            .ok_or(DriverError::NoDevice)?;
        let max_addr = device.dma_limit().unwrap_or(u64::MAX);
        let mut controller = Ac97::new(mixer, bus_master, max_addr)?;
        controller.play_tone()?;
        let codec = controller.codec_id();
        *INSTANCE.lock() = Some(controller);
        Ok(codec)
    }
}
