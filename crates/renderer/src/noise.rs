//! Deterministic, bounded CPU noise-tile generator for reusable overlay textures.
//!
//! Tiles are generated once and cached in [`crate::RenderCache`] so adapters can
//! upload them to a single `gdk4::MemoryTexture` and repeat them without any
//! per-frame allocation or shader compilation.

use crate::error::{RenderError, Result};
use crate::pipeline::NoiseAlgorithm;

/// Hard ceiling on tile dimension to prevent memory exhaustion from untrusted themes.
pub const MAX_NOISE_TILE_SIZE: u32 = 256;

/// Cache key identifying a procedural noise texture.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct NoiseTileKey {
    /// Tile width and height in pixels (`16..=MAX_NOISE_TILE_SIZE`).
    pub size: u32,
    /// Procedural noise algorithm.
    pub algorithm: NoiseAlgorithm,
    /// Integer grain cell size (`1..=8`).
    pub grain_size: u32,
    /// Deterministic PRNG seed.
    pub seed: u64,
    /// Monochrome luminance vs. RGB grain.
    pub monochrome: bool,
    /// Quantized alpha intensity (`0..=255`).
    pub alpha: u8,
}

/// Premultiplied-ready RGBA8 tileable noise texture buffer.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoiseTile {
    /// Tile width in pixels.
    pub width: u32,
    /// Tile height in pixels.
    pub height: u32,
    /// Row stride in bytes (`width * 4`).
    pub stride: usize,
    /// Tightly packed RGBA8 pixel data (`width * height * 4` bytes).
    pub rgba: Vec<u8>,
}

/// Generate a deterministic tileable [`NoiseTile`] from `key`.
pub fn generate_noise_tile(key: NoiseTileKey) -> Result<NoiseTile> {
    if !(16..=MAX_NOISE_TILE_SIZE).contains(&key.size) {
        return Err(RenderError::InvalidParameter {
            field: "noise.tile_size",
            message: format!(
                "must be within 16..={MAX_NOISE_TILE_SIZE} (got {})",
                key.size
            ),
        });
    }
    if !(1..=8).contains(&key.grain_size) {
        return Err(RenderError::InvalidParameter {
            field: "noise.grain_size",
            message: format!("must be within 1..=8 (got {})", key.grain_size),
        });
    }

    let size = key.size as usize;
    let stride = size * 4;
    let mut rgba = vec![0u8; stride * size];
    let cell = key.grain_size;

    for y in 0..key.size {
        for x in 0..key.size {
            let cx = x / cell;
            let cy = y / cell;
            let idx = (y as usize) * stride + (x as usize) * 4;

            let base = hash_pixel(cx, cy, key.seed, 0);
            let lum = match key.algorithm {
                NoiseAlgorithm::Value => base,
                NoiseAlgorithm::BlueNoiseApprox => {
                    // High-pass blend with neighbors for crisper film grain feel.
                    let right = hash_pixel(cx.wrapping_add(1), cy, key.seed, 0);
                    let down = hash_pixel(cx, cy.wrapping_add(1), key.seed, 0);
                    let avg = (u16::from(right) + u16::from(down)) / 2;
                    let diff = i32::from(base) - i32::from(avg) / 2 + 64;
                    diff.clamp(0, 255) as u8
                }
            };

            if key.monochrome {
                rgba[idx] = lum;
                rgba[idx + 1] = lum;
                rgba[idx + 2] = lum;
            } else {
                rgba[idx] = lum;
                rgba[idx + 1] = hash_pixel(cx, cy, key.seed, 1);
                rgba[idx + 2] = hash_pixel(cx, cy, key.seed, 2);
            }
            rgba[idx + 3] = key.alpha;
        }
    }

    Ok(NoiseTile {
        width: key.size,
        height: key.size,
        stride,
        rgba,
    })
}

fn hash_pixel(x: u32, y: u32, seed: u64, channel: u64) -> u8 {
    // SplitMix64-inspired deterministic hash (fast, zero allocations, non-crypto).
    let mut z = seed
        ^ (u64::from(x).wrapping_mul(0x9e37_79b9_7f4a_7c15))
        ^ (u64::from(y).wrapping_mul(0xbf58_476d_1ce4_e5b9))
        ^ channel.wrapping_mul(0x94d0_49bb_1331_11eb);
    z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    z ^= z >> 31;
    (z & 0xff) as u8
}
