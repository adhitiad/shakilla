//! UVC frame consumer: drains frames through the `uvc_take_*` API and feeds
//! the storage and display sinks.
//!
//! Storage keeps captures in the current process's writable in-memory
//! filesystem, cycling through a bounded set of numbered slots. Decoded frames
//! (YUY2 and MJPEG) are stored as uncompressed 24-bit BMP files; formats with
//! no decoder are stored verbatim as `.raw`. A slot reused with a different
//! extension gets its own file, so the filesystem holds at most one file per
//! slot and extension (bounded by `2 * slots`). Display renders the latest
//! decoded RGB frame as an 80x25 VGA text-mode mosaic.

use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;
use spin::Mutex;

use crate::drivers::vga;
use crate::fs::writable::WritableFs;
use crate::usb::uvc_bmp::encode_bmp24;
use crate::usb::uvc_decoder::DecodedFrame;
use crate::usb::uvc_stream::uvc_take_decoded_frame;
use shakilla_abi::CREATE_ALWAYS;

/// Capture files kept before the ring wraps and overwrites the oldest slot.
pub const UVC_CAPTURE_SLOTS: usize = 8;
/// Writable-filesystem directory that receives capture files.
const CAPTURE_PREFIX: &str = "C:/Shakilla/UVC";

/// Result of storing and displaying one frame.
#[derive(Debug, Clone)]
pub struct SavedCapture {
    /// Full Windows path of the saved file.
    pub path: String,
    /// Writable-filesystem index backing the saved file.
    pub index: usize,
    /// Size of the saved file in bytes.
    pub bytes: usize,
    /// True when the decoded frame was drawn to VGA as well.
    pub displayed: bool,
}

/// Counters for a [`UvcFrameConsumer`].
#[derive(Debug, Clone, Copy, Default)]
pub struct UvcConsumerStats {
    pub consumed: u32,
    pub stored: u32,
    pub displayed: u32,
    pub failed: u32,
}

/// Storage and display sink for assembled UVC frames.
pub struct UvcFrameConsumer {
    slots: usize,
    next_slot: usize,
    stats: UvcConsumerStats,
}

impl UvcFrameConsumer {
    /// Create a consumer whose capture ring holds `slots` entries (minimum 1).
    pub const fn new(slots: usize) -> Self {
        Self {
            slots: if slots == 0 { 1 } else { slots },
            next_slot: 0,
            stats: UvcConsumerStats {
                consumed: 0,
                stored: 0,
                displayed: 0,
                failed: 0,
            },
        }
    }

    /// Snapshot of the consumer counters.
    pub fn stats(&self) -> UvcConsumerStats {
        self.stats
    }

    /// Save and display one decoded frame (convenience wrapper used by selftest).
    pub fn consume(
        &mut self,
        writable_fs: &mut WritableFs,
        frame: DecodedFrame,
    ) -> Result<SavedCapture, &'static str> {
        let prepared = self.prepare(frame)?;
        self.commit(writable_fs, prepared)
    }

    /// Reserve the next capture slot and return its path/data/display state.
    fn prepare(&mut self, frame: DecodedFrame) -> Result<PreparedCapture, &'static str> {
        let slot = self.next_slot;
        let (data, extension, rgb) = match frame {
            DecodedFrame::Rgb(rgb) => {
                let bmp = encode_bmp24(rgb.width, rgb.height, &rgb.pixels)?;
                (bmp, "bmp", Some(rgb))
            }
            // Formats without a decoder are preserved verbatim. MJPEG now has
            // a decoder, so only unknown formats reach this arm.
            DecodedFrame::Encoded { data } => (data, "raw", None),
        };

        let path = format!("{}/frame_{:04}.{}", CAPTURE_PREFIX, slot, extension);
        let displayed = if let Some(rgb) = rgb {
            vga::draw_rgb_preview(rgb.width, rgb.height, &rgb.pixels).is_ok()
        } else {
            false
        };
        Ok(PreparedCapture { path, data, displayed })
    }

    fn commit(&mut self, writable_fs: &mut WritableFs, prepared: PreparedCapture) -> Result<SavedCapture, &'static str> {
        let (index, _created) = writable_fs
            .create_or_open(&prepared.path, CREATE_ALWAYS)
            .map_err(|_| "UVC consumer: writable filesystem rejected capture path")?;
        let written = writable_fs.write_at(index, 0, &prepared.data);
        if written != prepared.data.len() {
            self.stats.failed += 1;
            return Err("UVC consumer: capture write was truncated");
        }
        self.stats.consumed += 1;
        self.stats.stored += 1;
        if prepared.displayed {
            self.stats.displayed += 1;
        }
        self.next_slot = (self.next_slot + 1) % self.slots;
        Ok(SavedCapture {
            path: prepared.path,
            index,
            bytes: prepared.data.len(),
            displayed: prepared.displayed,
        })
    }

    fn fail(&mut self) {
        self.stats.failed += 1;
    }
}

/// Capture data prepared outside the process-table lock.
pub struct PreparedCapture {
    path: String,
    data: Vec<u8>,
    displayed: bool,
}

/// Global consumer used by the syscall poll hook.
static CONSUMER: Mutex<UvcFrameConsumer> = Mutex::new(UvcFrameConsumer::new(UVC_CAPTURE_SLOTS));

/// Take one queued frame and do decode/encode/display work outside the process
/// table lock. Returns prepared bytes/path for a later `commit_pending`.
pub fn prepare_pending() -> Option<Result<PreparedCapture, &'static str>> {
    let frame = uvc_take_decoded_frame()?;
    let mut consumer = CONSUMER.lock();
    Some(consumer.prepare(frame))
}

/// Commit a prepared capture into the process writable FS. This is the only
/// step that needs `&mut WritableFs` and should run under the process lock.
pub fn commit_pending(writable_fs: &mut WritableFs, prepared: Result<PreparedCapture, &'static str>) {
    let mut consumer = CONSUMER.lock();
    match prepared {
        Ok(capture) => match consumer.commit(writable_fs, capture) {
            Ok(saved) => {
                if consumer.stats().stored == 1 {
                    crate::kprintln!(
                        "[UVC] Frame stored: {} ({} bytes, displayed={})",
                        saved.path,
                        saved.bytes,
                        saved.displayed
                    );
                }
            }
            Err(error) => {
                if consumer.stats().failed == 1 {
                    crate::kprintln!("[UVC] Consumer error: {}", error);
                }
            }
        },
        Err(error) => {
            consumer.fail();
            if consumer.stats().failed == 1 {
                crate::kprintln!("[UVC] Consumer error: {}", error);
            }
        }
    }
}