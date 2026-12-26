//! Kernel console: 16550 UART on COM1 plus formatted printing macros.
//!
//! All kernel diagnostics and user process output are written to COM1 so they
//! can be captured by QEMU's `-serial stdio`.

use core::arch::asm;
use core::fmt::{self, Write};
use spin::Mutex;

struct SerialPort {
    base: u16,
}

impl SerialPort {
    const fn new(base: u16) -> Self {
        Self { base }
    }

    unsafe fn outb(&self, offset: u16, value: u8) {
        asm!("out dx, al", in("dx") self.base + offset, in("al") value, options(nomem, nostack, preserves_flags));
    }

    unsafe fn inb(&self, offset: u16) -> u8 {
        let value: u8;
        asm!("in al, dx", in("dx") self.base + offset, out("al") value, options(nomem, nostack, preserves_flags));
        value
    }

    fn init(&self) {
        unsafe {
            self.outb(1, 0x00); // disable interrupts
            self.outb(3, 0x80); // enable DLAB
            self.outb(0, 0x01); // divisor 1 -> 115200 baud
            self.outb(1, 0x00);
            self.outb(3, 0x03); // 8 bits, no parity, one stop bit
            self.outb(2, 0xC7); // enable FIFO, clear, 14-byte threshold
            self.outb(4, 0x0B); // IRQs enabled, RTS/DSR set
        }
    }

    fn write_byte(&self, byte: u8) {
        unsafe {
            // Wait for the transmitter holding register to become empty.
            while self.inb(5) & 0x20 == 0 {
                core::hint::spin_loop();
            }
            self.outb(0, byte);
        }
    }
}

static SERIAL: Mutex<Option<SerialPort>> = Mutex::new(None);

/// Initialize COM1. Safe to call once during early boot.
pub fn init() {
    let port = SerialPort::new(0x3F8);
    port.init();
    *SERIAL.lock() = Some(port);
}

/// Write raw bytes to the console (serial). `\n` is translated to `\r\n`.
///
/// Uses `try_lock` so this never blocks: if the serial lock is held by an
/// interrupted context (for example a syscall in progress when an IRQ fires),
/// the write is silently skipped rather than deadlocking the ISR.
pub fn write_bytes(bytes: &[u8]) {
    let mut guard = match SERIAL.try_lock() {
        Some(g) => g,
        None => return,
    };
    let Some(port) = guard.as_mut() else {
        return;
    };
    for &byte in bytes {
        if byte == b'\n' {
            port.write_byte(b'\r');
        }
        port.write_byte(byte);
    }
}

struct ConsoleWriter;

impl Write for ConsoleWriter {
    fn write_str(&mut self, s: &str) -> fmt::Result {
        write_bytes(s.as_bytes());
        Ok(())
    }
}

/// Print formatted text to the kernel console.
pub fn print_args(args: fmt::Arguments) {
    let _ = ConsoleWriter.write_fmt(args);
}

#[macro_export]
macro_rules! kprint {
    ($($arg:tt)*) => {{
        $crate::console::print_args(format_args!($($arg)*));
    }};
}

#[macro_export]
macro_rules! kprintln {
    () => { $crate::kprint!("\n") };
    ($($arg:tt)*) => {{
        $crate::kprint!("{}\n", format_args!($($arg)*));
    }};
}
