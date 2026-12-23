//! Block device abstraction.
//!
//! Trait untuk perangkat blok (disk) dengan sektor berukuran 512 byte.
//! Implementasi saat ini: ATA PIO. TASK-15 dapat menambahkan virtio-blk/
//! AHCI/NVMe dengan trait yang sama tanpa mengubah lapisan volume atau
//! filesystem.

#![allow(unused)] // Constants, errors, and imports for future features

use crate::arch::{inb, outb};

/// Ukuran sektor standar (byte).
pub const SECTOR_SIZE: usize = 512;

/// Status error operasi blok.
#[derive(Debug, PartialEq, Eq)]
pub enum BlockError {
    /// Perangkat tidak siap / tidak ada media.
    NotReady,
    /// Perintah ditolak oleh perangkat.
    DeviceError,
    /// Waktu tunggu habis menunggu status perangkat.
    Timeout,
    /// LBA di luar kapasitas perangkat.
    OutOfRange,
    /// Kesalahan baca/write data (misalnya ECC).
    DataError,
}

/// Antarmuka perangkat blok: baca dan tulis sektor.
pub trait BlockDevice {
    /// Jumlah sektor pada perangkat.
    fn sector_count(&self) -> u64;
    /// Baca satu sektor dari `lba` ke `buf` (harus 512 byte).
    fn read_sector(&mut self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), BlockError>;
    /// Tulis satu sektor dari `buf` (harus 512 byte) ke `lba`.
    fn write_sector(&mut self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), BlockError>;
}

/// Port I/O ATA primary channel.
mod regs {
    pub const DATA: u16 = 0x1F0;
    pub const ERROR: u16 = 0x1F1;
    pub const SECTOR_COUNT: u16 = 0x1F2;
    pub const LBA_LOW: u16 = 0x1F3;
    pub const LBA_MID: u16 = 0x1F4;
    pub const LBA_HIGH: u16 = 0x1F5;
    pub const DRIVE_HEAD: u16 = 0x1F6;
    pub const STATUS: u16 = 0x1F7;
    pub const COMMAND: u16 = 0x1F7;
    pub const ALTERNATE_STATUS: u16 = 0x3F6;
    pub const DRIVE_CONTROL: u16 = 0x3F6;
}

/// Perintah ATA.
mod cmd {
    pub const IDENTIFY_DEVICE: u8 = 0xEC;
    pub const READ_SECTORS: u8 = 0x20;
    pub const WRITE_SECTORS: u8 = 0x30;
    pub const FLUSH_CACHE: u8 = 0xE7;
}

/// Bit status register ATA.
mod status {
    pub const ERR: u8 = 0x01;
    pub const DRQ: u8 = 0x08;
    pub const READY: u8 = 0x40;
    pub const BSY: u8 = 0x80;
}

/// Adapter ATA PIO (channel primary, drive master). Polled (tanpa IRQ).
///
/// Cocok untuk QEMU `pc` dan hardware fisik yang mengekspos ATA legacy port.
pub struct AtaPio {
    sector_count: u64,
    identified: bool,
}

impl AtaPio {
    /// Buat adapter baru. Belum memprosa drive; `init` harus dipanggil dulu.
    pub fn new() -> Self {
        Self {
            sector_count: 0,
            identified: false,
        }
    }

    /// Inisialisasi: identifikasi drive dan baca kapasitas.
    pub fn init(&mut self) -> Result<(), BlockError> {
        self.identify()?;
        Ok(())
    }

    fn identify(&mut self) -> Result<(), BlockError> {
        // Pilih drive master dengan mode LBA.
        unsafe { outb(regs::DRIVE_HEAD, 0xE0) };
        // Tunggu tidak busy.
        self.wait_not_busy()?;
        // Perintah IDENTIFY DEVICE.
        unsafe { outb(regs::COMMAND, cmd::IDENTIFY_DEVICE) };

        // Jika status = 0x00, tidak ada drive pada slot ini.
        let status = unsafe { inb(regs::STATUS) };
        if status == 0x00 {
            return Err(BlockError::NotReady);
        }

        self.wait_not_busy()?;
        if unsafe { inb(regs::STATUS) } & status::ERR != 0 {
            return Err(BlockError::DeviceError);
        }
        if unsafe { inb(regs::STATUS) } & status::DRQ == 0 {
            return Err(BlockError::NotReady);
        }

        // Baca 256 word (512 byte) IDENTIFY data; word 60-61 = total sector
        // (LBA28), word 100-103 = total sector (LBA48).
        let mut id = [0u16; 256];
        for i in 0..256 {
            let lo = unsafe { inb(regs::DATA) } as u16;
            let hi = unsafe { inb(regs::DATA) } as u16;
            id[i] = lo | (hi << 8);
        }

        // Gunakan LBA48 jika supported (word 83 bit 10), else LBA28.
        let lba48 = (id[83] >> 10) & 1 == 1;
        let sectors: u64 = if lba48 {
            ((id[103] as u64) << 48)
                | ((id[102] as u64) << 32)
                | ((id[101] as u64) << 16)
                | (id[100] as u64)
        } else {
            ((id[61] as u64) << 16) | (id[60] as u64)
        };

        if sectors == 0 {
            return Err(BlockError::NotReady);
        }
        self.sector_count = sectors;
        self.identified = true;
        Ok(())
    }

    /// Tunggu hingga BSY = 0 (atau timeout).
    fn wait_not_busy(&mut self) -> Result<(), BlockError> {
        for _ in 0..1_000_000 {
            if unsafe { inb(regs::STATUS) } & status::BSY == 0 {
                return Ok(());
            }
        }
        Err(BlockError::Timeout)
    }

    /// Tunggu hingga DRQ = 1 dan BSY = 0.
    fn wait_drq(&mut self) -> Result<(), BlockError> {
        for _ in 0..1_000_000 {
            let st = unsafe { inb(regs::STATUS) };
            if st & status::BSY == 0 && st & status::DRQ != 0 {
                return Ok(());
            }
        }
        Err(BlockError::Timeout)
    }

    /// Flush write cache ke media. Memastikan data tersimpan sebelum QEMU
    //  keluar, sehingga boot berikutnya dapat membaca data yang sama.
    fn flush_cache(&mut self) -> Result<(), BlockError> {
        unsafe { outb(regs::COMMAND, cmd::FLUSH_CACHE) };
        self.wait_not_busy()?;
        let st = unsafe { inb(regs::STATUS) };
        if st & status::ERR != 0 {
            return Err(BlockError::DeviceError);
        }
        Ok(())
    }

    /// Baca satu word (16 bit) dari port data.
    fn read_data_word(&mut self) -> u16 {
        let lo = unsafe { inb(regs::DATA) } as u16;
        let hi = unsafe { inb(regs::DATA) } as u16;
        lo | (hi << 8)
    }

    /// Tulis satu word (16 bit) ke port data.
    fn write_data_word(&mut self, value: u16) {
        unsafe {
            outb(regs::DATA, value as u8);
            outb(regs::DATA, (value >> 8) as u8);
        }
    }
}

impl BlockDevice for AtaPio {
    fn sector_count(&self) -> u64 {
        self.sector_count
    }

    fn read_sector(&mut self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        if !self.identified {
            return Err(BlockError::NotReady);
        }
        if lba >= self.sector_count {
            return Err(BlockError::OutOfRange);
        }

        // LBA28 (cukup untuk disk uji kecil). LBA48 dapat ditambahkan nanti.
        unsafe { outb(regs::SECTOR_COUNT, 1) };
        unsafe { outb(regs::LBA_LOW, lba as u8) };
        unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };
        unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };
        unsafe { outb(regs::DRIVE_HEAD, 0xE0 | ((lba >> 24) as u8)) };
        unsafe { outb(regs::COMMAND, cmd::READ_SECTORS) };

        self.wait_drq()?;
        let st = unsafe { inb(regs::STATUS) };
        if st & status::ERR != 0 {
            return Err(BlockError::DeviceError);
        }

        for i in 0..256 {
            let word = self.read_data_word();
            buf[i * 2] = word as u8;
            buf[i * 2 + 1] = (word >> 8) as u8;
        }
        Ok(())
    }

    fn write_sector(&mut self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        if !self.identified {
            return Err(BlockError::NotReady);
        }
        if lba >= self.sector_count {
            return Err(BlockError::OutOfRange);
        }

        unsafe { outb(regs::SECTOR_COUNT, 1) };
        unsafe { outb(regs::LBA_LOW, lba as u8) };
        unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };
        unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };
        unsafe { outb(regs::DRIVE_HEAD, 0xE0 | ((lba >> 24) as u8)) };
        unsafe { outb(regs::COMMAND, cmd::WRITE_SECTORS) };

        // After WRITE SECTORS, wait for DRQ (drive ready to receive data),
        // not just !BSY. Writing data before DRQ is set would go to the wrong
        // register.
        self.wait_drq()?;
        let st = unsafe { inb(regs::STATUS) };
        if st & status::ERR != 0 {
            return Err(BlockError::DeviceError);
        }

        for i in 0..256 {
            let word = (buf[i * 2] as u16) | ((buf[i * 2 + 1] as u16) << 8);
            self.write_data_word(word);
        }

        self.wait_not_busy()?;
        let st = unsafe { inb(regs::STATUS) };
        if st & status::ERR != 0 {
            return Err(BlockError::DeviceError);
        }
        self.flush_cache()?;
        Ok(())
    }
}

impl Default for AtaPio {
    fn default() -> Self {
        Self::new()
    }
}
