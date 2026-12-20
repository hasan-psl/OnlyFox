//! Composable, validated, declarative effect pipeline.
//!
//! Treats all imported theme/effect configurations as untrusted data:
//! - Hard ceilings on stage count and gradient stops prevent resource DoS.
//! - Every numeric parameter must be finite and within explicit bounds.
//! - No scripts, native libraries, or arbitrary GLSL/WGSL source code accepted.

use std::collections::BTreeSet;

use onlyfox_theme_engine::{
    BackendCapabilities, BlurScope, Capability, Color, EffectFallback, EffectSpec,
};

use crate::error::{RenderError, Result};
use crate::output::DegradedEffect;
use crate::quality::QualityProfile;

/// Maximum number of stages allowed in a single [`EffectPipeline`].
pub const MAX_PIPELINE_STAGES: usize = 32;

/// Maximum number of color stops allowed in a gradient stage.
pub const MAX_GRADIENT_STOPS: usize = 16;

/// Blur algorithm choice.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BlurTechnique {
    /// Standard Gaussian blur (maps to `GskBlurNode` when local).
    #[default]
    Gaussian,
    /// Multi-pass separable box approximation (lower cost where supported).
    BoxApprox,
}

/// Target surface scope for blur effects.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum BlurTarget {
    /// Blur content owned by this application window.
    #[default]
    LocalSurface,
    /// Request desktop compositor backdrop blur behind the window.
    /// Application-local shaders cannot perform this on Wayland.
    CompositorBackground,
}

/// Blend modes supported by [`RenderEffect::ColorTint`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum TintBlendMode {
    /// Standard alpha compositing.
    #[default]
    Normal,
    /// Multiplicative tinting.
    Multiply,
    /// Screen lightening blend.
    Screen,
    /// Overlay contrast blend.
    Overlay,
    /// Soft-light subtle tinting.
    SoftLight,
}

/// Geometry of a [`RenderEffect::Gradient`] stage.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum GradientGeometry {
    /// Linear directional gradient.
    #[default]
    Linear,
    /// Centered radial gradient.
    Radial,
    /// Centered conic sweep gradient.
    Conic,
}

/// Single validated color stop inside a gradient stage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PipelineGradientStop {
    /// Normalized stop position (`0.0..=1.0`).
    pub position: f32,
    /// Stop color.
    pub color: Color,
}

/// Procedural noise generation algorithm.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum NoiseAlgorithm {
    /// Fast deterministic hash value noise.
    #[default]
    Value,
    /// Visually smoother high-frequency grain approximation.
    BlueNoiseApprox,
}

/// Geometric distortion mode.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum DistortionKind {
    /// Outward radial lens distortion.
    #[default]
    Barrel,
    /// Inward radial lens distortion.
    Pincushion,
    /// Sinusoidal wave displacement.
    Wave,
}

/// Consistent, strongly typed effect interface across rendering backends.
#[derive(Debug, Clone, PartialEq)]
pub enum RenderEffect {
    /// Gaussian or alternative blur.
    Blur {
        /// Algorithm preference.
        technique: BlurTechnique,
        /// Window-local vs. compositor-provided backdrop blur.
        target: BlurTarget,
        /// Blur radius in logical pixels (`0.0..=128.0`).
        radius_px: f32,
    },
    /// Solid or blended color tint overlay.
    ColorTint {
        /// Tint color.
        color: Color,
        /// Blend strength (`0.0..=1.0`).
        strength: f32,
        /// Compositing blend mode.
        blend_mode: TintBlendMode,
    },
    /// Linear, radial, or conic gradient overlay.
    Gradient {
        /// Gradient shape.
        geometry: GradientGeometry,
        /// Rotation angle in degrees (`0.0..=360.0`).
        angle_deg: f32,
        /// Ordered color stops (`2..=MAX_GRADIENT_STOPS`).
        stops: Vec<PipelineGradientStop>,
        /// Layer opacity (`0.0..=1.0`).
        opacity: f32,
    },
    /// Deterministic tileable grain/noise texture overlay.
    Noise {
        /// Procedural algorithm.
        algorithm: NoiseAlgorithm,
        /// Overlay opacity/intensity (`0.0..=1.0`).
        intensity: f32,
        /// Logical pixel scale per grain cell (`1.0..=8.0`).
        grain_size_px: f32,
        /// Deterministic seed for cacheable tile generation.
        seed: u64,
        /// Monochrome luminance grain when `true`; RGB grain when `false`.
        monochrome: bool,
    },
    /// Application-local refraction effect (requires dedicated GPU backend).
    Refraction {
        /// Distortion strength (`0.0..=1.0`).
        strength: f32,
        /// Index of refraction (`1.0..=2.5`).
        ior: f32,
    },
    /// Application-local geometric distortion (requires dedicated GPU backend).
    Distortion {
        /// Distortion geometry.
        kind: DistortionKind,
        /// Displacement strength (`-1.0..=1.0`).
        strength: f32,
        /// Spatial frequency for wave modes (`0.0..=32.0`).
        frequency: f32,
    },
    /// Application-local RGB chromatic aberration (requires dedicated GPU backend).
    ChromaticAberration {
        /// Channel separation offset in logical pixels (`0.0..=16.0`).
        offset_px: f32,
        /// Falloff from edges toward center (`0.0..=1.0`).
        radial_falloff: f32,
    },
    /// Directional specular lighting and subtle highlight overlay.
    Lighting {
        /// Light source angle in degrees (`0.0..=360.0`).
        light_angle_deg: f32,
        /// Highlight intensity (`0.0..=1.0`).
        highlight_intensity: f32,
        /// Specular falloff sharpness (`1.0..=128.0`).
        specular_sharpness: f32,
        /// Highlight tint color.
        highlight_color: Color,
    },
}

impl RenderEffect {
    /// Capability required to execute this effect natively.
    pub fn required_capability(&self) -> Capability {
        match self {
            Self::Blur {
                target: BlurTarget::LocalSurface,
                ..
            } => Capability::LocalBlur,
            Self::Blur {
                target: BlurTarget::CompositorBackground,
                ..
            } => Capability::CompositorBackgroundBlur,
            Self::ColorTint { .. } => Capability::ColorTint,
            Self::Gradient { .. } => Capability::Gradients,
            Self::Noise { .. } => Capability::Noise,
            Self::Refraction { .. } | Self::Distortion { .. } => Capability::RefractionDistortion,
            Self::ChromaticAberration { .. } => Capability::ChromaticAberration,
            Self::Lighting { .. } => Capability::Lighting,
        }
    }

    /// Validate all parameter bounds and finiteness.
    pub fn validate(&self) -> Result<()> {
        match self {
            Self::Blur { radius_px, .. } => check_range("blur.radius_px", *radius_px, 0.0, 128.0),
            Self::ColorTint { strength, .. } => {
                check_range("color_tint.strength", *strength, 0.0, 1.0)
            }
            Self::Gradient {
                angle_deg,
                stops,
                opacity,
                ..
            } => {
                check_range("gradient.angle_deg", *angle_deg, 0.0, 360.0)?;
                check_range("gradient.opacity", *opacity, 0.0, 1.0)?;
                if stops.len() < 2 || stops.len() > MAX_GRADIENT_STOPS {
                    return Err(RenderError::InvalidParameter {
                        field: "gradient.stops",
                        message: format!(
                            "must contain between 2 and {MAX_GRADIENT_STOPS} stops (got {})",
                            stops.len()
                        ),
                    });
                }
                let mut prev = -1.0_f32;
                for stop in stops {
                    check_range("gradient.stop.position", stop.position, 0.0, 1.0)?;
                    if stop.position < prev {
                        return Err(RenderError::InvalidParameter {
                            field: "gradient.stops",
                            message: "stops must be sorted in ascending position order".to_owned(),
                        });
                    }
                    prev = stop.position;
                }
                Ok(())
            }
            Self::Noise {
                intensity,
                grain_size_px,
                ..
            } => {
                check_range("noise.intensity", *intensity, 0.0, 1.0)?;
                check_range("noise.grain_size_px", *grain_size_px, 1.0, 8.0)
            }
            Self::Refraction { strength, ior } => {
                check_range("refraction.strength", *strength, 0.0, 1.0)?;
                check_range("refraction.ior", *ior, 1.0, 2.5)
            }
            Self::Distortion {
                strength,
                frequency,
                ..
            } => {
                check_range("distortion.strength", *strength, -1.0, 1.0)?;
                check_range("distortion.frequency", *frequency, 0.0, 32.0)
            }
            Self::ChromaticAberration {
                offset_px,
                radial_falloff,
            } => {
                check_range("chromatic_aberration.offset_px", *offset_px, 0.0, 16.0)?;
                check_range(
                    "chromatic_aberration.radial_falloff",
                    *radial_falloff,
                    0.0,
                    1.0,
                )
            }
            Self::Lighting {
                light_angle_deg,
                highlight_intensity,
                specular_sharpness,
                ..
            } => {
                check_range("lighting.light_angle_deg", *light_angle_deg, 0.0, 360.0)?;
                check_range(
                    "lighting.highlight_intensity",
                    *highlight_intensity,
                    0.0,
                    1.0,
                )?;
                check_range(
                    "lighting.specular_sharpness",
                    *specular_sharpness,
                    1.0,
                    128.0,
                )
            }
        }
    }
}

/// One ordered, toggleable stage in an [`EffectPipeline`].
#[derive(Debug, Clone, PartialEq)]
pub struct PipelineStage {
    /// Unique stage identifier within the pipeline.
    pub id: String,
    /// Enable/disable switch for this stage without removing it from ordering.
    pub enabled: bool,
    /// Effect configuration.
    pub effect: RenderEffect,
    /// Graceful degradation strategy if unsupported by the active backend.
    pub fallback: EffectFallback,
}

/// Declarative, ordered, validated stack of rendering effect stages.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct EffectPipeline {
    stages: Vec<PipelineStage>,
}

/// Pipeline after validation, quality filtering, and backend capability evaluation.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CompiledPipeline {
    /// Ordered stages that will execute natively on the target backend.
    pub active_stages: Vec<PipelineStage>,
    /// Stages skipped because they were explicitly disabled or throttled by quality mode.
    pub skipped_stage_ids: Vec<String>,
    /// Stages degraded because the backend lacks the required capability.
    pub degraded: Vec<DegradedEffect>,
    /// Whether any degraded stage requested solid opaque surfaces as its fallback.
    pub force_solid_surfaces: bool,
    /// Human-readable warnings safe for logs and diagnostics.
    pub warnings: Vec<String>,
}

impl EffectPipeline {
    /// Create an empty pipeline.
    pub fn new() -> Self {
        Self::default()
    }

    /// Construct a pipeline from validated [`PipelineStage`] entries.
    pub fn from_stages(stages: Vec<PipelineStage>) -> Result<Self> {
        let pipeline = Self { stages };
        pipeline.validate()?;
        Ok(pipeline)
    }

    /// Convert a theme manifest's [`EffectSpec`] into an ordered [`EffectPipeline`].
    pub fn from_theme_effects(effects: &EffectSpec) -> Self {
        let mut stages = Vec::new();

        if let Some(blur) = &effects.blur {
            let target = match blur.scope {
                BlurScope::LocalSurface => BlurTarget::LocalSurface,
                BlurScope::CompositorBackground => BlurTarget::CompositorBackground,
            };
            stages.push(PipelineStage {
                id: "theme-blur".to_owned(),
                enabled: true,
                effect: RenderEffect::Blur {
                    technique: BlurTechnique::Gaussian,
                    target,
                    radius_px: blur.radius_px,
                },
                fallback: blur.fallback,
            });
        }

        if let Some(noise) = &effects.noise {
            stages.push(PipelineStage {
                id: "theme-noise".to_owned(),
                enabled: true,
                effect: RenderEffect::Noise {
                    algorithm: NoiseAlgorithm::Value,
                    intensity: noise.intensity,
                    grain_size_px: 1.0,
                    seed: 0x000F_0F01,
                    monochrome: true,
                },
                fallback: noise.fallback,
            });
        }

        if let Some(refraction) = &effects.refraction {
            stages.push(PipelineStage {
                id: "theme-refraction".to_owned(),
                enabled: true,
                effect: RenderEffect::Refraction {
                    strength: refraction.strength,
                    ior: 1.45,
                },
                fallback: refraction.fallback,
            });
        }

        Self { stages }
    }

    /// Append a stage to the end of the pipeline.
    pub fn push_stage(&mut self, stage: PipelineStage) -> Result<()> {
        if self.stages.len() >= MAX_PIPELINE_STAGES {
            return Err(RenderError::InvalidParameter {
                field: "pipeline.stages",
                message: format!("exceeds maximum stage count ({MAX_PIPELINE_STAGES})"),
            });
        }
        if self.stages.iter().any(|s| s.id == stage.id) {
            return Err(RenderError::InvalidParameter {
                field: "pipeline.stage.id",
                message: format!("duplicate stage id '{}'", stage.id),
            });
        }
        if stage.id.trim().is_empty() {
            return Err(RenderError::InvalidParameter {
                field: "pipeline.stage.id",
                message: "stage id must not be empty".to_owned(),
            });
        }
        stage.effect.validate()?;
        self.stages.push(stage);
        Ok(())
    }

    /// Enable or disable a stage by ID. Returns `true` if found.
    pub fn set_enabled(&mut self, id: &str, enabled: bool) -> bool {
        if let Some(stage) = self.stages.iter_mut().find(|s| s.id == id) {
            stage.enabled = enabled;
            true
        } else {
            false
        }
    }

    /// Reorder a stage to `new_index` (clamped to valid range). Returns `true` if found.
    pub fn move_stage(&mut self, id: &str, new_index: usize) -> bool {
        let Some(pos) = self.stages.iter().position(|s| s.id == id) else {
            return false;
        };
        let stage = self.stages.remove(pos);
        let target = new_index.min(self.stages.len());
        self.stages.insert(target, stage);
        true
    }

    /// Read-only view of ordered stages.
    pub fn stages(&self) -> &[PipelineStage] {
        &self.stages
    }

    /// Validate stage count, ID uniqueness, and every stage's effect parameters.
    pub fn validate(&self) -> Result<()> {
        if self.stages.len() > MAX_PIPELINE_STAGES {
            return Err(RenderError::InvalidParameter {
                field: "pipeline.stages",
                message: format!(
                    "contains {} stages (max {MAX_PIPELINE_STAGES})",
                    self.stages.len()
                ),
            });
        }
        let mut seen = BTreeSet::new();
        for stage in &self.stages {
            if stage.id.trim().is_empty() {
                return Err(RenderError::InvalidParameter {
                    field: "pipeline.stage.id",
                    message: "stage id must not be empty".to_owned(),
                });
            }
            if !seen.insert(stage.id.as_str()) {
                return Err(RenderError::InvalidParameter {
                    field: "pipeline.stage.id",
                    message: format!("duplicate stage id '{}'", stage.id),
                });
            }
            stage.effect.validate()?;
        }
        Ok(())
    }

    /// Compile this pipeline against backend capabilities and a [`QualityProfile`].
    pub fn compile(
        &self,
        caps: &BackendCapabilities,
        quality: QualityProfile,
    ) -> Result<CompiledPipeline> {
        self.validate()?;

        let mut compiled = CompiledPipeline::default();

        for stage in &self.stages {
            if !stage.enabled {
                compiled.skipped_stage_ids.push(stage.id.clone());
                continue;
            }

            let mut candidate = stage.clone();

            // Apply quality-profile budgets before checking backend capabilities.
            match &mut candidate.effect {
                RenderEffect::Blur {
                    target: BlurTarget::LocalSurface,
                    radius_px,
                    ..
                } => {
                    let cap = quality.max_blur_radius_px();
                    if cap <= 0.0 {
                        compiled.skipped_stage_ids.push(stage.id.clone());
                        continue;
                    }
                    if *radius_px > cap {
                        *radius_px = cap;
                        compiled.warnings.push(format!(
                            "Stage '{}' blur radius clamped to {cap:.1}px for quality profile '{}'",
                            stage.id,
                            quality.label()
                        ));
                    }
                }
                RenderEffect::Noise { .. } if !quality.allows_noise() => {
                    compiled.skipped_stage_ids.push(stage.id.clone());
                    continue;
                }
                RenderEffect::Lighting { .. } if !quality.allows_lighting() => {
                    compiled.skipped_stage_ids.push(stage.id.clone());
                    continue;
                }
                RenderEffect::Refraction { .. }
                | RenderEffect::Distortion { .. }
                | RenderEffect::ChromaticAberration { .. }
                    if !quality.allows_heavy_effects() =>
                {
                    compiled.skipped_stage_ids.push(stage.id.clone());
                    continue;
                }
                _ => {}
            }

            let required = candidate.effect.required_capability();
            if caps.supports(required) {
                compiled.active_stages.push(candidate);
            } else {
                if candidate.fallback == EffectFallback::SolidSurface {
                    compiled.force_solid_surfaces = true;
                }
                let reason = match required {
                    Capability::CompositorBackgroundBlur => {
                        "compositor-provided background blur is unavailable (application-local shaders cannot sample behind Wayland windows)"
                    }
                    Capability::CustomGpuShaders => {
                        "custom shaders are unavailable (GskGLShader is deprecated since GTK 4.16 and unsupported on ngl/vulkan)"
                    }
                    Capability::RefractionDistortion | Capability::ChromaticAberration => {
                        "effect requires a dedicated GPU shader surface backend not active here"
                    }
                    _ => "required capability is not supported by the active backend",
                };
                compiled.warnings.push(format!(
                    "Stage '{}' ({}) unavailable on '{}' ({reason}); fallback: {:?}",
                    candidate.id,
                    required.label(),
                    caps.backend_name(),
                    candidate.fallback
                ));
                compiled.degraded.push(DegradedEffect {
                    capability: required,
                    fallback: candidate.fallback,
                    reason,
                });
            }
        }

        Ok(compiled)
    }

    /// Compute a stable 64-bit FNV-1a fingerprint used for cache keying.
    pub fn fingerprint(&self) -> u64 {
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        let feed = |hash: &mut u64, bytes: &[u8]| {
            for b in bytes {
                *hash ^= u64::from(*b);
                *hash = hash.wrapping_mul(0x0100_0000_01b3);
            }
        };
        for s in &self.stages {
            feed(&mut h, s.id.as_bytes());
            feed(&mut h, &[u8::from(s.enabled)]);
            feed(
                &mut h,
                format!("{:?}:{:?}", s.effect, s.fallback).as_bytes(),
            );
        }
        h
    }
}

fn check_range(field: &'static str, value: f32, min: f32, max: f32) -> Result<()> {
    if !value.is_finite() || value < min || value > max {
        return Err(RenderError::InvalidParameter {
            field,
            message: format!("value {value} must be finite and within {min}..={max}"),
        });
    }
    Ok(())
}
