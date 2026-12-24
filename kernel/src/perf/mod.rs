// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Performance measurement foundation (TASK-17).
//!
//! The measurement contract, schema version 1 and known precision limits are
//! documented in `docs/internal/subsystems/performance.md`. Phase A provides
//! the monotonic clock; Phase B adds bounded per-CPU/global telemetry, a
//! bounded trace ring and their self-tests. The benchmark runner is a later
//! phase and uses these interfaces without changing the clock contract.

pub(crate) mod atomic;
pub mod clock;
pub mod telemetry;
pub mod trace;

pub(crate) use atomic::{saturating_add, saturating_inc};
