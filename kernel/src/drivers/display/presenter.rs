// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Software present path: compose layers into a display device and present.
//!
//! The presenter is the end-to-end bridge between the compositor and a
//! [`DisplayDevice`]. It composes into the device surface, then calls
//! [`DisplayDevice::present`] only after a successful compose. No heap
//! allocation happens on this path.

use super::compositor::{self, DamageRect, Layer};
use super::contract::{DisplayDevice, DisplayError};

/// Outcome of a successful present.
#[allow(dead_code)] // Wired by Task 2 (present path self-test/integration).
pub struct PresentResult {
    /// Pixels drawn by composition.
    pub damage: DamageRect,
    /// Whether the device present step was invoked.
    pub presented: bool,
}

/// Compose `layers` into `device` and present the result.
///
/// The device surface is borrowed only for composition; [`DisplayDevice::present`]
/// is called after the surface borrow is released and only when composition
/// succeeds, so a compose error never triggers a present.
#[allow(dead_code)] // Wired by Task 2 (present path self-test/integration).
pub fn present_to_device<D: DisplayDevice>(
    device: &mut D,
    layers: &[Layer<'_>],
) -> Result<PresentResult, DisplayError> {
    let damage = {
        let mut surface = device.surface()?;
        compositor::compose(&mut surface, layers)?
    };
    device.present()?;
    Ok(PresentResult {
        damage,
        presented: true,
    })
}

/// Try to present `layers` to the active boot framebuffer.
///
/// Returns `Ok(false)` when no boot framebuffer is active (explicit fallback).
/// Returns `Ok(true)` after a successful compose + present. The framebuffer lock
/// is held only for the duration of this call.
#[allow(dead_code)] // Wired by Task 2 (present path self-test/integration).
pub fn try_present_boot_framebuffer(layers: &[Layer<'_>]) -> Result<bool, DisplayError> {
    let mut guard = super::bootfb::ACTIVE.lock();
    let Some(device) = guard.as_mut() else {
        return Ok(false);
    };
    present_to_device(device, layers)?;
    Ok(true)
}
