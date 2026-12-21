//! PS/2 keyboard input: scancode translation and a kernel ring buffer.
//!
//! IRQ1 reads the scancode from port `0x60` and pushes the translated byte
//! into `KEYBOARD`. `NtReadFile` on stdin consumes bytes from that buffer.
//! Only make codes are processed; break codes are ignored.

use spin::Mutex;

const BUFFER_SIZE: usize = 256;

struct KeyboardBuffer {
    data: [u8; BUFFER_SIZE],
    head: usize,
    tail: usize,
    count: usize,
}

impl KeyboardBuffer {
    const fn new() -> Self {
        Self {
            data: [0; BUFFER_SIZE],
            head: 0,
            tail: 0,
            count: 0,
        }
    }

    fn push(&mut self, byte: u8) {
        if self.count == BUFFER_SIZE {
            return;
        }
        self.data[self.head] = byte;
        self.head = (self.head + 1) % BUFFER_SIZE;
        self.count += 1;
    }
}

static KEYBOARD: Mutex<KeyboardBuffer> = Mutex::new(KeyboardBuffer::new());
static SHIFT: Mutex<bool> = Mutex::new(false);
static CAPS_LOCK: Mutex<bool> = Mutex::new(false);

/// US layout scancode set 1, lowercase without shift. Index = make code.
const SCANS_LOWER: &[u8] = &[
    0, 27, b'1', b'2', b'3', b'4', b'5', b'6', b'7', b'8', b'9', b'0', b'-', b'=', 0, 0, b'q',
    b'w', b'e', b'r', b't', b'y', b'u', b'i', b'o', b'p', b'[', b']', 0, 0, b'a', b's', b'd',
    b'f', b'g', b'h', b'j', b'k', b'l', b';', b'\'' , b'`', 0, b'\\', 0, 0, b'z', b'x', b'c',
    b'v', b'b', b'n', b'm', b',', b'.', b'/', 0, b'*', 0, b' ',
];

/// Same layout with Shift held.
const SCANS_SHIFT: &[u8] = &[
    0, 27, b'!', b'@', b'#', b'$', b'%', b'^', b'&', b'*', b'(', b')', b'_', b'+', 0, 0, b'Q',
    b'W', b'E', b'R', b'T', b'Y', b'U', b'I', b'O', b'P', b'{', b'}', 0, 0, b'A', b'S', b'D',
    b'F', b'G', b'H', b'J', b'K', b'L', b':', b'"', b'~', 0, b'|', 0, 0, b'Z', b'X', b'C',
    b'V', b'B', b'N', b'M', b'<', b'>', b'?', 0, b'*', 0, b' ',
];

const SCANCODE_LSHIFT: u8 = 0x2A;
const SCANCODE_RSHIFT: u8 = 0x36;
const SCANCODE_CAPS: u8 = 0x3A;
const SCANCODE_ENTER: u8 = 0x1C;
const SCANCODE_BACKSPACE: u8 = 0x0E;

/// Initialize the PS/2 controller and keyboard so QEMU/BIOS deliver IRQ1.
/// Also program COM2 UART (0x2F8) to 115200 8N1 so test input injected
/// through QEMU's `-serial tcp:` chardev can be read by `read_com2_byte()`.
/// Required under UEFI because OVMF may not initialize COM2.
pub fn init() {
    use crate::arch::{inb, outb};
    unsafe {
        // Wait for the controller input buffer to drain, then enable the
        // first port and send `0xF4` (enable keyboard) to the keyboard.
        for _ in 0..0x10000 {
            if inb(0x64) & 1 == 0 {
                break;
            }
            crate::arch::gdt::io_wait();
        }
        outb(0x64, 0xae);
        for _ in 0..0x10000 {
            if inb(0x64) & 1 == 0 {
                break;
            }
            crate::arch::gdt::io_wait();
        }
        outb(0x64, 0xd4);
        for _ in 0..0x10000 {
            if inb(0x64) & 1 == 0 {
                break;
            }
            crate::arch::gdt::io_wait();
        }
        outb(0x60, 0xf4);
        // Drain any pending data left by the firmware.
        while inb(0x64) & 1 != 0 {
            let _ = inb(0x60);
        }
    }
    *KEYBOARD.lock() = KeyboardBuffer::new();
    *SHIFT.lock() = false;
    *CAPS_LOCK.lock() = false;

    // SAFETY: COM2 is a fixed legacy UART port. Programming the baud divisor,
    // line format and FIFOs is safe and idempotent.
    unsafe {
        // DLAB = 1 to access divisor registers.
        outb(0x2FB, 0x80);
        crate::arch::gdt::io_wait();
        // Divisor = 1 -> 115200 baud (base clock 115200 Hz).
        outb(0x2F8, 0x01); // DLL
        crate::arch::gdt::io_wait();
        outb(0x2F9, 0x00); // DLM
        crate::arch::gdt::io_wait();
        // DLAB = 0, 8 data bits, no parity, 1 stop bit.
        outb(0x2FB, 0x03);
        crate::arch::gdt::io_wait();
        // Enable FIFOs, clear RX/TX FIFOs.
        outb(0x2FA, 0x07);
        crate::arch::gdt::io_wait();
        // Disable all interrupts (polling mode).
        outb(0x2F9, 0x00);
        crate::arch::gdt::io_wait();
    }
}

/// Translate one make scancode and push the resulting byte(s).
pub fn irq1(scancode: u8) {
    let code = scancode & 0x7F;
    if scancode & 0x80 != 0 {
        // Break code: only modifier release matters here.
        match code {
            SCANCODE_LSHIFT | SCANCODE_RSHIFT => {
                *SHIFT.lock() = false;
            }
            _ => {}
        }
        return;
    }
    match code {
        SCANCODE_LSHIFT | SCANCODE_RSHIFT => {
            *SHIFT.lock() = true;
        }
        SCANCODE_CAPS => {
            *CAPS_LOCK.lock() = !*CAPS_LOCK.lock();
        }
        SCANCODE_ENTER => {
            KEYBOARD.lock().push(b'\n');
        }
        SCANCODE_BACKSPACE => {
            // Drop the last byte so a simple line editor can work.
            let mut keyboard = KEYBOARD.lock();
            if keyboard.count > 0 {
                keyboard.tail = (keyboard.tail + BUFFER_SIZE - 1) % BUFFER_SIZE;
                keyboard.count -= 1;
            }
        }
        _ => {
            let shift = *SHIFT.lock();
            let caps = *CAPS_LOCK.lock();
            let table = if shift { &SCANS_SHIFT } else { &SCANS_LOWER };
            let mut byte: u8 = if usize::from(code) < table.len() {
                table[usize::from(code)]
            } else {
                0
            };
            if byte.is_ascii_alphabetic() && caps != shift {
                byte = byte.to_ascii_uppercase();
            }
            if byte != 0 {
                KEYBOARD.lock().push(byte);
            }
        }
    }
}

/// True when at least one byte is buffered.
/// Exported for potential external use; not called within the kernel crate
/// (read_com2_byte reads COM2 directly instead).
#[allow(dead_code)]
pub fn available() -> bool {
    KEYBOARD.lock().count > 0
}

/// Pop one buffered byte.
/// Exported for potential external use; not called within the kernel crate
/// (read_byte reads COM2 directly instead).
#[allow(dead_code)]
pub fn read_byte() -> Option<u8> {
    let mut keyboard = KEYBOARD.lock();
    if keyboard.count == 0 {
        return None;
    }
    let byte = keyboard.data[keyboard.tail];
    keyboard.tail = (keyboard.tail + 1) % BUFFER_SIZE;
    keyboard.count -= 1;
    Some(byte)
}

/// Read one byte from COM2 (0x2F8) when data is ready. Returns None when the
/// receive buffer is empty. Used for test input injected through QEMU's
/// chardev socket, since PS/2 `sendkey` via monitor is unreliable without a
/// VGA display.
pub fn read_com2_byte() -> Option<u8> {
    // SAFETY: COM2 is a fixed legacy port; reading LSR and RDR is safe.
    unsafe {
        if crate::arch::inb(0x2FD) & 1 == 0 {
            return None;
        }
        Some(crate::arch::inb(0x2F8))
    }
}
