//! Bounded resource cache for compiled render outputs and procedural noise tiles.

use std::collections::{BTreeMap, HashMap};

use onlyfox_theme_engine::ResolvedVariant;

use crate::error::Result;
use crate::noise::{NoiseTile, NoiseTileKey, generate_noise_tile};
use crate::output::RenderOutput;
use crate::quality::QualityProfile;

/// Key uniquely identifying a compiled [`RenderOutput`].
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RenderCacheKey {
    /// Theme identifier.
    pub theme_id: String,
    /// Theme semantic version string.
    pub theme_version: String,
    /// Concrete resolved variant.
    pub variant: ResolvedVariant,
    /// Rendering backend identifier.
    pub backend_id: &'static str,
    /// Active quality profile.
    pub quality: QualityProfile,
    /// Fingerprint of the ordered effect pipeline.
    pub pipeline_hash: u64,
}

/// Snapshot of cache efficiency metrics.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct CacheStats {
    /// Number of cached [`RenderOutput`] entries.
    pub output_entries: usize,
    /// Number of cached [`NoiseTile`] buffers.
    pub noise_entries: usize,
    /// Total pixel bytes held in cached noise tiles.
    pub noise_bytes: usize,
    /// Total cache hits.
    pub hits: u64,
    /// Total cache misses.
    pub misses: u64,
}

/// Bounded in-memory cache avoiding redundant CSS compilation and tile generation.
pub struct RenderCache {
    max_outputs: usize,
    max_noise_tiles: usize,
    outputs: HashMap<RenderCacheKey, RenderOutput>,
    noise_tiles: BTreeMap<NoiseTileKey, NoiseTile>,
    hits: u64,
    misses: u64,
}

impl Default for RenderCache {
    fn default() -> Self {
        Self::new(16, 8)
    }
}

impl RenderCache {
    /// Create a cache with explicit entry ceilings.
    pub fn new(max_outputs: usize, max_noise_tiles: usize) -> Self {
        Self {
            max_outputs: max_outputs.max(1),
            max_noise_tiles: max_noise_tiles.max(1),
            outputs: HashMap::new(),
            noise_tiles: BTreeMap::new(),
            hits: 0,
            misses: 0,
        }
    }

    /// Look up a cached [`RenderOutput`].
    pub fn get_output(&mut self, key: &RenderCacheKey) -> Option<&RenderOutput> {
        if self.outputs.contains_key(key) {
            self.hits += 1;
            self.outputs.get(key)
        } else {
            self.misses += 1;
            None
        }
    }

    /// Store a compiled [`RenderOutput`], evicting when over capacity.
    pub fn insert_output(&mut self, key: RenderCacheKey, output: RenderOutput) {
        if self.outputs.len() >= self.max_outputs && !self.outputs.contains_key(&key) {
            self.outputs.clear();
        }
        self.outputs.insert(key, output);
    }

    /// Retrieve a cached [`NoiseTile`] or generate and cache it once.
    pub fn get_or_generate_noise(&mut self, key: NoiseTileKey) -> Result<&NoiseTile> {
        if self.noise_tiles.contains_key(&key) {
            self.hits += 1;
        } else {
            self.misses += 1;
            if self.noise_tiles.len() >= self.max_noise_tiles {
                self.noise_tiles.clear();
            }
            let tile = generate_noise_tile(key)?;
            self.noise_tiles.insert(key, tile);
        }
        self.noise_tiles
            .get(&key)
            .ok_or_else(|| crate::error::RenderError::InvalidParameter {
                field: "noise.cache",
                message: "unexpected cache eviction".to_owned(),
            })
    }

    /// Return current cache metrics.
    pub fn stats(&self) -> CacheStats {
        CacheStats {
            output_entries: self.outputs.len(),
            noise_entries: self.noise_tiles.len(),
            noise_bytes: self.noise_tiles.values().map(|t| t.rgba.len()).sum(),
            hits: self.hits,
            misses: self.misses,
        }
    }

    /// Release all cached outputs and pixel buffers immediately.
    pub fn clear(&mut self) {
        self.outputs.clear();
        self.noise_tiles.clear();
    }
}

// Implement Ord for NoiseTileKey so BTreeMap keying works deterministically.
impl Ord for NoiseTileKey {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        (
            self.size,
            self.algorithm as u8,
            self.grain_size,
            self.seed,
            self.monochrome,
            self.alpha,
        )
            .cmp(&(
                other.size,
                other.algorithm as u8,
                other.grain_size,
                other.seed,
                other.monochrome,
                other.alpha,
            ))
    }
}

impl PartialOrd for NoiseTileKey {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}
