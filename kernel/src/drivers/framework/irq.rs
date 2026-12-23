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
