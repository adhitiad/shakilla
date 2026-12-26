// SPDX-License-Identifier: MIT
// Copyright (c) 2026 Shakilla contributors
//
// Open-source use is governed by the MIT License (LICENSE-MIT-LEGACY).
// Commercial use of a Shakilla derivative requires a separate Shakilla
// Commercial License (COMMERCIAL_LICENSE.md, currently a draft). The Shakilla
// Community Source License (LICENSE) is a draft and is not yet effective.

//! Frame lifecycle tracking: monotonic frame durations and drop counters.
//!
//! [`FrameTracker`] records presented and dropped frames with a fixed-size
//! sample ring for percentile estimates. No heap allocation is performed.

use super::buffer::SurfaceBuffer;
use super::compositor::{self, Layer};
use super::contract::{DisplayError, PixelFormat, Rect, Rgb, SurfaceInfo};
use crate::perf::clock::now_ns;

/// Number of recent frame durations kept for percentile calculation.
pub const SAMPLE_RING: usize = 32;

/// Snapshot of frame lifecycle counters and timing.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct FrameStats {
    pub frames_presented: u64,
    pub frames_dropped: u64,
    pub last_frame_ns: u64,
    pub max_frame_ns: u64,
    pub total_frame_ns: u64,
    pub p50_frame_ns: u64,
    pub p95_frame_ns: u64,
}

/// Bounded frame timing tracker backed by a fixed sample ring.
pub struct FrameTracker {
    frames_presented: u64,
    frames_dropped: u64,
    last_frame_ns: u64,
    max_frame_ns: u64,
    total_frame_ns: u64,
    begin_ns: Option<u64>,
    samples: [u64; SAMPLE_RING],
    sample_count: usize,
    sample_next: usize,
}

impl FrameTracker {
    /// Create an empty tracker with zeroed counters.
    pub fn new() -> Self {
        Self {
            frames_presented: 0,
            frames_dropped: 0,
            last_frame_ns: 0,
            max_frame_ns: 0,
            total_frame_ns: 0,
            begin_ns: None,
            samples: [0; SAMPLE_RING],
            sample_count: 0,
            sample_next: 0,
        }
    }

    /// Mark the start of a frame using the monotonic clock.
    pub fn begin(&mut self) {
        self.begin_ns = Some(now_ns());
    }

    /// Complete a frame, record its duration, and update counters.
    pub fn present(&mut self) {
        let end_ns = now_ns();
        let Some(start_ns) = self.begin_ns.take() else {
            return;
        };
        let duration_ns = end_ns.saturating_sub(start_ns);
        self.record_duration(duration_ns);
    }

    /// Record a dropped frame.
    pub fn drop_frame(&mut self) {
        self.frames_dropped = self.frames_dropped.saturating_add(1);
        self.begin_ns = None;
    }

    /// Return a snapshot of current counters and percentile estimates.
    pub fn stats(&self) -> FrameStats {
        FrameStats {
            frames_presented: self.frames_presented,
            frames_dropped: self.frames_dropped,
            last_frame_ns: self.last_frame_ns,
            max_frame_ns: self.max_frame_ns,
            total_frame_ns: self.total_frame_ns,
            p50_frame_ns: self.percentile(50),
            p95_frame_ns: self.percentile(95),
        }
    }

    fn record_duration(&mut self, duration_ns: u64) {
        self.frames_presented = self.frames_presented.saturating_add(1);
        self.last_frame_ns = duration_ns;
        if duration_ns > self.max_frame_ns {
            self.max_frame_ns = duration_ns;
        }
        self.total_frame_ns = self.total_frame_ns.saturating_add(duration_ns);
        self.samples[self.sample_next] = duration_ns;
        self.sample_next = (self.sample_next + 1) % SAMPLE_RING;
        if self.sample_count < SAMPLE_RING {
            self.sample_count += 1;
        }
    }

    fn percentile(&self, pct: usize) -> u64 {
        let n = self.sample_count;
        if n == 0 {
            return 0;
        }
        let mut buf = [0u64; SAMPLE_RING];
        let mut i = 0;
        while i < n {
            buf[i] = self.samples[i];
            i += 1;
        }
        let mut i = 1;
        while i < n {
            let key = buf[i];
            let mut j = i;
            while j > 0 && buf[j - 1] > key {
                buf[j] = buf[j - 1];
                j -= 1;
            }
            buf[j] = key;
            i += 1;
        }
        let idx = ((n - 1) * pct) / 100;
        buf[idx]
    }
}

fn fail(reason: &'static str) -> bool {
    crate::kprintln!("GRAPHICS_COMPOSITOR_FAIL {}", reason);
    false
}

pub(super) fn run_selftest() -> bool {
    frame_tracker_counts()
        && frame_tracker_percentiles()
        && frame_tracker_empty()
        && max_layers_rejected()
        && buffer_too_small_rejected()
}

fn frame_tracker_empty() -> bool {
    let tracker = FrameTracker::new();
    let stats = tracker.stats();
    if stats.frames_presented != 0
        || stats.frames_dropped != 0
        || stats.last_frame_ns != 0
        || stats.max_frame_ns != 0
        || stats.total_frame_ns != 0
        || stats.p50_frame_ns != 0
        || stats.p95_frame_ns != 0
    {
        return fail("frame-empty-stats");
    }
    true
}

fn frame_tracker_counts() -> bool {
    let mut tracker = FrameTracker::new();
    tracker.begin();
    tracker.present();
    let after_present = tracker.stats();
    if after_present.frames_presented != 1 || after_present.frames_dropped != 0 {
        return fail("frame-present-count");
    }
    if after_present.max_frame_ns < after_present.last_frame_ns
        || after_present.total_frame_ns < after_present.last_frame_ns
    {
        return fail("frame-present-totals");
    }

    tracker.drop_frame();
    let after_drop = tracker.stats();
    if after_drop.frames_presented != 1 || after_drop.frames_dropped != 1 {
        return fail("frame-drop-count");
    }

    // Present without begin is a no-op.
    tracker.present();
    let after_no_begin = tracker.stats();
    if after_no_begin.frames_presented != 1 {
        return fail("frame-no-begin-present");
    }
    true
}

fn frame_tracker_percentiles() -> bool {
    let mut tracker = FrameTracker::new();
    // Deterministic known samples: 1..=5
    let mut value: u64 = 1;
    while value <= 5 {
        tracker.record_duration(value);
        value += 1;
    }
    let stats = tracker.stats();
    if stats.frames_presented != 5 || stats.last_frame_ns != 5 || stats.max_frame_ns != 5 {
        return fail("frame-known-counters");
    }
    if stats.total_frame_ns != 15 {
        return fail("frame-known-total");
    }
    // n=5, sorted [1,2,3,4,5], p50 idx=(4*50)/100=2 => 3, p95 idx=(4*95)/100=3 => 4
    if stats.p50_frame_ns != 3 {
        return fail("frame-p50");
    }
    if stats.p95_frame_ns != 4 {
        return fail("frame-p95");
    }
    true
}

fn max_layers_rejected() -> bool {
    let mut target = match make_target(2, 2) {
        Ok(buffer) => buffer,
        Err(_) => return fail("max-layers-target"),
    };
    let mut src = match make_target(1, 1) {
        Ok(buffer) => buffer,
        Err(_) => return fail("max-layers-src"),
    };
    if fill_buffer(&mut src, Rgb { r: 1, g: 2, b: 3 }).is_err() {
        return fail("max-layers-fill");
    }
    let layer = Layer {
        info: src.info(),
        bytes: src.as_bytes(),
        src: Rect::new(0, 0, 1, 1),
        dst_x: 0,
        dst_y: 0,
    };
    let layers = [layer; compositor::MAX_LAYERS + 1];
    let mut surface = match target.as_surface() {
        Ok(surface) => surface,
        Err(_) => return fail("max-layers-surface"),
    };
    match compositor::compose(&mut surface, &layers) {
        Err(DisplayError::TooLarge) => true,
        _ => fail("max-layers-reject"),
    }
}

fn buffer_too_small_rejected() -> bool {
    let mut target = match make_target(2, 2) {
        Ok(buffer) => buffer,
        Err(_) => return fail("small-buf-target"),
    };
    let info = SurfaceInfo {
        width: 2,
        height: 2,
        pitch: 8,
        bytes_per_pixel: 4,
        format: PixelFormat::Rgb,
        byte_len: 16,
    };
    let bytes = [0u8; 8];
    let layer = Layer {
        info,
        bytes: &bytes,
        src: Rect::new(0, 0, 1, 1),
        dst_x: 0,
        dst_y: 0,
    };
    let mut surface = match target.as_surface() {
        Ok(surface) => surface,
        Err(_) => return fail("small-buf-surface"),
    };
    match compositor::compose(&mut surface, &[layer]) {
        Err(DisplayError::BufferTooSmall) => true,
        _ => fail("small-buf-reject"),
    }
}

fn make_target(width: usize, height: usize) -> Result<SurfaceBuffer, DisplayError> {
    SurfaceBuffer::new(SurfaceInfo {
        width,
        height,
        pitch: width * 4,
        bytes_per_pixel: 4,
        format: PixelFormat::Rgb,
        byte_len: width * height * 4,
    })
}

fn fill_buffer(buffer: &mut SurfaceBuffer, color: Rgb) -> Result<(), DisplayError> {
    let info = buffer.info();
    let mut surface = buffer.as_surface()?;
    let mut y = 0;
    while y < info.height {
        let mut x = 0;
        while x < info.width {
            surface.put_pixel(x, y, color)?;
            x += 1;
        }
        y += 1;
    }
    Ok(())
}
