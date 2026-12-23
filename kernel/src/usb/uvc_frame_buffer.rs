//! Bounded ring buffer for assembled UVC frames.
//!
//! The isochronous poll path pushes complete frames here; consumers pop them
//! at their own pace. When the buffer is full the oldest frame is dropped and
//! counted, so producers never block or grow memory without bound.

#![allow(dead_code)] // Structs for TASK-15 driver framework

use alloc::vec::Vec;

use crate::usb::uvc_payload::UvcFrame;

/// Fixed-capacity FIFO of assembled frames.
pub struct UvcFrameBuffer {
    slots: Vec<Option<UvcFrame>>,
    head: usize,
    len: usize,
    dropped: u32,
}

impl UvcFrameBuffer {
    /// Create a buffer holding at most `capacity` frames (minimum 1).
    pub fn new(capacity: usize) -> Self {
        let capacity = capacity.max(1);
        let mut slots = Vec::with_capacity(capacity);
        for _ in 0..capacity {
            slots.push(None);
        }
        Self {
            slots,
            head: 0,
            len: 0,
            dropped: 0,
        }
    }

    pub fn capacity(&self) -> usize {
        self.slots.len()
    }

    pub fn len(&self) -> usize {
        self.len
    }

    pub fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Number of frames dropped because the buffer was full.
    pub fn dropped(&self) -> u32 {
        self.dropped
    }

    /// Push a frame, overwriting the oldest one when the buffer is full.
    pub fn push(&mut self, frame: UvcFrame) {
        let capacity = self.slots.len();
        if self.len == capacity {
            // Full: the oldest entry sits at `head`. Replace it with the new
            // frame and advance `head` so the next pop returns the second
            // oldest, preserving FIFO order.
            self.slots[self.head] = Some(frame);
            self.head = (self.head + 1) % capacity;
            self.dropped += 1;
            return;
        }
        let index = (self.head + self.len) % capacity;
        self.slots[index] = Some(frame);
        self.len += 1;
    }

    /// Pop the oldest frame.
    pub fn pop(&mut self) -> Option<UvcFrame> {
        if self.len == 0 {
            return None;
        }
        let frame = self.slots[self.head].take();
        self.head = (self.head + 1) % self.slots.len();
        self.len -= 1;
        frame
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn frame(byte: u8) -> UvcFrame {
        UvcFrame {
            data: alloc::vec![byte],
            fid: false,
            pts: None,
        }
    }

    #[test]
    fn preserves_fifo_order() {
        let mut buffer = UvcFrameBuffer::new(2);
        buffer.push(frame(1));
        buffer.push(frame(2));
        assert_eq!(buffer.len(), 2);

        match buffer.pop() {
            Some(f) => assert_eq!(f.data.as_slice(), [1u8]),
            None => panic!("expected first frame"),
        }
        match buffer.pop() {
            Some(f) => assert_eq!(f.data.as_slice(), [2u8]),
            None => panic!("expected second frame"),
        }
        assert!(buffer.pop().is_none());
    }

    #[test]
    fn drops_oldest_when_full() {
        let mut buffer = UvcFrameBuffer::new(2);
        buffer.push(frame(1));
        buffer.push(frame(2));
        buffer.push(frame(3));
        assert_eq!(buffer.len(), 2);
        assert_eq!(buffer.dropped(), 1);

        match buffer.pop() {
            Some(f) => assert_eq!(f.data.as_slice(), [2u8]),
            None => panic!("expected frame 2"),
        }
        match buffer.pop() {
            Some(f) => assert_eq!(f.data.as_slice(), [3u8]),
            None => panic!("expected frame 3"),
        }
    }
}
