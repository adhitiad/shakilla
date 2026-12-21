//! Fixed-point 8x8 inverse DCT for baseline JPEG.
//!
//! Dequantized coefficients are already in natural row-major order. The
//! transform is separable: an 8-point horizontal IDCT followed by an 8-point
//! vertical IDCT using a cosine basis scaled by 2^16. Input coefficients are
//! bounded by the entropy decoder so the i64 intermediate sums stay in range.

/// Basis table `[frequency][spatial]`, scaled by 2^16:
/// `round(0.5 * C(frequency) * cos((2*spatial + 1) * frequency * pi / 16) * 65536)`.
const BASIS: [[i64; 8]; 8] = [
    [23170, 23170, 23170, 23170, 23170, 23170, 23170, 23170],
    [32138, 27246, 18205, 6393, -6393, -18205, -27246, -32138],
    [30274, 12540, -12540, -30274, -30274, -12540, 12540, 30274],
    [27246, -6393, -32138, -18205, 18205, 32138, 6393, -27246],
    [23170, -23170, -23170, 23170, 23170, -23170, -23170, 23170],
    [18205, -32138, 6393, 27246, -27246, -6393, 32138, -18205],
    [12540, -30274, 30274, -12540, -12540, 30274, -30274, 12540],
    [6393, -18205, 27246, -32138, 32138, -27246, 18205, -6393],
];

/// Two passes of a 2^16-scaled basis produce a 2^32 scale factor.
const OUTPUT_SHIFT: u32 = 32;
/// Round-to-nearest bias for the final shift.
const OUTPUT_ROUND: i64 = 1 << 31;
/// JPEG samples are level-shifted by 128 around zero.
const LEVEL_SHIFT: i64 = 128;

/// Transform one dequantized 8x8 block into 8-bit spatial samples.
pub(super) fn idct_8x8(coeffs: &[i32; 64]) -> [u8; 64] {
    let mut temp = [0i64; 64];
    for row in 0..8usize {
        for x in 0..8usize {
            let mut sum = 0i64;
            for freq in 0..8usize {
                sum += BASIS[freq][x] * coeffs[row * 8 + freq] as i64;
            }
            temp[row * 8 + x] = sum;
        }
    }

    let mut out = [0u8; 64];
    for y in 0..8usize {
        for x in 0..8usize {
            let mut sum = 0i64;
            for freq in 0..8usize {
                sum += BASIS[freq][y] * temp[freq * 8 + x];
            }
            let sample = ((sum + OUTPUT_ROUND) >> OUTPUT_SHIFT) + LEVEL_SHIFT;
            out[y * 8 + x] = if sample < 0 {
                0
            } else if sample > 255 {
                255
            } else {
                sample as u8
            };
        }
    }
    out
}
