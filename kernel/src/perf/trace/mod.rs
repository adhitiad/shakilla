// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Bounded trace event ring for kernel instrumentation (TASK-17 Phase B).
//!
//! The ring is disabled by default, is runtime-disableable, and records events
//! to a fixed-size array. When capacity is exceeded, events overwrite the oldest
//! entries; the `dropped` count tracks these losses. No untrusted user-mode
//! read path exists; snapshot/dump goes to kernel serial output only.

use super::clock;
use crate::perf::saturating_add;
use core::sync::atomic::{AtomicBool, AtomicU64, Ordering};

pub mod selftest;

/// Trace event kind codes (version 1 schema).
#[repr(u16)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TraceKind {
    /// Boot milestone reached.
    BootMilestone = 1,
    /// Scheduler dispatch (load_thread).
    SchedulerDispatch = 2,
    /// Scheduler preemption/rotation.
    SchedulerPreempt = 3,
    /// Scheduler context switch.
    SchedulerContextSwitch = 4,
    /// User-mode page fault.
    PageFault = 5,
    /// Frame allocator allocation.
    FrameAlloc = 6,
    /// Frame allocator free.
    FrameFree = 7,
    /// Heap allocation.
    HeapAlloc = 8,
    /// Heap free.
    HeapFree = 9,
    /// Self-test marker.
    Selftest = 10,
}

impl TraceKind {
    /// Stable name used in serial output.
    pub const fn name(self) -> &'static str {
        match self {
            TraceKind::BootMilestone => "boot_milestone",
            TraceKind::SchedulerDispatch => "sched_dispatch",
            TraceKind::SchedulerPreempt => "sched_preempt",
            TraceKind::SchedulerContextSwitch => "sched_ctx_switch",
            TraceKind::PageFault => "page_fault",
            TraceKind::FrameAlloc => "frame_alloc",
            TraceKind::FrameFree => "frame_free",
            TraceKind::HeapAlloc => "heap_alloc",
            TraceKind::HeapFree => "heap_free",
            TraceKind::Selftest => "selftest",
        }
    }
}

/// Single trace event (32 bytes, padded for cache alignment if needed).
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub struct TraceEvent {
    /// Monotonic timestamp in nanoseconds.
    pub timestamp_ns: u64,
    /// Event kind code.
    pub kind: u16,
    /// Logical CPU index.
    pub cpu: u16,
    /// Arg0: CPU ID, fault address, etc. (kind-dependent).
    pub arg0: u64,
    /// Arg1: demand-zero flag, frame size, etc. (kind-dependent).
    pub arg1: u64,
}

/// Ring buffer capacity (power of two for efficient wrap).
pub const CAPACITY: usize = 256;

pub(crate) struct RingState {
    events: [TraceEvent; CAPACITY],
    write: usize,
    count: usize,
}

impl RingState {
    const fn new() -> Self {
        Self {
            events: [TraceEvent {
                timestamp_ns: 0,
                kind: 0,
                cpu: 0,
                arg0: 0,
                arg1: 0,
            }; CAPACITY],
            write: 0,
            count: 0,
        }
    }
}

use spin::Mutex;

pub(crate) static RING: Mutex<RingState> = Mutex::new(RingState::new());
pub(crate) static STORED: AtomicU64 = AtomicU64::new(0);
pub(crate) static DROPPED: AtomicU64 = AtomicU64::new(0);

pub(crate) static ENABLED: AtomicBool = AtomicBool::new(false);

/// Enable or disable the trace ring.
#[allow(dead_code)] // API for future use.
pub fn set_enabled(enabled: bool) {
    ENABLED.store(enabled, Ordering::Relaxed);
}

/// Check whether tracing is currently enabled.
pub fn is_enabled() -> bool {
    ENABLED.load(Ordering::Relaxed)
}

/// Record an event to the trace ring.
///
/// Events are dropped when the ring is at capacity or when the ring lock is
/// contended; each dropped event increments the drop counter. The function uses
/// a non-blocking try_lock, so it never spins and is safe to call from any
/// context, including interrupt handlers such as the page-fault handler.
pub fn record(kind: TraceKind, cpu: usize, arg0: u64, arg1: u64) {
    if !is_enabled() {
        return;
    }
    let timestamp = clock::now_ns();
    let event = TraceEvent {
        timestamp_ns: timestamp,
        kind: kind as u16,
        cpu: cpu as u16,
        arg0,
        arg1,
    };
    // Non-blocking acquisition: safe from interrupt context. If another context
    // holds the ring lock, drop this event rather than spinning (deadlock risk
    // when the interrupt preempts the lock holder on the same CPU).
    let mut ring = match RING.try_lock() {
        Some(guard) => guard,
        None => {
            saturating_add(&DROPPED, 1);
            return;
        }
    };
    // SAFETY: events is a fixed-size array, write is the next slot index.
    let write_idx = ring.write;
    ring.events[write_idx] = event;
    ring.write = (ring.write + 1) % CAPACITY;
    if ring.count < CAPACITY {
        ring.count += 1;
    } else {
        saturating_add(&DROPPED, 1);
    }
    saturating_add(&STORED, 1);
}

/// Statistics about the trace ring.
#[derive(Clone, Copy, Debug)]
#[allow(dead_code)] // Fields used in Debug derive expansion.
pub struct Stats {
    /// Current number of events stored (at most CAPACITY).
    pub stored: usize,
    /// Total events recorded since boot (may exceed CAPACITY).
    pub recorded: u64,
    /// Events dropped due to capacity or lock contention.
    pub dropped: u64,
    /// Whether tracing is enabled.
    pub enabled: bool,
}

/// Return the trace ring statistics.
#[allow(dead_code)] // API for future monitoring tools.
pub fn stats() -> Stats {
    let ring = RING.lock();
    Stats {
        stored: ring.count,
        recorded: STORED.load(Ordering::Relaxed),
        dropped: DROPPED.load(Ordering::Relaxed),
        enabled: is_enabled(),
    }
}

/// Return the oldest event index and event for a given sequence number offset
/// from the oldest (for dump verification). Returns `None` when empty.
#[allow(dead_code)] // API for future debugging tools.
pub fn oldest_event() -> Option<TraceEvent> {
    let ring = RING.lock();
    if ring.count == 0 {
        return None;
    }
    let start = if ring.count < CAPACITY { 0 } else { ring.write };
    Some(ring.events[start])
}

/// Return the newest event in the ring.
#[allow(dead_code)] // API for future debugging tools.
pub fn newest_event() -> Option<TraceEvent> {
    let ring = RING.lock();
    if ring.count == 0 {
        return None;
    }
    let newest_index = if ring.write == 0 || ring.count < CAPACITY {
        ring.count - 1
    } else {
        (CAPACITY - 1 + ring.write) % CAPACITY
    };
    Some(ring.events[newest_index])
}

/// Clear the ring and reset counters. Must be called when no concurrent producers.
#[allow(dead_code)] // API for future debugging tools.
pub fn reset() {
    let mut ring = RING.lock();
    *ring = RingState::new();
    STORED.store(0, Ordering::Relaxed);
    DROPPED.store(0, Ordering::Relaxed);
}

/// Dump trace statistics to the serial console.
#[allow(dead_code)] // API called by selftest.
pub fn dump(limit: usize) {
    let stats = stats();
    let max_events = limit.min(16).min(CAPACITY);
    crate::kprintln!(
        "[trace] snapshot enabled={} capacity={} stored={} recorded={} dropped={}",
        stats.enabled,
        CAPACITY,
        stats.stored,
        stats.recorded,
        stats.dropped
    );
    if max_events == 0 {
        return;
    }
    let ring = RING.lock();
    if ring.count == 0 {
        return;
    }
    // Events are in order from oldest to newest within capacity.
    // When full, oldest is at write index; otherwise at 0.
    let start = if ring.count < CAPACITY { 0 } else { ring.write };
    for i in 0..max_events {
        let idx = (start + i) % CAPACITY;
        let event = ring.events[idx];
        if event.timestamp_ns == 0 && event.kind == 0 {
            break;
        }
        crate::kprintln!(
            "[trace] event{} kind={} name={} cpu={} ts={} arg0={:#x} arg1={:#x}",
            i,
            event.kind,
            TraceKind::try_from(event.kind).map(|k| k.name()).unwrap_or("unknown"),
            event.cpu,
            event.timestamp_ns,
            event.arg0,
            event.arg1
        );
    }
}

impl TryFrom<u16> for TraceKind {
    type Error = ();

    fn try_from(value: u16) -> Result<Self, ()> {
        match value {
            1 => Ok(TraceKind::BootMilestone),
            2 => Ok(TraceKind::SchedulerDispatch),
            3 => Ok(TraceKind::SchedulerPreempt),
            4 => Ok(TraceKind::SchedulerContextSwitch),
            5 => Ok(TraceKind::PageFault),
            6 => Ok(TraceKind::FrameAlloc),
            7 => Ok(TraceKind::FrameFree),
            8 => Ok(TraceKind::HeapAlloc),
            9 => Ok(TraceKind::HeapFree),
            10 => Ok(TraceKind::Selftest),
            _ => Err(()),
        }
    }
}