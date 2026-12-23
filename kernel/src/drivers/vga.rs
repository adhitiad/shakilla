//! VGA text mode driver.
//!
//! Writes to the standard VGA text buffer at physical address 0xB8000,
//! accessible through the kernel's physical-memory offset mapping.
//! Provides basic screen output: characters, attributes, cursor, clear.
//!
//! Hardware reference:
//!   VGA text buffer: physical 0xB8000, 80 columns x 25 rows, 2 bytes/cell
//!   CRT controller index port: 0x3D4, data port: 0x3D5
//!   Cursor registers: index 0x0A (start), 0x0B (end), 0x0E/0x0F (position)

#![allow(unused)] // Functions for console output (TASK-05)

use crate::arch::outb;
use crate::memory::frame::phys_offset;
use core::ptr::{read_volatile, write_volatile};
use spin::Mutex;

/// Physical address of the VGA text buffer.
const VGA_PHYS_ADDR: u64 = 0xB8_0000;
/// Number of columns on screen.
const VGA_WIDTH: usize = 80;
/// Number of rows on screen.
const VGA_HEIGHT: usize = 25;
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum VgaColor {
    Black = 0x0,
    Blue = 0x1,
    Green = 0x2,
    Cyan = 0x3,
    Red = 0x4,
    Magenta = 0x5,
    Brown = 0x6,
    LightGray = 0x7,
    DarkGray = 0x8,
    LightBlue = 0x9,
    LightGreen = 0xA,
    LightCyan = 0xB,
    LightRed = 0xC,
    LightMagenta = 0xD,
    LightBrown = 0xE,
    White = 0xF,
}

/// Combined attribute byte: background << 4 | foreground.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
struct VgaAttribute(u8);

impl VgaAttribute {
    const fn new(fg: VgaColor, bg: VgaColor) -> Self {
        Self((bg as u8) << 4 | (fg as u8))
    }
}

/// One VGA text cell: character + attribute.
#[repr(C)]
#[derive(Debug, Clone, Copy)]
struct VgaChar {
    ascii: u8,
    attribute: VgaAttribute,
}

/// VGA text buffer: mutable pointer to physical 0xB8000 via phys_offset.
/// Written once during init, never changed afterward; safe because only one
/// CPU writes to it during kernel initialization and single-threaded output.
static mut VGA_BUFFER: *mut VgaChar = core::ptr::null_mut();
/// Current cursor position (row, col).
static CURSOR: Mutex<(usize, usize)> = Mutex::new((0, 0));
/// Default attribute (light gray on black).
const DEFAULT_ATTRIBUTE: VgaAttribute = VgaAttribute::new(VgaColor::LightGray, VgaColor::Black);

/// CRT controller registers for cursor control.
const CRT_INDEX: u16 = 0x3D4;
const CRT_DATA: u16 = 0x3D5;
const REG_CURSOR_START: u8 = 0x0A;
const REG_CURSOR_END: u8 = 0x0B;
const REG_CURSOR_HIGH: u8 = 0x0E;
const REG_CURSOR_LOW: u8 = 0x0F;

/// Return a mutable pointer to the VGA text buffer, initializing it once.
fn buffer_ptr() -> *mut VgaChar {
    unsafe {
        if VGA_BUFFER.is_null() {
            let pa = VGA_PHYS_ADDR;
            let va = phys_offset() + pa;
            VGA_BUFFER = va as *mut VgaChar;
        }
        VGA_BUFFER
    }
}

/// Compute the linear index of a cell at (row, col).
#[inline]
fn cell_index(row: usize, col: usize) -> usize {
    row * VGA_WIDTH + col
}

/// Read a cell from the buffer.
fn read_cell(row: usize, col: usize) -> VgaChar {
    unsafe { read_volatile(buffer_ptr().add(cell_index(row, col))) }
}

/// Write a cell to the buffer.
fn write_cell(row: usize, col: usize, ch: VgaChar) {
    unsafe { write_volatile(buffer_ptr().add(cell_index(row, col)), ch); }
}

/// Move the hardware cursor to (row, col).
fn set_cursor(row: usize, col: usize) {
    let pos = row * VGA_WIDTH + col;
    unsafe {
        outb(CRT_INDEX, REG_CURSOR_HIGH);
        outb(CRT_DATA, (pos >> 8) as u8);
        outb(CRT_INDEX, REG_CURSOR_LOW);
        outb(CRT_DATA, pos as u8);
    }
}

/// Read the current cursor position.
fn cursor_pos() -> (usize, usize) {
    let guard = CURSOR.lock();
    *guard
}

/// Scroll the screen up by one row, clearing the last row.
fn scroll_up() {
    for row in 1..VGA_HEIGHT {
        for col in 0..VGA_WIDTH {
            let ch = read_cell(row, col);
            write_cell(row - 1, col, ch);
        }
    }
    for col in 0..VGA_WIDTH {
        write_cell(VGA_HEIGHT - 1, col, VgaChar {
            ascii: b' ',
            attribute: DEFAULT_ATTRIBUTE,
        });
    }
}

/// Write a single character at the current cursor position, advancing the
/// cursor and scrolling if necessary.
fn put_char_at_cursor(byte: u8) {
    let mut cursor = CURSOR.lock();
    let (mut row, mut col) = *cursor;
    drop(cursor);

    match byte {
        b'\n' => {
            row += 1;
            col = 0;
        }
        b'\r' => {
            col = 0;
        }
        byte => {
            write_cell(row, col, VgaChar {
                ascii: byte,
                attribute: DEFAULT_ATTRIBUTE,
            });
            col += 1;
        }
    }

    if col >= VGA_WIDTH {
        col = 0;
        row += 1;
    }
    if row >= VGA_HEIGHT {
        scroll_up();
        row = VGA_HEIGHT - 1;
    }

    let mut cursor = CURSOR.lock();
    *cursor = (row, col);
    set_cursor(row, col);
}

/// Clear the entire screen with spaces and reset cursor to (0, 0).
pub fn clear() {
    for row in 0..VGA_HEIGHT {
        for col in 0..VGA_WIDTH {
            write_cell(row, col, VgaChar {
                ascii: b' ',
                attribute: DEFAULT_ATTRIBUTE,
            });
        }
    }
    let mut cursor = CURSOR.lock();
    *cursor = (0, 0);
    drop(cursor);
    set_cursor(0, 0);
}

/// Write a string to the VGA text buffer at the current cursor position.
pub fn write_str(s: &str) {
    for byte in s.bytes() {
        put_char_at_cursor(byte);
    }
}

/// CGA-compatible 16-colour palette used by the RGB preview sink.
const PREVIEW_PALETTE: [(VgaColor, [u8; 3]); 16] = [
    (VgaColor::Black, [0, 0, 0]),
    (VgaColor::Blue, [0, 0, 170]),
    (VgaColor::Green, [0, 170, 0]),
    (VgaColor::Cyan, [0, 170, 170]),
    (VgaColor::Red, [170, 0, 0]),
    (VgaColor::Magenta, [170, 0, 170]),
    (VgaColor::Brown, [170, 85, 0]),
    (VgaColor::LightGray, [170, 170, 170]),
    (VgaColor::DarkGray, [85, 85, 85]),
    (VgaColor::LightBlue, [85, 85, 255]),
    (VgaColor::LightGreen, [85, 255, 85]),
    (VgaColor::LightCyan, [85, 255, 255]),
    (VgaColor::LightRed, [255, 85, 85]),
    (VgaColor::LightMagenta, [255, 85, 255]),
    (VgaColor::LightBrown, [255, 255, 85]),
    (VgaColor::White, [255, 255, 255]),
];

/// Return the palette colour closest to `(r, g, b)` in squared RGB distance.
fn nearest_vga_color(r: u32, g: u32, b: u32) -> VgaColor {
    let mut best = VgaColor::Black;
    let mut best_distance = u32::MAX;
    for &(color, [pr, pg, pb]) in &PREVIEW_PALETTE {
        let dr = r as i32 - pr as i32;
        let dg = g as i32 - pg as i32;
        let db = b as i32 - pb as i32;
        let distance = (dr * dr + dg * dg + db * db) as u32;
        if distance < best_distance {
            best_distance = distance;
            best = color;
        }
    }
    best
}

/// Draw an RGB24 frame as a downscaled 80x25 VGA text-mode mosaic.
///
/// Every cell is a space whose background is the nearest 16-colour palette
/// entry to the average RGB value of the cell's source region. Small frames are
/// upscaled across the full screen; oversized frames are box-averaged.
pub fn draw_rgb_preview(width: u16, height: u16, rgb: &[u8]) -> Result<(), &'static str> {
    if width == 0 || height == 0 {
        return Err("VGA: empty preview dimensions");
    }
    let src_w = width as usize;
    let src_h = height as usize;
    if rgb.len() < src_w * src_h * 3 {
        return Err("VGA: preview buffer too short");
    }

    for row in 0..VGA_HEIGHT {
        let sy0 = row * src_h / VGA_HEIGHT;
        let sy1 = ((row + 1) * src_h)
            .div_ceil(VGA_HEIGHT)
            .max(sy0 + 1)
            .min(src_h);
        for col in 0..VGA_WIDTH {
            let sx0 = col * src_w / VGA_WIDTH;
            let sx1 = ((col + 1) * src_w)
                .div_ceil(VGA_WIDTH)
                .max(sx0 + 1)
                .min(src_w);
            let mut sum_r = 0u32;
            let mut sum_g = 0u32;
            let mut sum_b = 0u32;
            let mut count = 0u32;
            for sy in sy0..sy1 {
                for sx in sx0..sx1 {
                    let index = (sy * src_w + sx) * 3;
                    sum_r += rgb[index] as u32;
                    sum_g += rgb[index + 1] as u32;
                    sum_b += rgb[index + 2] as u32;
                    count += 1;
                }
            }
            let color = nearest_vga_color(sum_r / count, sum_g / count, sum_b / count);
            write_cell(
                row,
                col,
                VgaChar {
                    ascii: b' ',
                    attribute: VgaAttribute::new(VgaColor::Black, color),
                },
            );
        }
    }
    Ok(())
}

/// Read back a VGA cell's attribute byte (used by the UVC boot self-test).
pub fn cell_attribute(row: usize, col: usize) -> Option<u8> {
    if row >= VGA_HEIGHT || col >= VGA_WIDTH {
        return None;
    }
    Some(read_cell(row, col).attribute.0)
}

/// Initialize the VGA text mode driver: clear screen, reset cursor.
pub fn init() {
    clear();
    crate::kprintln!("[VGA] Text mode driver initialized at 0xB8000");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cell_index_in_bounds() {
        assert_eq!(cell_index(0, 0), 0);
        assert_eq!(cell_index(0, VGA_WIDTH - 1), VGA_WIDTH - 1);
        assert_eq!(cell_index(VGA_HEIGHT - 1, 0), (VGA_HEIGHT - 1) * VGA_WIDTH);
        assert_eq!(
            cell_index(VGA_HEIGHT - 1, VGA_WIDTH - 1),
            VGA_WIDTH * VGA_HEIGHT - 1
        );
    }

    #[test]
    fn attribute_encoding() {
        let attr = VgaAttribute::new(VgaColor::LightRed, VgaColor::Black);
        assert_eq!(attr.0, 0x04);
        let attr = VgaAttribute::new(VgaColor::White, VgaColor::Blue);
        assert_eq!(attr.0, 0x1F);
    }
}
