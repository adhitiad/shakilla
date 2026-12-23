// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Audio driver family.
//!
//! `ac97` owns the codec/mixer and bus-master registers plus the DMA playback
//! buffer, `driver` adapts it to the framework lifecycle. Input capture,
//! AC'97 2.x variable-rate configuration and a PCM stream API for applications
//! are follow-ups; the tone playback proves the output path end to end.

pub mod ac97;
pub mod driver;

/// Register the audio drivers with the framework registry.
pub fn register() {
    let _ = crate::drivers::framework::registry::register_driver(&driver::AC97_DRIVER);
}
