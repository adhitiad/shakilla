# Drivers

## COM1 serial (`console.rs`)

- Port `0x3F8`, 115200 baud, 8N1, FIFO enabled, polled transmitter.
- `\n` is translated to `\r\n`.
- Only output is used today; there is no serial input path.

## Interrupt controller and timer (`arch/interrupts.rs`)

- 8259 PIC remapped to vectors `0x20..0x2F`.
- IRQ0: PIT at 100 Hz increments `interrupts::TICKS`; used for
  `NtDelayExecution`, `NtQueryPerformanceCounter` and scheduler quanta.
- IRQ1: keyboard (see below).
- All other IRQs stay masked.

## Console input (`input.rs`, `syscalls/io.rs`)

- PS/2 keyboard: IRQ1 reads port `0x60`, translates set-1 make codes into bytes
  in a 256-byte ring buffer. US layout with Shift/Caps Lock. Implemented but
  not verified end-to-end via QEMU monitor `sendkey` (see verification gap
  below).
- COM2 serial input (`read_com2_byte` at port 0x2F8): polled line status
  register and receive data register. Used by `NtReadFile` on stdin
  (`HANDLE_STDIN`). The automated QEMU test feeds bytes through a TCP chardev
  socket attached to COM2 (`-chardev
  socket,host=127.0.0.1,port=45458,server=on,wait=off,id=charstdin` plus
  `-serial chardev:charstdin`, identical on the native and WSL paths; see
  `xtask/src/qemu/stdin.rs`), which is more reliable than monitor `sendkey`
  under `-display none`.
- `NtReadFile` on stdin blocks until the requested bytes are available,
  halting with interrupts enabled so the PIT tick keeps running.

**Verification gap:** PS/2 keyboard IRQ delivery via QEMU monitor `sendkey`
has not been observed by the guest. COM2 input via TCP socket is verified
end-to-end (`STDIN_OK` marker) under both BIOS and UEFI after COM2 UART
initialization was added to `input::init()`.

## VGA text mode (`drivers/vga.rs`)

- 80x25 text buffer at physical `0xB8000`, accessed through the kernel direct
  map; `init` clears the screen and resets the cursor to `(0, 0)`.
- `draw_rgb_preview` downscales any RGB24 frame (upscaling small frames) into an
  80x25 mosaic of space cells whose background is the nearest CGA 16-colour
  palette entry to the source region's average colour.
- `cell_attribute` reads a cell's attribute byte for the boot self-test. There
  is no graphics framebuffer driver and preview does not move the text cursor.

## UVC streaming negotiation (`usb/uvc_negotiate.rs`, `usb/uvc_stream.rs`)

- `uvc_start_stream()` proposes the first advertised format/frame/default
  interval via `VS_PROBE_CONTROL` (`SET_CUR` then `GET_CUR`), then commits the
  device's exact probe answer via `SET_CUR` to `VS_COMMIT_CONTROL`.
- The control payload is 26 bytes for UVC 1.0, 34 bytes for UVC 1.1-1.4 and
  48 bytes for UVC 1.5+ (`bcdUVC` thresholds `0x0110` and `0x0150`). UVC 1.5
  extension bytes 34..48 are zeroed on SET_CUR and ignored on GET_CUR. Requests
  are class interface transfers (`0xA1` GET, `0x21` SET) with the control
  selector in `wValue[15:8]`.
- Probe/commit runs before entering the streaming alternate setting. The
  answer is validated against advertised format/frame indices and nonzero
  interval, max video frame size and max payload transfer size; failure aborts
  stream start. Negotiated sizes bound the frame assembler and isochronous
  packet size.
- Boot self-test (`usb/uvc_negotiate_selftest.rs`) exercises both control
  layouts and the full SET_CUR/GET_CUR/SET_CUR sequence through a mock
  transfer, including commit-payload equality and rejection paths. QEMU has
  no physical UVC camera, so hardware negotiation is not yet verified.

## Baseline JPEG / MJPEG decode (`usb/jpeg/`)

- MJPEG frames are decoded by a baseline JPEG decoder: SOI/DQT/DHT/SOF0/DRI/SOS
  parsing, canonical Huffman decode with `0xFF00` byte unstuffing and restart
  markers, dequantization, a 2^16-scaled fixed-point 8x8 integer IDCT,
  nearest-neighbour chroma upsampling (4:4:4, 4:2:2, 4:2:0) and BT.601
  YCbCr-to-RGB24 conversion matching the YUY2 path.
- The ITU T.81 Annex K default Huffman tables are preloaded so frames without
  DHT decode. 8-bit precision, grayscale and 3-component images are supported;
  progressive (SOF2), arithmetic, 12-bit, CMYK and multi-scan streams are
  rejected. Output is capped by a 4-megapixel pixel limit.
- Boot self-test (`usb/jpeg_selftest.rs`) feeds real libjpeg/Pillow output:
  colour quadrants at 4:4:4, 4:2:2 and 4:2:0, a grayscale gradient, and
  rejection of progressive, dimension-mismatched, truncated and non-JPEG input.
  A pass prints `UVC_MJPEG_OK`. No real camera MJPEG stream has been verified.

## UVC frame consumer (`usb/uvc_consumer.rs`, `usb/uvc_bmp.rs`)

- `syscalls::dispatch` polls USB and then calls
  `uvc_consumer::consume_pending(&mut process.state.writable_fs)`, which drains
  assembled frames through `uvc_take_decoded_frame()`.
- Decoded frames (YUY2 and MJPEG) are encoded as uncompressed bottom-up 24-bit
  BMP files and stored at `C:\Shakilla\UVC\frame_NNNN.bmp` in the running
  process's writable filesystem. Formats without a decoder are stored verbatim
  as `frame_NNNN.raw`.
- The capture ring uses 8 slots (`UVC_CAPTURE_SLOTS`). Reusing a slot with a
  different extension leaves the earlier file in place, so storage is bounded
  by one file per slot and extension (`2 * slots` files).
- Every decoded frame is also drawn to the VGA text-mode preview. Boot
  self-test (`usb/uvc_selftest.rs`) exercises descriptors, assembly, decoding,
  the bounded frame buffer, BMP encoding/readback and VGA cells; success prints
  `UVC_SELFTEST_OK`, `UVC_NEGOTIATE_OK`, `UVC_CONSUMER_OK` and `UVC_MJPEG_OK`.

## Planned driver work

- Native QEMU install so interactive input and the GDB stub can be exercised
  without WSL path translation.
- Verify PS/2 keyboard IRQ delivery (monitor `sendkey` vs `-serial`/`-monitor`
  configuration, possible keycode mapping issue).
- No disk driver yet: only the initramfs image embedded in the kernel.
