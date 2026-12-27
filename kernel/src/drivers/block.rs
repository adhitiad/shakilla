//! Block device abstraction.
//!
//! Trait untuk perangkat blok (disk) dengan sektor berukuran 512 byte.
//! Implementasi saat ini: ATA PIO. TASK-15 dapat menambahkan virtio-blk/
//! AHCI/NVMe dengan trait yang sama tanpa mengubah lapisan volume atau
//! filesystem.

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
    #[allow(dead_code)] // Mapped by I/O error handling; constructed by future ECC checks.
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
    /// Flush device write cache. Default no-op for devices without a cache barrier.
    fn flush(&mut self) -> Result<(), BlockError> {
        Ok(())
    }
}

/// Virtio-blk backed block device (global virtio-blk instance).
pub struct VirtioBlkBlock;

impl VirtioBlkBlock {
    pub fn new() -> Self {
        Self
    }

    pub fn init(&mut self) -> Result<(), BlockError> {
        crate::drivers::virtio::blk::benchmark_sector_count()
            .map(|_| ())
            .ok_or(BlockError::NotReady)
    }
}

impl BlockDevice for VirtioBlkBlock {
    fn sector_count(&self) -> u64 {
        crate::drivers::virtio::blk::benchmark_sector_count().unwrap_or(0)
    }

    fn read_sector(&mut self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        let data = crate::drivers::virtio::blk::benchmark_read_raw(lba).map_err(|_| BlockError::DeviceError)?;
        buf.copy_from_slice(&data);
        Ok(())
    }

    fn write_sector(&mut self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        let mut tmp = *buf;
        crate::drivers::virtio::blk::benchmark_write(lba, &mut tmp).map_err(|_| BlockError::DeviceError)
    }

    fn flush(&mut self) -> Result<(), BlockError> {
        crate::drivers::virtio::blk::benchmark_flush().map_err(|_| BlockError::DeviceError)
    }
}

/// Block device selected at runtime (ATA PIO or virtio-blk).
pub enum AnyBlock {
    Ata(AtaPio),
    Virtio(VirtioBlkBlock),
}

impl BlockDevice for AnyBlock {
    fn sector_count(&self) -> u64 {
        match self {
            Self::Ata(d) => d.sector_count(),
            Self::Virtio(d) => d.sector_count(),
        }
    }
    fn read_sector(&mut self, lba: u64, buf: &mut [u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        match self {
            Self::Ata(d) => d.read_sector(lba, buf),
            Self::Virtio(d) => d.read_sector(lba, buf),
        }
    }
    fn write_sector(&mut self, lba: u64, buf: &[u8; SECTOR_SIZE]) -> Result<(), BlockError> {
        match self {
            Self::Ata(d) => d.write_sector(lba, buf),
            Self::Virtio(d) => d.write_sector(lba, buf),
        }
    }
    fn flush(&mut self) -> Result<(), BlockError> {
        match self {
            Self::Ata(d) => d.flush(),
            Self::Virtio(d) => d.flush(),
        }
    }
}

/// Port I/O ATA primary channel.
mod regs {
    pub const DATA: u16 = 0x1F0;
    pub const SECTOR_COUNT: u16 = 0x1F2;
    pub const LBA_LOW: u16 = 0x1F3;
    pub const LBA_MID: u16 = 0x1F4;
    pub const LBA_HIGH: u16 = 0x1F5;
    pub const DRIVE_HEAD: u16 = 0x1F6;
    pub const STATUS: u16 = 0x1F7;
    pub const COMMAND: u16 = 0x1F7;
}

/// Perintah ATA.
mod cmd {
    pub const IDENTIFY_DEVICE: u8 = 0xEC;
    pub const READ_SECTORS: u8 = 0x20;
    pub const WRITE_SECTORS: u8 = 0x30;
    pub const READ_SECTORS_EXT: u8 = 0x24;
    pub const WRITE_SECTORS_EXT: u8 = 0x34;
    pub const FLUSH_CACHE: u8 = 0xE7;
}

/// Bit status register ATA.
mod status {
    pub const ERR: u8 = 0x01;
    pub const DRQ: u8 = 0x08;
    pub const BSY: u8 = 0x80;
}

/// Adapter ATA PIO (channel primary, drive master). Polled (tanpa IRQ).
///
/// Cocok untuk QEMU `pc` dan hardware fisik yang mengekspos ATA legacy port.
pub struct AtaPio {
    sector_count: u64,
    identified: bool,
    lba48: bool,
    drive_sel: u8,
}

impl AtaPio {
    /// Buat adapter baru. Belum memprosa drive; `init` harus dipanggil dulu.
    pub fn new() -> Self {
        Self::with_drive(0xE0)
    }

    /// Perangkat ATA PIO baru untuk drive tertentu (0xE0 master, 0xF0 slave).
    pub fn with_drive(drive_sel: u8) -> Self {
        Self {
            sector_count: 0,
            identified: false,
            lba48: false,
            drive_sel,
        }
    }

    /// Inisialisasi: identifikasi drive dan baca kapasitas.
    pub fn init(&mut self) -> Result<(), BlockError> {
        self.identify()?;
        Ok(())
    }

    fn identify(&mut self) -> Result<(), BlockError> {
        self.identify_drive(self.drive_sel)
    }

    fn identify_drive(&mut self, drive: u8) -> Result<(), BlockError> {
        unsafe { outb(regs::DRIVE_HEAD, drive) };
        // 400ns delay after drive select (read status 4 times).
        for _ in 0..4 {
            unsafe { inb(regs::STATUS); }
        }
        self.wait_not_busy()?;
        unsafe { outb(regs::COMMAND, cmd::IDENTIFY_DEVICE) };
        let status = unsafe { inb(regs::STATUS) };
        if status == 0x00 || status == 0xFF {
            return Err(BlockError::NotReady);
        }
        // Wait for BSY clear then check DRQ/ERR.
        for _ in 0..1_000_000 {
            let st = unsafe { inb(regs::STATUS) };
            if st & status::BSY != 0 {
                continue;
            }
            if st & status::ERR != 0 {
                return Err(BlockError::DeviceError);
            }
            if st & status::DRQ != 0 {
                break;
            }
        }
        let st = unsafe { inb(regs::STATUS) };
        if st & status::ERR != 0 || st & status::DRQ == 0 {
            return Err(BlockError::NotReady);
        }
        let mut id = [0u16; 256];
        for i in 0..256 {
            let lo = unsafe { inb(regs::DATA) } as u16;
            let hi = unsafe { inb(regs::DATA) } as u16;
            id[i] = lo | (hi << 8);
        }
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
        self.lba48 = lba48;
        self.drive_sel = drive;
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

        // LBA28 supports only 28-bit addresses; reject out-of-range LBA on
        // non-LBA48 drives instead of silently wrapping into drive/head bits.
        let use_lba48 = if lba >= (1u64 << 28) {
            if !self.lba48 {
                return Err(BlockError::OutOfRange);
            }
            true
        } else {
            self.lba48
        };

        if use_lba48 {
            // LBA48: send 48-bit LBA in two 8-byte register writes
            unsafe { outb(regs::SECTOR_COUNT, 0) };
            unsafe { outb(regs::LBA_LOW, (lba >> 24) as u8) };   // LBA bits 24-31
            unsafe { outb(regs::LBA_MID, (lba >> 32) as u8) };   // LBA bits 32-39
            unsafe { outb(regs::LBA_HIGH, (lba >> 40) as u8) };  // LBA bits 40-47
            unsafe { outb(regs::DRIVE_HEAD, 0x40 | self.drive_sel) };
            unsafe { outb(regs::SECTOR_COUNT, 1) };
            unsafe { outb(regs::LBA_LOW, lba as u8) };          // LBA bits 0-7
            unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };    // LBA bits 8-15
            unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };  // LBA bits 16-23
            unsafe { outb(regs::DRIVE_HEAD, 0x40 | self.drive_sel) };
            unsafe { outb(regs::COMMAND, cmd::READ_SECTORS_EXT) };
        } else {
            // LBA28: 28-bit LBA in CHS-compatible register layout
            unsafe { outb(regs::SECTOR_COUNT, 1) };
            unsafe { outb(regs::LBA_LOW, lba as u8) };
            unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };
            unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };
            unsafe { outb(regs::DRIVE_HEAD, self.drive_sel | ((lba >> 24) as u8)) };
            unsafe { outb(regs::COMMAND, cmd::READ_SECTORS) };
        }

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

        // LBA28 supports only 28-bit addresses; reject out-of-range LBA on
        // non-LBA48 drives instead of silently wrapping into drive/head bits.
        let use_lba48 = if lba >= (1u64 << 28) {
            if !self.lba48 {
                return Err(BlockError::OutOfRange);
            }
            true
        } else {
            self.lba48
        };

        if use_lba48 {
            // LBA48: send 48-bit LBA in two 8-byte register writes
            unsafe { outb(regs::SECTOR_COUNT, 0) };
            unsafe { outb(regs::LBA_LOW, (lba >> 24) as u8) };   // LBA bits 24-31
            unsafe { outb(regs::LBA_MID, (lba >> 32) as u8) };   // LBA bits 32-39
            unsafe { outb(regs::LBA_HIGH, (lba >> 40) as u8) };  // LBA bits 40-47
            unsafe { outb(regs::DRIVE_HEAD, 0x40 | self.drive_sel) };
            unsafe { outb(regs::SECTOR_COUNT, 1) };
            unsafe { outb(regs::LBA_LOW, lba as u8) };           // LBA bits 0-7
            unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };    // LBA bits 8-15
            unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };  // LBA bits 16-23
            unsafe { outb(regs::DRIVE_HEAD, 0x40 | self.drive_sel) };
            unsafe { outb(regs::COMMAND, cmd::WRITE_SECTORS_EXT) };
        } else {
            // LBA28: 28-bit LBA in CHS-compatible register layout
            unsafe { outb(regs::SECTOR_COUNT, 1) };
            unsafe { outb(regs::LBA_LOW, lba as u8) };
            unsafe { outb(regs::LBA_MID, (lba >> 8) as u8) };
            unsafe { outb(regs::LBA_HIGH, (lba >> 16) as u8) };
            unsafe { outb(regs::DRIVE_HEAD, self.drive_sel | ((lba >> 24) as u8)) };
            unsafe { outb(regs::COMMAND, cmd::WRITE_SECTORS) };
        }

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

    fn flush(&mut self) -> Result<(), BlockError> {
        if !self.identified {
            return Err(BlockError::NotReady);
        }
        self.flush_cache()
    }
}

impl Default for AtaPio {
    fn default() -> Self {
        Self::new()
    }
}
