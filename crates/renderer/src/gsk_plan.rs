//! Toolkit-agnostic GSK4 render-node planner.
//!
//! Emits a serializable, GTK-free [`GskScenePlan`] describing native GTK4/GSK
//! operations (`BlurNode`, `ColorMatrixNode`, gradient nodes, `BlendNode`,
//! repeated cached `MemoryTexture` noise tiles) so `onlyfox-ui::gsk_adapter`
//! stays a thin, dumb translator.
//!
//! **Honesty note on `GskGLShader`:** Deprecated in GTK 4.16 and unsupported on
//! modern `ngl`/`vulkan` renderers. Therefore [`GskSceneRenderer`] intentionally
//! does **not** advertise `CustomGpuShaders`, `RefractionDistortion`,
//! `ChromaticAberration`, or `CompositorBackgroundBlur`.

use onlyfox_theme_engine::{BackendCapabilities, Capability, Color, ResolvedTheme};

use crate::error::Result;
use crate::noise::NoiseTileKey;
use crate::output::DegradedEffect;
use crate::pipeline::{
    BlurTarget, EffectPipeline, GradientGeometry, PipelineGradientStop, RenderEffect, TintBlendMode,
};
use crate::quality::QualityProfile;

/// Individual native GSK4 scene operation emitted by [`GskSceneRenderer`].
#[derive(Debug, Clone, PartialEq)]
pub enum GskNodeOp {
    /// Maps to `gtk4::Snapshot::push_blur(radius)` (window-local content only).
    LocalBlur {
        /// Blur radius in logical pixels.
        radius_px: f32,
    },
    /// Maps to `gtk4::Snapshot::push_blend` + `append_color`.
    ColorTint {
        /// Tint color.
        color: Color,
        /// Blend opacity (`0.0..=1.0`).
        strength: f32,
        /// Blend mode.
        blend_mode: TintBlendMode,
    },
    /// Maps to `append_linear_gradient`, `append_radial_gradient`, or `append_conic_gradient`.
    Gradient {
        /// Gradient geometry.
        geometry: GradientGeometry,
        /// Rotation angle in degrees.
        angle_deg: f32,
        /// Validated color stops.
        stops: Vec<PipelineGradientStop>,
        /// Opacity multiplier (`0.0..=1.0`).
        opacity: f32,
    },
    /// Maps to a cached `gdk4::MemoryTexture` repeated over surface bounds.
    NoiseOverlay {
        /// Cache key for the reusable procedural tile.
        tile_key: NoiseTileKey,
        /// Overlay intensity (`0.0..=1.0`).
        intensity: f32,
    },
    /// Maps to a directional linear highlight gradient overlay.
    SpecularHighlight {
        /// Light source angle in degrees.
        angle_deg: f32,
        /// Highlight color with pre-applied intensity.
        color: Color,
        /// Sharpness hint (`1.0..=128.0`).
        sharpness: f32,
    },
    /// Maps to `gtk4::Snapshot::push_color_matrix` (brightness/contrast/saturation).
    ColorMatrix {
        /// Brightness multiplier.
        brightness: f32,
        /// Contrast multiplier.
        contrast: f32,
        /// Saturation multiplier.
        saturation: f32,
    },
}

/// Complete GSK4 render-node plan produced without linking `gtk4`/`gsk4`.
#[derive(Debug, Clone, PartialEq)]
pub struct GskScenePlan {
    /// Backend identifier (`"gsk-scene"`).
    pub backend_id: &'static str,
    /// Theme identifier.
    pub theme_id: String,
    /// Quality profile used during planning.
    pub quality: QualityProfile,
    /// Ordered native node operations to execute.
    pub ops: Vec<GskNodeOp>,
    /// Unsupported stages degraded gracefully.
    pub degraded: Vec<DegradedEffect>,
    /// Non-fatal diagnostic warnings.
    pub warnings: Vec<String>,
}

/// Pure-Rust planner targeting GTK4's native `ngl`/`vulkan`-compatible GSK nodes.
#[derive(Debug, Default, Clone, Copy)]
pub struct GskSceneRenderer;

impl GskSceneRenderer {
    /// Create a new [`GskSceneRenderer`].
    pub fn new() -> Self {
        Self
    }

    /// Advertise capabilities genuinely supported via native GSK4 nodes.
    pub fn capabilities(&self) -> BackendCapabilities {
        BackendCapabilities::new(
            "gsk-scene",
            [
                Capability::GtkCss,
                Capability::Palettes,
                Capability::Gradients,
                Capability::SurfaceOpacity,
                Capability::Borders,
                Capability::Shadows,
                Capability::ColorTint,
                Capability::LocalBlur,
                Capability::Noise,
                Capability::Lighting,
                Capability::ColorAdjustments,
            ],
        )
    }

    /// Plan native GSK operations for `theme`, `pipeline`, and `quality`.
    pub fn plan(
        &self,
        theme: &ResolvedTheme,
        pipeline: &EffectPipeline,
        quality: QualityProfile,
    ) -> Result<GskScenePlan> {
        let caps = self.capabilities();
        let compiled = pipeline.compile(&caps, quality)?;
        let mut ops = Vec::with_capacity(compiled.active_stages.len() + 1);

        if let Some(adj) = &theme.effects.color_adjustments {
            ops.push(GskNodeOp::ColorMatrix {
                brightness: adj.brightness,
                contrast: adj.contrast,
                saturation: adj.saturation,
            });
        }

        for stage in compiled.active_stages {
            match stage.effect {
                RenderEffect::Blur {
                    target: BlurTarget::LocalSurface,
                    radius_px,
                    ..
                } => ops.push(GskNodeOp::LocalBlur { radius_px }),
                RenderEffect::ColorTint {
                    color,
                    strength,
                    blend_mode,
                } => ops.push(GskNodeOp::ColorTint {
                    color,
                    strength,
                    blend_mode,
                }),
                RenderEffect::Gradient {
                    geometry,
                    angle_deg,
                    stops,
                    opacity,
                } => ops.push(GskNodeOp::Gradient {
                    geometry,
                    angle_deg,
                    stops,
                    opacity,
                }),
                RenderEffect::Noise {
                    algorithm,
                    intensity,
                    grain_size_px,
                    seed,
                    monochrome,
                } => {
                    let alpha = (intensity * 255.0).round().clamp(0.0, 255.0) as u8;
                    ops.push(GskNodeOp::NoiseOverlay {
                        tile_key: NoiseTileKey {
                            size: 128,
                            algorithm,
                            grain_size: grain_size_px.round().clamp(1.0, 8.0) as u32,
                            seed,
                            monochrome,
                            alpha,
                        },
                        intensity,
                    });
                }
                RenderEffect::Lighting {
                    light_angle_deg,
                    highlight_intensity,
                    specular_sharpness,
                    highlight_color,
                } => ops.push(GskNodeOp::SpecularHighlight {
                    angle_deg: light_angle_deg,
                    color: highlight_color.with_opacity(highlight_intensity),
                    sharpness: specular_sharpness,
                }),
                _ => {}
            }
        }

        Ok(GskScenePlan {
            backend_id: "gsk-scene",
            theme_id: theme.metadata.id.clone(),
            quality,
            ops,
            degraded: compiled.degraded,
            warnings: compiled.warnings,
        })
    }
}
