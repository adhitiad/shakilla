//! Boot-time self test for the UVC descriptor, assembly, decode and frame
//! buffer path.
//!
//! QEMU does not provide a UVC camera device, so this test pushes a synthetic
//! configuration descriptor, synthetic payload packets and synthetic pixel
//! data through the same code paths a real camera would use. A successful run
//! prints `UVC_SELFTEST_OK` on the serial console and is enforced by
//! `xtask test`.

use alloc::vec;

use crate::drivers::vga::VgaColor;
use crate::fs::writable::WritableFs;
use crate::usb::uvc_consumer::UvcFrameConsumer;
use crate::usb::uvc_decoder::{decode_yuy2, format_from_guid, DecodedFrame, RgbFrame, UvcPixelFormat};
use crate::usb::uvc_defs::{UVC_GUID_MJPG, UVC_GUID_YUY2};
use crate::usb::uvc_frame_buffer::UvcFrameBuffer;
use crate::usb::jpeg_selftest::check_mjpeg_decode;
use crate::usb::uvc_negotiate_selftest::check_negotiation;
use crate::usb::uvc_parse::parse_uvc_configuration;
use crate::usb::uvc_payload::{uvc_header_bit, UvcFrame, UvcFrameAssembler};

/// Synthetic UVC configuration: VideoControl interface (header only) plus a
/// VideoStreaming interface at alternate setting 1 with one YUY2 640x480
/// uncompressed format/frame and one isochronous IN endpoint (0x83, 576-byte
/// max packet, interval 1).
pub(crate) const SYNTHETIC_UVC_CONFIG: [u8; 117] = [
    // Configuration descriptor: 2 interfaces, 117 bytes, config value 1.
    0x09, 0x02, 0x75, 0x00, 0x02, 0x01, 0x00, 0x80, 0x32,
    // VideoControl interface 0, alt 0, no endpoints.
    0x09, 0x04, 0x00, 0x00, 0x00, 0x0E, 0x01, 0x00, 0x00,
    // VC header: bcdUVC 1.10, no interface collection.
    0x0C, 0x24, 0x01, 0x10, 0x01, 0x30, 0x00, 0x80, 0x2E, 0x00, 0x00, 0x00,
    // VideoStreaming interface 1, alt 1, one endpoint.
    0x09, 0x04, 0x01, 0x01, 0x01, 0x0E, 0x02, 0x00, 0x00,
    // VS input header: 1 format, 71 class-specific bytes, endpoint 0x83.
    0x0E, 0x24, 0x01, 0x01, 0x47, 0x00, 0x83, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x00,
    // VS uncompressed format 1: YUY2 GUID, 16 bits/pixel, default frame 1.
    0x1B, 0x24, 0x04, 0x01, 0x01,
    0x59, 0x55, 0x59, 0x32, 0x00, 0x00, 0x10, 0x00, 0x80,
    0x00, 0x00, 0xAA, 0x00, 0x38, 0x9B, 0x71,
    0x10, 0x01, 0x00, 0x00, 0x00, 0x00,
    // VS uncompressed frame 1: 640x480, default interval 333333 (100 ns units),
    // one discrete interval.
    0x1E, 0x24, 0x05, 0x01, 0x00,
    0x80, 0x02, 0xE0, 0x01,
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
    0x00, 0x00, 0x00, 0x00,
    0x15, 0x16, 0x05, 0x00,
    0x01,
    0x15, 0x16, 0x05, 0x00,
    // Isochronous IN endpoint: 0x83, 576 bytes, interval 1.
    0x07, 0x05, 0x83, 0x01, 0x40, 0x02, 0x01,
];

/// Run the UVC self test.
pub fn uvc_self_test() -> Result<(), &'static str> {
    check_descriptor_parsing()?;
    check_negotiation()?;
    check_frame_assembly()?;
    check_format_detection()?;
    check_yuy2_decode()?;
    check_frame_buffer()?;
    check_mjpeg_decode()?;
    crate::kprintln!("UVC_MJPEG_OK");
    check_frame_consumer()?;
    Ok(())
}

fn check_descriptor_parsing() -> Result<(), &'static str> {
    let info = parse_uvc_configuration(&SYNTHETIC_UVC_CONFIG)?;

    if info.video_control.is_none() {
        return Err("UVC self-test: VideoControl interface not parsed");
    }

    let streaming = info
        .video_streaming
        .ok_or("UVC self-test: VideoStreaming interface not parsed")?;

    if streaming.alternate_setting != 1 {
        return Err("UVC self-test: wrong alternate setting");
    }

    let endpoint = streaming
        .iso_endpoint
        .ok_or("UVC self-test: isochronous endpoint not selected")?;

    if endpoint.endpoint_address != 0x83 {
        return Err("UVC self-test: wrong isochronous endpoint");
    }
    if endpoint.max_packet_size != 576 {
        return Err("UVC self-test: wrong max packet size");
    }
    if endpoint.interval != 1 {
        return Err("UVC self-test: wrong interval");
    }

    if streaming.formats.len() != 1 {
        return Err("UVC self-test: wrong VideoStreaming format count");
    }
    let format = streaming
        .formats
        .first()
        .ok_or("UVC self-test: VideoStreaming format missing")?;
    if format.format_index != 1 || format.guid[..4] != UVC_GUID_YUY2[..] {
        return Err("UVC self-test: VideoStreaming format mismatch");
    }
    if format.frames.len() != 1 {
        return Err("UVC self-test: wrong VideoStreaming frame count");
    }
    let frame = format
        .frames
        .first()
        .ok_or("UVC self-test: VideoStreaming frame missing")?;
    if frame.frame_index != 1
        || frame.width != 640
        || frame.height != 480
        || frame.default_frame_interval != 333_333
    {
        return Err("UVC self-test: VideoStreaming frame mismatch");
    }

    Ok(())
}

fn check_frame_assembly() -> Result<(), &'static str> {
    let mut assembler = UvcFrameAssembler::new(4096);

    // First packet: FID=0, no EOF, payload "AB".
    let first = [2u8, uvc_header_bit::EOH, b'A', b'B'];
    // Second packet: FID=0, EOF, payload "CD".
    let second = [2u8, uvc_header_bit::EOH | uvc_header_bit::EOF, b'C', b'D'];

    if assembler.push_packet(&first)?.is_some() {
        return Err("UVC self-test: frame completed too early");
    }

    let frame = assembler
        .push_packet(&second)?
        .ok_or("UVC self-test: frame not assembled")?;

    if frame.data.as_slice() != b"ABCD" {
        return Err("UVC self-test: assembled payload mismatch");
    }

    let (completed, dropped) = assembler.stats();
    if completed != 1 || dropped != 0 {
        return Err("UVC self-test: wrong frame counters");
    }

    Ok(())
}

fn check_format_detection() -> Result<(), &'static str> {
    let mut yuy2_guid = [0u8; 16];
    yuy2_guid[..4].copy_from_slice(&UVC_GUID_YUY2);
    if format_from_guid(&yuy2_guid) != UvcPixelFormat::Yuy2 {
        return Err("UVC self-test: YUY2 format not detected");
    }

    let mut mjpeg_guid = [0u8; 16];
    mjpeg_guid[..4].copy_from_slice(&UVC_GUID_MJPG);
    if format_from_guid(&mjpeg_guid) != UvcPixelFormat::Mjpeg {
        return Err("UVC self-test: MJPEG format not detected");
    }

    if format_from_guid(&[0u8; 16]) != UvcPixelFormat::Unknown {
        return Err("UVC self-test: unknown GUID not rejected");
    }

    Ok(())
}

fn check_yuy2_decode() -> Result<(), &'static str> {
    // 2x1 frame with neutral chroma must decode to exact grey.
    let yuy2 = [128u8, 128, 128, 128];
    let rgb = decode_yuy2(&yuy2, 2, 1)?;

    if rgb.width != 2 || rgb.height != 1 {
        return Err("UVC self-test: wrong decoded dimensions");
    }
    if rgb.pixels.as_slice() != [128u8, 128, 128, 128, 128, 128] {
        return Err("UVC self-test: YUY2 decode mismatch");
    }

    if decode_yuy2(&[0u8; 3], 2, 1).is_ok() {
        return Err("UVC self-test: short YUY2 buffer accepted");
    }

    Ok(())
}

fn check_frame_buffer() -> Result<(), &'static str> {
    let mut buffer = UvcFrameBuffer::new(2);
    buffer.push(UvcFrame { data: vec![1u8], fid: false, pts: None });
    buffer.push(UvcFrame { data: vec![2u8], fid: true, pts: None });
    // Third frame overflows the two slots and drops the oldest.
    buffer.push(UvcFrame { data: vec![3u8], fid: false, pts: None });

    if buffer.len() != 2 || buffer.dropped() != 1 {
        return Err("UVC self-test: frame buffer accounting mismatch");
    }

    match buffer.pop() {
        Some(frame) if frame.data.as_slice() == [2u8] => {}
        _ => return Err("UVC self-test: frame buffer FIFO order broken"),
    }
    match buffer.pop() {
        Some(frame) if frame.data.as_slice() == [3u8] => {}
        _ => return Err("UVC self-test: frame buffer second pop mismatch"),
    }
    if buffer.pop().is_some() {
        return Err("UVC self-test: frame buffer not empty");
    }

    Ok(())
}

fn check_frame_consumer() -> Result<(), &'static str> {
    let mut fs = WritableFs::new();
    let mut consumer = UvcFrameConsumer::new(2);

    // Decoded 2x1 neutral YUY2 frame: stored as a bottom-up 24-bit BMP and
    // previewed as a grey VGA cell mosaic.
    let yuy2 = [128u8, 128, 128, 128];
    let rgb = decode_yuy2(&yuy2, 2, 1)?;
    let first = consumer.consume(&mut fs, DecodedFrame::Rgb(rgb))?;
    if first.path != "C:/Shakilla/UVC/frame_0000.bmp" || first.index != 0 {
        return Err("UVC self-test: first capture path mismatch");
    }
    if !first.displayed || first.bytes != 62 {
        return Err("UVC self-test: first capture metadata mismatch");
    }

    let mut bmp = [0u8; 62];
    if fs.read_at(first.index, 0, &mut bmp) != bmp.len() {
        return Err("UVC self-test: BMP readback length mismatch");
    }
    if &bmp[0..2] != b"BM" {
        return Err("UVC self-test: BMP magic missing");
    }
    if read_u32_le(&bmp, 2)? != 62
        || read_u32_le(&bmp, 10)? != 54
        || read_u32_le(&bmp, 14)? != 40
        || read_u32_le(&bmp, 18)? != 2
        || read_u32_le(&bmp, 22)? != 1
        || read_u16_le(&bmp, 28)? != 24
        || read_u32_le(&bmp, 34)? != 8
    {
        return Err("UVC self-test: BMP header fields mismatch");
    }
    if bmp[54..62] != [128, 128, 128, 128, 128, 128, 0, 0] {
        return Err("UVC self-test: BMP pixel rows mismatch");
    }
    check_vga_background(0, 0, VgaColor::LightGray)?;

    // Second frame: red and blue pixel halves map to distinct VGA cells.
    let split = RgbFrame {
        width: 2,
        height: 1,
        pixels: vec![255u8, 0, 0, 0, 0, 255],
    };
    let second = consumer.consume(&mut fs, DecodedFrame::Rgb(split))?;
    if second.index != 1 || !second.displayed {
        return Err("UVC self-test: second capture metadata mismatch");
    }
    check_vga_background(0, 0, VgaColor::Red)?;
    check_vga_background(0, 79, VgaColor::Blue)?;

    // Third frame wraps the two-slot ring and overwrites slot 0.
    let third = consumer.consume(
        &mut fs,
        DecodedFrame::Rgb(RgbFrame {
            width: 1,
            height: 1,
            pixels: vec![128u8, 128, 128],
        }),
    )?;
    if third.index != 0 || fs.len() != 2 {
        return Err("UVC self-test: capture ring did not wrap");
    }

    // Frames whose format has no decoder are stored verbatim without touching
    // the display. The reused slot keeps its old BMP next to the new `.raw`
    // file because paths include the extension.
    let fourth = consumer.consume(
        &mut fs,
        DecodedFrame::Encoded {
            data: vec![0xDE, 0xAD, 0xBE, 0xEF],
        },
    )?;
    if fourth.displayed || fourth.path != "C:/Shakilla/UVC/frame_0001.raw" {
        return Err("UVC self-test: encoded capture path mismatch");
    }
    let mut raw = [0u8; 4];
    if fs.read_at(fourth.index, 0, &mut raw) != 4 || raw != [0xDE, 0xAD, 0xBE, 0xEF] {
        return Err("UVC self-test: encoded capture readback mismatch");
    }
    if fs.len() != 3 {
        return Err("UVC self-test: capture file count mismatch");
    }

    let stats = consumer.stats();
    if stats.consumed != 4
        || stats.stored != 4
        || stats.displayed != 3
        || stats.failed != 0
    {
        return Err("UVC self-test: consumer counters mismatch");
    }

    Ok(())
}

fn check_vga_background(row: usize, col: usize, color: VgaColor) -> Result<(), &'static str> {
    match crate::drivers::vga::cell_attribute(row, col) {
        Some(attribute) if attribute >> 4 == color as u8 => Ok(()),
        _ => Err("UVC self-test: VGA preview background mismatch"),
    }
}

fn read_u16_le(bytes: &[u8], offset: usize) -> Result<u16, &'static str> {
    let end = offset.checked_add(2).ok_or("UVC self-test: BMP offset overflow")?;
    let slice = bytes.get(offset..end).ok_or("UVC self-test: BMP too short")?;
    let array: [u8; 2] = slice
        .try_into()
        .map_err(|_| "UVC self-test: BMP too short")?;
    Ok(u16::from_le_bytes(array))
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, &'static str> {
    let end = offset.checked_add(4).ok_or("UVC self-test: BMP offset overflow")?;
    let slice = bytes.get(offset..end).ok_or("UVC self-test: BMP too short")?;
    let array: [u8; 4] = slice
        .try_into()
        .map_err(|_| "UVC self-test: BMP too short")?;
    Ok(u32::from_le_bytes(array))
}
