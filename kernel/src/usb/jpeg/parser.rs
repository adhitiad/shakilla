//! Baseline JPEG header parser and decoder state.
//!
//! Parses SOI, DQT, DHT, SOF0, DRI and SOS segments, validates the baseline
//! sequential constraints and hands the entropy scan to `scan`.

use alloc::{vec, vec::Vec};

use super::scan;
use super::tables::{install_standard_tables, HuffmanTable};
use super::{RgbFrame, MAX_PIXELS, ZIGZAG};

const MARKER_SOF0: u8 = 0xC0;
const MARKER_DHT: u8 = 0xC4;
const MARKER_SOI: u8 = 0xD8;
const MARKER_EOI: u8 = 0xD9;
const MARKER_SOS: u8 = 0xDA;
const MARKER_DQT: u8 = 0xDB;
const MARKER_DRI: u8 = 0xDD;

/// One frame component and its decoded sample plane.
pub(super) struct Component {
    pub(super) id: u8,
    pub(super) h: u8,
    pub(super) v: u8,
    pub(super) quant_table: u8,
    pub(super) dc_table: u8,
    pub(super) ac_table: u8,
    pub(super) dc_pred: i32,
    pub(super) plane: Vec<u8>,
    pub(super) plane_width: usize,
    pub(super) plane_height: usize,
}

/// Mutable state shared by header parsing, scan decoding and color conversion.
pub(super) struct JpegDecoder {
    pub(super) width: u16,
    pub(super) height: u16,
    pub(super) h_max: u8,
    pub(super) v_max: u8,
    pub(super) mcu_cols: usize,
    pub(super) mcu_rows: usize,
    pub(super) components: Vec<Component>,
    pub(super) quant: [[u16; 64]; 4],
    pub(super) quant_defined: [bool; 4],
    pub(super) dc_tables: [HuffmanTable; 4],
    pub(super) ac_tables: [HuffmanTable; 4],
    pub(super) restart_interval: u16,
    pub(super) frame_seen: bool,
}

impl JpegDecoder {
    fn new() -> Result<Self, &'static str> {
        let mut dc = [HuffmanTable::empty(); 4];
        let mut ac = [HuffmanTable::empty(); 4];
        install_standard_tables(&mut dc, &mut ac)?;
        Ok(Self {
            width: 0,
            height: 0,
            h_max: 1,
            v_max: 1,
            mcu_cols: 0,
            mcu_rows: 0,
            components: Vec::new(),
            quant: [[0u16; 64]; 4],
            quant_defined: [false; 4],
            dc_tables: dc,
            ac_tables: ac,
            restart_interval: 0,
            frame_seen: false,
        })
    }

    fn parse_sof(
        &mut self,
        payload: &[u8],
        expected: Option<(u16, u16)>,
    ) -> Result<(), &'static str> {
        if self.frame_seen {
            return Err("JPEG: multiple SOF segments");
        }
        if payload.len() < 6 {
            return Err("JPEG: SOF segment too short");
        }
        if payload[0] != 8 {
            return Err("JPEG: only 8-bit sample precision is supported");
        }
        let height = u16::from_be_bytes([payload[1], payload[2]]);
        let width = u16::from_be_bytes([payload[3], payload[4]]);
        let component_count = payload[5] as usize;
        if width == 0 || height == 0 {
            return Err("JPEG: zero frame dimension");
        }
        if component_count != 1 && component_count != 3 {
            return Err("JPEG: only grayscale and 3-component images are supported");
        }
        if payload.len() != 6 + component_count * 3 {
            return Err("JPEG: malformed SOF component count");
        }
        let pixel_count = width as usize * height as usize;
        if pixel_count > MAX_PIXELS {
            return Err("JPEG: frame exceeds pixel limit");
        }
        if let Some((expected_width, expected_height)) = expected {
            if width != expected_width || height != expected_height {
                return Err("JPEG: dimensions do not match negotiated stream");
            }
        }

        let mut components: Vec<Component> = Vec::new();
        let mut h_max = 1u8;
        let mut v_max = 1u8;
        for index in 0..component_count {
            let base = 6 + index * 3;
            let id = payload[base];
            let sampling = payload[base + 1];
            let h = sampling >> 4;
            let v = sampling & 0x0F;
            let quant_table = payload[base + 2];
            if h == 0 || h > 4 || v == 0 || v > 4 {
                return Err("JPEG: invalid component sampling factor");
            }
            if component_count == 1 && (h != 1 || v != 1) {
                return Err("JPEG: unsupported grayscale sampling factor");
            }
            if quant_table >= 4 {
                return Err("JPEG: invalid quantization table selector");
            }
            if components.iter().any(|component| component.id == id) {
                return Err("JPEG: duplicate component identifier");
            }
            if h > h_max {
                h_max = h;
            }
            if v > v_max {
                v_max = v;
            }
            components.push(Component {
                id,
                h,
                v,
                quant_table,
                dc_table: 0,
                ac_table: 0,
                dc_pred: 0,
                plane: Vec::new(),
                plane_width: 0,
                plane_height: 0,
            });
        }

        self.width = width;
        self.height = height;
        self.h_max = h_max;
        self.v_max = v_max;
        let mcu_width = 8usize * h_max as usize;
        let mcu_height = 8usize * v_max as usize;
        self.mcu_cols = (width as usize).div_ceil(mcu_width);
        self.mcu_rows = (height as usize).div_ceil(mcu_height);
        self.components = components;
        self.frame_seen = true;
        Ok(())
    }

    fn parse_dqt(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let mut offset = 0usize;
        while offset < payload.len() {
            let pq_tq = payload[offset];
            offset += 1;
            let precision = pq_tq >> 4;
            let id = (pq_tq & 0x0F) as usize;
            if precision > 1 || id >= 4 {
                return Err("JPEG: invalid quantization table header");
            }
            let byte_count = if precision == 0 { 64 } else { 128 };
            let end = offset
                .checked_add(byte_count)
                .ok_or("JPEG: quantization table overflow")?;
            let raw = payload
                .get(offset..end)
                .ok_or("JPEG: truncated quantization table")?;
            let mut table = [0u16; 64];
            for zigzag_index in 0..64usize {
                let value = if precision == 0 {
                    raw[zigzag_index] as u16
                } else {
                    let pair = &raw[zigzag_index * 2..zigzag_index * 2 + 2];
                    u16::from_be_bytes([pair[0], pair[1]])
                };
                if value == 0 {
                    return Err("JPEG: zero quantization value");
                }
                table[ZIGZAG[zigzag_index]] = value;
            }
            self.quant[id] = table;
            self.quant_defined[id] = true;
            offset = end;
        }
        Ok(())
    }

    fn parse_dht(&mut self, payload: &[u8]) -> Result<(), &'static str> {
        let mut offset = 0usize;
        while offset < payload.len() {
            let tc_th = payload[offset];
            offset += 1;
            let class = tc_th >> 4;
            let id = (tc_th & 0x0F) as usize;
            if class > 1 || id >= 4 {
                return Err("JPEG: invalid Huffman table header");
            }
            let bits_end = offset
                .checked_add(16)
                .ok_or("JPEG: Huffman table overflow")?;
            let bits = payload
                .get(offset..bits_end)
                .ok_or("JPEG: truncated Huffman code lengths")?;
            let mut symbol_count = 0usize;
            for &count in bits {
                symbol_count += count as usize;
            }
            if symbol_count == 0 || symbol_count > 256 {
                return Err("JPEG: invalid Huffman symbol count");
            }
            let values_end = bits_end
                .checked_add(symbol_count)
                .ok_or("JPEG: Huffman table overflow")?;
            let values = payload
                .get(bits_end..values_end)
                .ok_or("JPEG: truncated Huffman symbol list")?;
            let table = HuffmanTable::from_counts(bits, values)?;
            if class == 0 {
                self.dc_tables[id] = table;
            } else {
                self.ac_tables[id] = table;
            }
            offset = values_end;
        }
        Ok(())
    }

    fn parse_sos(&mut self, payload: &[u8]) -> Result<Vec<usize>, &'static str> {
        if !self.frame_seen {
            return Err("JPEG: SOS before SOF");
        }
        if payload.len() < 4 {
            return Err("JPEG: SOS segment too short");
        }
        let scan_count = payload[0] as usize;
        if payload.len() != 1 + 2 * scan_count + 3 {
            return Err("JPEG: malformed SOS component count");
        }
        if scan_count != self.components.len() {
            return Err("JPEG: only single interleaved scans are supported");
        }
        let spectral_start = payload[1 + 2 * scan_count];
        let spectral_end = payload[2 + 2 * scan_count];
        let approximation = payload[3 + 2 * scan_count];
        if spectral_start != 0 || spectral_end != 63 || approximation != 0 {
            return Err("JPEG: only baseline sequential scans are supported");
        }

        let mut scan_indices: Vec<usize> = Vec::new();
        for index in 0..scan_count {
            let component_id = payload[1 + 2 * index];
            let table_selector = payload[2 + 2 * index];
            let dc_table = (table_selector >> 4) as usize;
            let ac_table = (table_selector & 0x0F) as usize;
            if dc_table >= 4 || ac_table >= 4 {
                return Err("JPEG: invalid scan Huffman table selector");
            }
            let component_index = self
                .components
                .iter()
                .position(|component| component.id == component_id)
                .ok_or("JPEG: scan references an unknown component")?;
            if scan_indices.contains(&component_index) {
                return Err("JPEG: duplicate component in scan");
            }
            let component = &mut self.components[component_index];
            let quant_table = component.quant_table as usize;
            if !self.quant_defined[quant_table] {
                return Err("JPEG: missing quantization table for component");
            }
            if !self.dc_tables[dc_table].is_valid() || !self.ac_tables[ac_table].is_valid() {
                return Err("JPEG: missing Huffman table for component");
            }
            component.dc_table = dc_table as u8;
            component.ac_table = ac_table as u8;
            scan_indices.push(component_index);
        }

        let mcu_cols = self.mcu_cols;
        let mcu_rows = self.mcu_rows;
        for component in &mut self.components {
            let plane_width = mcu_cols
                .checked_mul(component.h as usize)
                .and_then(|value| value.checked_mul(8))
                .ok_or("JPEG: component plane width overflow")?;
            let plane_height = mcu_rows
                .checked_mul(component.v as usize)
                .and_then(|value| value.checked_mul(8))
                .ok_or("JPEG: component plane height overflow")?;
            let plane_len = plane_width
                .checked_mul(plane_height)
                .ok_or("JPEG: component plane size overflow")?;
            component.plane = vec![0; plane_len];
            component.plane_width = plane_width;
            component.plane_height = plane_height;
            component.dc_pred = 0;
        }

        Ok(scan_indices)
    }
}

/// Decode a baseline JPEG into an RGB24 frame.
pub(super) fn decode(
    data: &[u8],
    expected: Option<(u16, u16)>,
) -> Result<RgbFrame, &'static str> {
    if data.len() < 2 || data[0] != 0xFF || data[1] != MARKER_SOI {
        return Err("JPEG: missing SOI marker");
    }
    let mut decoder = JpegDecoder::new()?;
    let mut offset = 2usize;

    loop {
        let marker = read_marker(data, &mut offset)?;
        match marker {
            MARKER_SOF0 => {
                let payload = read_segment(data, &mut offset)?;
                decoder.parse_sof(payload, expected)?;
            }
            0xC1..=0xC3 | 0xC5..=0xCF => {
                return Err("JPEG: only baseline SOF0 is supported");
            }
            MARKER_DHT => {
                let payload = read_segment(data, &mut offset)?;
                decoder.parse_dht(payload)?;
            }
            MARKER_DQT => {
                let payload = read_segment(data, &mut offset)?;
                decoder.parse_dqt(payload)?;
            }
            MARKER_DRI => {
                let payload = read_segment(data, &mut offset)?;
                if payload.len() != 2 {
                    return Err("JPEG: invalid DRI segment");
                }
                decoder.restart_interval = u16::from_be_bytes([payload[0], payload[1]]);
            }
            MARKER_SOS => {
                let payload = read_segment(data, &mut offset)?;
                let scan_components = decoder.parse_sos(payload)?;
                return scan::decode_scan(&mut decoder, &scan_components, &data[offset..]);
            }
            0xE0..=0xEF | 0xFE => {
                let _ = read_segment(data, &mut offset)?;
            }
            MARKER_SOI => return Err("JPEG: duplicate SOI marker"),
            MARKER_EOI => return Err("JPEG: EOI before image scan"),
            _ => return Err("JPEG: unsupported marker"),
        }
    }
}

fn read_marker(data: &[u8], offset: &mut usize) -> Result<u8, &'static str> {
    let first = *data
        .get(*offset)
        .ok_or("JPEG: truncated expect-marker prefix")?;
    if first != 0xFF {
        return Err("JPEG: expected marker prefix");
    }
    while *offset < data.len() && data[*offset] == 0xFF {
        *offset += 1;
    }
    let marker = *data
        .get(*offset)
        .ok_or("JPEG: truncated marker")?;
    if marker == 0x00 {
        return Err("JPEG: invalid zero marker");
    }
    *offset += 1;
    Ok(marker)
}

fn read_segment<'a>(data: &'a [u8], offset: &mut usize) -> Result<&'a [u8], &'static str> {
    let start = *offset;
    let end_of_length = start
        .checked_add(2)
        .ok_or("JPEG: segment length offset overflow")?;
    let length_bytes = data
        .get(start..end_of_length)
        .ok_or("JPEG: truncated segment length")?;
    let segment_length = u16::from_be_bytes([length_bytes[0], length_bytes[1]]) as usize;
    if segment_length < 2 {
        return Err("JPEG: segment length smaller than header");
    }
    let end = start
        .checked_add(segment_length)
        .ok_or("JPEG: segment length overflow")?;
    let payload = data
        .get(end_of_length..end)
        .ok_or("JPEG: segment exceeds input length")?;
    *offset = end;
    Ok(payload)
}
