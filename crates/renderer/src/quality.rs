//! Performance and effect-budget profiles for rendering backends.

/// Runtime rendering quality profile controlling effect cost and resource usage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum QualityProfile {
    /// Enable all effects supported by the active rendering backend.
    #[default]
    Full,
    /// Reduce GPU/memory pressure: disable distortion/refraction/aberration/shaders
    /// and cap blur radii.
    ReducedEffects,
    /// Minimal cost mode: keep zero-overhead CSS palettes, gradients, and tints;
    /// disable blur, noise, lighting, distortion, and shader passes.
    LowPerformance,
}

impl QualityProfile {
    /// Ordered list of all quality profiles.
    pub const ALL: [Self; 3] = [Self::Full, Self::ReducedEffects, Self::LowPerformance];

    /// Short human-readable label for UI/logs.
    pub fn label(self) -> &'static str {
        match self {
            Self::Full => "Full",
            Self::ReducedEffects => "Reduced Effects",
            Self::LowPerformance => "Low Performance",
        }
    }

    /// Maximum allowed local blur radius in logical pixels under this profile.
    /// Returns `0.0` when blur is disabled by the profile.
    pub fn max_blur_radius_px(self) -> f32 {
        match self {
            Self::Full => 128.0,
            Self::ReducedEffects => 16.0,
            Self::LowPerformance => 0.0,
        }
    }

    /// Whether procedural noise texture overlays are permitted under this profile.
    pub fn allows_noise(self) -> bool {
        matches!(self, Self::Full | Self::ReducedEffects)
    }

    /// Whether specular lighting overlays are permitted under this profile.
    pub fn allows_lighting(self) -> bool {
        matches!(self, Self::Full | Self::ReducedEffects)
    }

    /// Whether heavy local post-processing (refraction, distortion, chromatic
    /// aberration, custom shaders) is permitted under this profile.
    pub fn allows_heavy_effects(self) -> bool {
        matches!(self, Self::Full)
    }
}
