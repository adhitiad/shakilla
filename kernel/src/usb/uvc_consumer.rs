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

    /// Save and display one decoded frame, advancing the capture ring.
    pub fn consume(
        &mut self,
        writable_fs: &mut WritableFs,
        frame: DecodedFrame,
    ) -> Result<SavedCapture, &'static str> {
        match self.store_and_display(writable_fs, frame) {
            Ok(saved) => {
                self.stats.consumed += 1;
                self.stats.stored += 1;
                if saved.displayed {
                    self.stats.displayed += 1;
                }
                self.next_slot = (self.next_slot + 1) % self.slots;
                Ok(saved)
            }
            Err(error) => {
                self.stats.failed += 1;
                Err(error)
            }
        }
    }

    fn store_and_display(
        &self,
        writable_fs: &mut WritableFs,
        frame: DecodedFrame,
    ) -> Result<SavedCapture, &'static str> {
        let (data, extension, rgb) = match frame {
            DecodedFrame::Rgb(rgb) => {
                let bmp = encode_bmp24(rgb.width, rgb.height, &rgb.pixels)?;
                (bmp, "bmp", Some(rgb))
            }
            // Formats without a decoder are preserved verbatim. MJPEG now has
            // a decoder, so only unknown formats reach this arm.
            DecodedFrame::Encoded { data } => (data, "raw", None),
        };

        // `WritableFs::create_or_open` expects the full Windows path; it
        // normalizes it to the internal `UVC/FRAME_NNNN.EXT` key.
        let path = format!(
            "{}/frame_{:04}.{}",
            CAPTURE_PREFIX, self.next_slot, extension
        );
        let (index, _created) = writable_fs
            .create_or_open(&path, CREATE_ALWAYS)
            .map_err(|_| "UVC consumer: writable filesystem rejected capture path")?;
        let written = writable_fs.write_at(index, 0, &data);
        if written != data.len() {
            return Err("UVC consumer: capture write was truncated");
        }

        let displayed = if let Some(rgb) = rgb {
            vga::draw_rgb_preview(rgb.width, rgb.height, &rgb.pixels).is_ok()
        } else {
            false
        };

        Ok(SavedCapture {
            path,
            index,
            bytes: data.len(),
            displayed,
        })
    }
}

/// Global consumer used by the syscall poll hook.
static CONSUMER: Mutex<UvcFrameConsumer> = Mutex::new(UvcFrameConsumer::new(UVC_CAPTURE_SLOTS));

/// Drain every frame queued by `uvc_poll` into `writable_fs` and the VGA
/// preview, logging only the first capture or first error to keep the serial
/// log bounded at video frame rates.
pub fn consume_pending(writable_fs: &mut WritableFs) {
    let mut consumer = CONSUMER.lock();
    while let Some(frame) = uvc_take_decoded_frame() {
        match consumer.consume(writable_fs, frame) {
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
        }
    }
}
