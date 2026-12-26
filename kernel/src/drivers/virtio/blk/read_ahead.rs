// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Small sequential read-ahead cache for virtio-blk sync reads.
//!
//! Bounded, single-owner (protected by the VirtioBlk mutex). No write-back:
//! writes invalidate/update the cached sector only. Prefetch is best-effort
//! and stops on the first device error.

use core::sync::atomic::{AtomicBool, Ordering};

pub(super) const CACHE_SLOTS: usize = 8;
pub(super) const PREFETCH_SECTORS: u64 = 4;
const SEQ_WINDOW: u8 = 2;

static ENABLED: AtomicBool = AtomicBool::new(true);

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ReadAheadStats {
    pub hits: u64,
    pub misses: u64,
    pub prefetch_issued: u64,
    pub prefetch_used: u64,
    pub prefetch_wasted: u64,
}

#[derive(Clone, Copy)]
struct Slot {
    lba: u64,
    valid: bool,
    prefetched: bool,
    used: bool,
    data: [u8; super::SECTOR_SIZE],
}

impl Slot {
    const fn empty() -> Self {
        Self {
            lba: 0,
            valid: false,
            prefetched: false,
            used: false,
            data: [0u8; super::SECTOR_SIZE],
        }
    }
}

pub(super) struct ReadAhead {
    slots: [Slot; CACHE_SLOTS],
    next_victim: usize,
    last_lba: u64,
    seq_count: u8,
    have_last: bool,
    pub(super) stats: ReadAheadStats,
}

impl ReadAhead {
    pub(super) const fn new() -> Self {
        Self {
            slots: [Slot::empty(); CACHE_SLOTS],
            next_victim: 0,
            last_lba: 0,
            seq_count: 0,
            have_last: false,
            stats: ReadAheadStats {
                hits: 0,
                misses: 0,
                prefetch_issued: 0,
                prefetch_used: 0,
                prefetch_wasted: 0,
            },
        }
    }

    pub(super) fn enabled() -> bool {
        ENABLED.load(Ordering::Relaxed)
    }

    pub(super) fn set_enabled(enabled: bool) {
        ENABLED.store(enabled, Ordering::Relaxed);
    }

    fn find(&self, lba: u64) -> Option<usize> {
        self.slots.iter().position(|s| s.valid && s.lba == lba)
    }

    fn slot_for_insert(&mut self, lba: u64) -> usize {
        if let Some(index) = self.find(lba) {
            return index;
        }
        if let Some(index) = self.slots.iter().position(|s| !s.valid) {
            return index;
        }
        let victim = self.next_victim % CACHE_SLOTS;
        self.next_victim = (self.next_victim + 1) % CACHE_SLOTS;
        let slot = self.slots[victim];
        if slot.valid && slot.prefetched && !slot.used {
            self.stats.prefetch_wasted = self.stats.prefetch_wasted.saturating_add(1);
        }
        victim
    }

    pub(super) fn insert(&mut self, lba: u64, data: &[u8; super::SECTOR_SIZE], prefetched: bool) {
        let index = self.slot_for_insert(lba);
        let used = self.slots[index].valid && self.slots[index].used;
        self.slots[index] = Slot {
            lba,
            valid: true,
            prefetched,
            used: used && !prefetched,
            data: *data,
        };
    }

    pub(super) fn invalidate(&mut self, lba: u64) {
        if let Some(index) = self.find(lba) {
            let slot = self.slots[index];
            if slot.prefetched && !slot.used {
                self.stats.prefetch_wasted = self.stats.prefetch_wasted.saturating_add(1);
            }
            self.slots[index] = Slot::empty();
        }
    }

    pub(super) fn try_read(&mut self, lba: u64) -> Option<[u8; super::SECTOR_SIZE]> {
        let index = self.find(lba)?;
        let slot = &mut self.slots[index];
        if slot.prefetched && !slot.used {
            self.stats.prefetch_used = self.stats.prefetch_used.saturating_add(1);
        }
        slot.used = true;
        self.stats.hits = self.stats.hits.saturating_add(1);
        Some(slot.data)
    }

    pub(super) fn note_miss(&mut self) {
        self.stats.misses = self.stats.misses.saturating_add(1);
    }

    pub(super) fn note_sequential(&mut self, lba: u64) -> bool {
        let sequential = self.have_last && lba == self.last_lba.saturating_add(1);
        self.seq_count = if sequential {
            self.seq_count.saturating_add(1).min(SEQ_WINDOW)
        } else {
            1
        };
        self.last_lba = lba;
        self.have_last = true;
        self.seq_count >= SEQ_WINDOW
    }

    pub(super) fn should_prefetch(&self, lba: u64, capacity: u64) -> bool {
        Self::enabled() && lba < capacity && self.find(lba).is_none()
    }
}
