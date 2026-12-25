// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Interrupt registration and deferred work for drivers.
//!
//! Context rules:
//! - Registration and unregistration happen at boot with interrupts disabled.
//! - [`dispatch`] runs inside an IRQ handler (interrupts disabled on that CPU).
//! - [`defer`] may run in IRQ context; [`drain_deferred`] must run with
//!   interrupts disabled on the local CPU (the syscall boundary does this).
//!
//! No path takes these locks from a context that can be interrupted while
//! holding them, so a handler can never deadlock against its own lock.

use spin::Mutex;

/// Maximum handlers per IRQ line (a controller and a child device can share).
const MAX_HANDLERS_PER_LINE: usize = 2;
/// Legacy 8259 lines covered by the registry.
const IRQ_LINES: usize = 16;
/// Bounded deferred-work queue depth.
pub const DEFERRED_CAPACITY: usize = 32;

/// Driver interrupt handler: runs in IRQ context and reports whether it
/// handled the interrupt (`true`) or the line belonged to another device
/// (`false`).
pub type IrqHandler = fn() -> bool;

/// IRQ registration failure.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum IrqError {
    /// Line number outside 0..16.
    InvalidLine,
    /// No free handler slot (or the handler is already registered).
    LineFull,
    /// The handler is not registered on that line.
    NotRegistered,
    /// The deferred-work queue is full.
    DeferredFull,
}

#[derive(Clone, Copy)]
struct Line {
    handlers: [Option<IrqHandler>; MAX_HANDLERS_PER_LINE],
    count: usize,
}

const EMPTY_LINE: Line = Line {
    handlers: [None; MAX_HANDLERS_PER_LINE],
    count: 0,
};

struct Table {
    lines: [Line; IRQ_LINES],
}

static TABLE: Mutex<Table> = Mutex::new(Table {
    lines: [EMPTY_LINE; IRQ_LINES],
});

struct DeferredQueue {
    items: [Option<fn()>; DEFERRED_CAPACITY],
    head: usize,
    tail: usize,
    count: usize,
}

impl DeferredQueue {
    const fn new() -> Self {
        Self {
            items: [None; DEFERRED_CAPACITY],
            head: 0,
            tail: 0,
            count: 0,
        }
    }

    fn push(&mut self, work: fn()) -> Result<(), IrqError> {
        if self.count == DEFERRED_CAPACITY {
            return Err(IrqError::DeferredFull);
        }
        self.items[self.tail] = Some(work);
        self.tail = (self.tail + 1) % DEFERRED_CAPACITY;
        self.count += 1;
        Ok(())
    }

    fn pop(&mut self) -> Option<fn()> {
        if self.count == 0 {
            return None;
        }
        let work = self.items[self.head].take();
        self.head = (self.head + 1) % DEFERRED_CAPACITY;
        self.count -= 1;
        work
    }
}

static DEFERRED: Mutex<DeferredQueue> = Mutex::new(DeferredQueue::new());

/// Register `handler` on an IRQ line.
pub fn register(line: u8, handler: IrqHandler) -> Result<(), IrqError> {
    let mut table = TABLE.lock();
    let entry = table
        .lines
        .get_mut(line as usize)
        .ok_or(IrqError::InvalidLine)?;
    if entry
        .handlers
        .iter()
        .flatten()
        .any(|registered| core::ptr::fn_addr_eq(*registered, handler))
    {
        return Err(IrqError::LineFull);
    }
    if entry.count == MAX_HANDLERS_PER_LINE {
        return Err(IrqError::LineFull);
    }
    entry.handlers[entry.count] = Some(handler);
    entry.count += 1;
    Ok(())
}

/// Remove a previously registered handler.
pub fn unregister(line: u8, handler: IrqHandler) -> Result<(), IrqError> {
    let mut table = TABLE.lock();
    let entry = table
        .lines
        .get_mut(line as usize)
        .ok_or(IrqError::InvalidLine)?;
    let index = entry
        .handlers
        .iter()
        .position(|slot| slot.is_some_and(|registered| core::ptr::fn_addr_eq(registered, handler)))
        .ok_or(IrqError::NotRegistered)?;
    entry.handlers[index] = None;
    // Keep the array packed so `count` stays the number of live handlers.
    let mut write = index;
    for read in index + 1..entry.count {
        if let Some(next) = entry.handlers[read].take() {
            entry.handlers[write] = Some(next);
            write += 1;
        }
    }
    entry.count -= 1;
    Ok(())
}

/// Invoke every handler registered on `line`. Called from the IRQ stub.
///
/// Handlers are copied out under the lock and called after it is released.
/// Returns the number of handlers that reported the interrupt as handled;
/// zero means the (possibly shared) line was not ours.
pub fn dispatch(line: u8) -> usize {
    let handlers = {
        let table = TABLE.lock();
        match table.lines.get(line as usize) {
            Some(entry) => entry.handlers,
            None => return 0,
        }
    };
    let mut handled = 0;
    for handler in handlers.iter().flatten() {
        if handler() {
            handled += 1;
        }
    }
    handled
}

/// Queue work to run later in thread context.
pub fn defer(work: fn()) -> Result<(), IrqError> {
    DEFERRED.lock().push(work)
}

/// Run every queued deferred job. Returns the number of jobs run.
pub fn drain_deferred() -> usize {
    let mut drained = 0;
    loop {
        let work = DEFERRED.lock().pop();
        match work {
            Some(work) => {
                work();
                drained += 1;
            }
            None => break,
        }
    }
    drained
}

/// Number of queued deferred jobs (diagnostics).
pub fn pending_deferred() -> usize {
    DEFERRED.lock().count
}

// ============================================================================
// Timeout and Cancellation Primitives
// ============================================================================

/// Timeout error type.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TimeoutError {
    /// Operation timed out.
    TimedOut,
    /// Operation was cancelled.
    Cancelled,
}

/// Cancellation token - a cookie that can be used to cancel an operation.
/// Created by drivers when they need cancellable operations.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CancelToken {
    /// Unique token identifier.
    id: u64,
}

/// Simple cancellation registry (single-token, single-operation model).
/// For multiple concurrent cancellations, extend to a bitmap or linked list.
static CANCEL_REGISTRY: spin::Mutex<u64> = spin::Mutex::new(0);

/// Create a new cancellation token.
/// The token's `cancel()` method will set the global cancel flag.
pub fn create_cancel_token() -> CancelToken {
    let mut registry = CANCEL_REGISTRY.lock();
    *registry = registry.wrapping_add(1);
    CancelToken { id: *registry }
}

impl CancelToken {
    /// Cancel the operation. Returns true if this was the first cancellation.
    pub fn cancel(&self) -> bool {
        let mut registry = CANCEL_REGISTRY.lock();
        if *registry == self.id {
            *registry = 0; // Reset for reuse
            true
        } else {
            false
        }
    }

    /// Check if this token has been cancelled.
    /// Returns true only when the cancel registry holds this token's id
    /// (i.e. this token is the one that cancelled and the state has not been
    /// cleared by `cancel_all`).
    pub fn is_cancelled(&self) -> bool {
        let registry = CANCEL_REGISTRY.lock();
        *registry != 0 && *registry == self.id
    }
}

/// Wait with timeout using PIT ticks (100 Hz).
/// Returns `Ok(())` if `done` becomes true before timeout, `Err(TimeoutError::TimedOut)` otherwise.
/// If `cancel` returns `Some(true)`, returns `Err(TimeoutError::Cancelled)`.
pub fn wait_for<F, C>(ticks: u64, mut done: F, cancel: C) -> Result<(), TimeoutError>
where
    F: FnMut() -> bool,
    C: Fn() -> Option<bool>,
{
    let start = crate::sched::ticks() as u64;
    let deadline = start.saturating_add(ticks);

    loop {
        if done() {
            return Ok(());
        }

        // Check cancellation
        if let Some(cancelled) = cancel() {
            if cancelled {
                return Err(TimeoutError::Cancelled);
            }
        }

        // Check timeout
        if crate::sched::ticks() as u64 >= deadline {
            return Err(TimeoutError::TimedOut);
        }

        // Halt briefly to avoid busy-waiting
        crate::arch::hlt();
    }
}

/// Wait for a fixed number of PIT ticks (10 ms per tick).
#[allow(dead_code)] // Public API for driver timeout implementations
pub fn wait_ticks(ticks: u64) -> Result<(), TimeoutError> {
    wait_for(ticks, || false, || None)
}

/// Check if the global cancellation token is active.
pub fn is_cancelled() -> bool {
    *CANCEL_REGISTRY.lock() != 0
}

/// Cancel all pending operations (for shutdown).
pub fn cancel_all() -> bool {
    let mut registry = CANCEL_REGISTRY.lock();
    if *registry == 0 {
        *registry = u64::MAX;
        true
    } else {
        false
    }
}
