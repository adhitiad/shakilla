//! Entropy-coded data bit reader for baseline JPEG.
//!
//! Reads MSB-first bits from a byte-stuffed entropy stream (`0xFF 0x00` is a
//! literal `0xFF`) and exposes restart-marker alignment.

/// Bit reader over the entropy-coded segment after an SOS header.
pub(super) struct BitReader<'a> {
    data: &'a [u8],
    pos: usize,
    bit_buf: u8,
    bits_left: u8,
}

impl<'a> BitReader<'a> {
    /// Start reading entropy-coded bytes at `data[0]`.
    pub(super) const fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            pos: 0,
            bit_buf: 0,
            bits_left: 0,
        }
    }

    /// Read one bit, MSB-first.
    pub(super) fn read_bit(&mut self) -> Result<u8, &'static str> {
        if self.bits_left == 0 {
            self.bit_buf = self.next_entropy_byte()?;
            self.bits_left = 8;
        }
        self.bits_left -= 1;
        Ok((self.bit_buf >> self.bits_left) & 1)
    }

    /// Read `count` bits (up to 16) as an unsigned value.
    pub(super) fn read_bits(&mut self, count: u8) -> Result<u32, &'static str> {
        if count > 16 {
            return Err("JPEG: bit count exceeds 16");
        }
        let mut value = 0u32;
        for _ in 0..count {
            value = (value << 1) | self.read_bit()? as u32;
        }
        Ok(value)
    }

    /// JPEG `EXTEND`: sign-extend a `count`-bit magnitude value.
    pub(super) fn receive(&mut self, count: u8) -> Result<i32, &'static str> {
        if count == 0 {
            return Ok(0);
        }
        if count > 16 {
            return Err("JPEG: coefficient category exceeds 16 bits");
        }
        let value = self.read_bits(count)? as i32;
        let threshold = 1i32 << (count - 1);
        if value < threshold {
            Ok(value - ((1i32 << count) - 1))
        } else {
            Ok(value)
        }
    }

    /// Discard padding bits and consume the next expected RST marker.
    pub(super) fn expect_restart_marker(&mut self, index: u8) -> Result<(), &'static str> {
        // Remaining low bits of the previous entropy byte are padding.
        self.bits_left = 0;
        self.bit_buf = 0;

        let first = self.next_raw_byte()?;
        if first != 0xFF {
            return Err("JPEG: expected restart marker prefix");
        }
        loop {
            let marker = self.next_raw_byte()?;
            if marker == 0xFF {
                continue;
            }
            if marker == 0xD0 + (index & 7) {
                return Ok(());
            }
            return Err("JPEG: wrong or missing restart marker");
        }
    }

    fn next_raw_byte(&mut self) -> Result<u8, &'static str> {
        let byte = *self
            .data
            .get(self.pos)
            .ok_or("JPEG: truncated entropy data")?;
        self.pos += 1;
        Ok(byte)
    }

    fn next_entropy_byte(&mut self) -> Result<u8, &'static str> {
        let byte = self.next_raw_byte()?;
        if byte != 0xFF {
            return Ok(byte);
        }
        let mut next = self.next_raw_byte()?;
        while next == 0xFF {
            next = self.next_raw_byte()?;
        }
        if next == 0x00 {
            Ok(0xFF)
        } else {
            Err("JPEG: unexpected marker inside entropy data")
        }
    }
}
