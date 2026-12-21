//! Baseline JPEG entropy scan decoding.
//!
//! Decodes each MCU's Huffman-coded blocks, dequantizes them, runs the 8x8
//! IDCT and writes the resulting samples into per-component planes. Restart
//! markers are consumed at MCU interval boundaries and reset DC predictors.

use super::bitreader::BitReader;
use super::color;
use super::idct::idct_8x8;
use super::parser::{Component, JpegDecoder};
use super::tables::HuffmanTable;
use super::{RgbFrame, ZIGZAG};

/// Bound on dequantized coefficients; keeps IDCT i64 sums inside range while
/// staying far above any valid 8-bit baseline JPEG coefficient.
const MAX_COEFFICIENT: i32 = 1 << 20;

/// Decode all MCUs of the single interleaved scan and render RGB24.
pub(super) fn decode_scan(
    state: &mut JpegDecoder,
    scan_components: &[usize],
    entropy: &[u8],
) -> Result<RgbFrame, &'static str> {
    let mut reader = BitReader::new(entropy);
    let mcu_cols = state.mcu_cols;
    let mcu_rows = state.mcu_rows;
    let restart_interval = state.restart_interval as usize;

    {
        let dc_tables = &state.dc_tables;
        let ac_tables = &state.ac_tables;
        let quant_tables = &state.quant;
        let components = &mut state.components;
        let mut mcu_index = 0usize;

        for mcu_y in 0..mcu_rows {
            for mcu_x in 0..mcu_cols {
                if restart_interval != 0
                    && mcu_index != 0
                    && mcu_index.is_multiple_of(restart_interval)
                {
                    let restart_index = ((mcu_index / restart_interval - 1) % 8) as u8;
                    reader.expect_restart_marker(restart_index)?;
                    for component in components.iter_mut() {
                        component.dc_pred = 0;
                    }
                }

                for &component_index in scan_components {
                    let component = components
                        .get_mut(component_index)
                        .ok_or("JPEG: scan component index out of range")?;
                    let dc_table = dc_tables
                        .get(component.dc_table as usize)
                        .ok_or("JPEG: DC table index out of range")?;
                    let ac_table = ac_tables
                        .get(component.ac_table as usize)
                        .ok_or("JPEG: AC table index out of range")?;
                    let quant_table = quant_tables
                        .get(component.quant_table as usize)
                        .ok_or("JPEG: quantization table index out of range")?;

                    for vertical in 0..component.v as usize {
                        for horizontal in 0..component.h as usize {
                            let mut coefficients = [0i32; 64];
                            decode_block(
                                &mut reader,
                                &mut component.dc_pred,
                                dc_table,
                                ac_table,
                                quant_table,
                                &mut coefficients,
                            )?;
                            let pixels = idct_8x8(&coefficients);
                            let block_x =
                                (mcu_x * component.h as usize + horizontal) * 8;
                            let block_y =
                                (mcu_y * component.v as usize + vertical) * 8;
                            write_block(component, block_x, block_y, &pixels)?;
                        }
                    }
                }
                mcu_index += 1;
            }
        }
    }

    color::render(state)
}

fn decode_block(
    reader: &mut BitReader,
    dc_pred: &mut i32,
    dc_table: &HuffmanTable,
    ac_table: &HuffmanTable,
    quant_table: &[u16; 64],
    coefficients: &mut [i32; 64],
) -> Result<(), &'static str> {
    let dc_category = dc_table.decode(reader)?;
    if dc_category > 15 {
        return Err("JPEG: invalid DC coefficient category");
    }
    let dc_diff = reader.receive(dc_category)?;
    let predictor = dc_pred
        .checked_add(dc_diff)
        .ok_or("JPEG: DC predictor overflow")?;
    *dc_pred = predictor;
    let dc_value = predictor
        .checked_mul(quant_table[0] as i32)
        .ok_or("JPEG: DC coefficient overflow")?;
    if !(-MAX_COEFFICIENT..=MAX_COEFFICIENT).contains(&dc_value) {
        return Err("JPEG: DC coefficient out of range");
    }
    coefficients[0] = dc_value;

    let mut zigzag_index = 1usize;
    while zigzag_index < 64 {
        let symbol = ac_table.decode(reader)?;
        if symbol == 0x00 {
            break;
        }
        if symbol == 0xF0 {
            zigzag_index = zigzag_index
                .checked_add(16)
                .ok_or("JPEG: AC zero run overflow")?;
            if zigzag_index > 64 {
                return Err("JPEG: AC zero run exceeds block");
            }
            continue;
        }
        let run = (symbol >> 4) as usize;
        let size = symbol & 0x0F;
        if size == 0 {
            return Err("JPEG: invalid AC run/size symbol");
        }
        zigzag_index = zigzag_index
            .checked_add(run)
            .ok_or("JPEG: AC run overflow")?;
        if zigzag_index >= 64 {
            return Err("JPEG: AC coefficient index out of range");
        }
        let value = reader.receive(size)?;
        let natural_index = ZIGZAG[zigzag_index];
        let dequantized = value
            .checked_mul(quant_table[natural_index] as i32)
            .ok_or("JPEG: AC coefficient overflow")?;
        if !(-MAX_COEFFICIENT..=MAX_COEFFICIENT).contains(&dequantized) {
            return Err("JPEG: AC coefficient out of range");
        }
        coefficients[natural_index] = dequantized;
        zigzag_index += 1;
    }
    Ok(())
}

fn write_block(
    component: &mut Component,
    block_x: usize,
    block_y: usize,
    pixels: &[u8; 64],
) -> Result<(), &'static str> {
    for row in 0..8usize {
        let start = (block_y + row)
            .checked_mul(component.plane_width)
            .and_then(|value| value.checked_add(block_x))
            .ok_or("JPEG: component block offset overflow")?;
        let end = start
            .checked_add(8)
            .ok_or("JPEG: component block offset overflow")?;
        let destination = component
            .plane
            .get_mut(start..end)
            .ok_or("JPEG: component block write out of bounds")?;
        destination.copy_from_slice(&pixels[row * 8..row * 8 + 8]);
    }
    Ok(())
}
