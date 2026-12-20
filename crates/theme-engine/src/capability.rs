//! Rendering capability discovery and effect degradation model.
//!
//! Explicitly separates three distinct layers:
//! 1. **GTK CSS styling** (palettes, gradients, opacity, borders, shadows).
//! 2. **Application-local rendering** (window-local blur, noise, refraction,
//!    color adjustments, custom shaders). These **cannot** sample arbitrary
//!    desktop content behind a Wayland window.
//! 3. **Compositor-provided effects** (background blur behind a window), which
//!    depend on optional desktop-compositor protocols and are never mandatory.

use std::collections::BTreeSet;

use crate::schema::{BlurScope, EffectFallback, EffectSpec};

/// Individual visual capabilities that a rendering backend may advertise.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    // --- Layer 1: GTK CSS styling ---
    /// Standard GTK CSS stylesheets and semantic colors.
    GtkCss,
    /// Color palette tokens.
    Palettes,
    /// Linear and radial gradients.
    Gradients,
    /// Surface/window opacity.
    SurfaceOpacity,
    /// Borders and corner radii.
    Borders,
    /// Box shadows.
    Shadows,
    /// Solid or blended color tinting.
    ColorTint,

    // --- Layer 2: Application-local rendering (window-local only) ---
    /// Blur over content owned by this application window.
    LocalBlur,
    /// Noise/grain overlay over application surfaces.
    Noise,
    /// Refraction/distortion over application-local textures.
    RefractionDistortion,
    /// Chromatic aberration (RGB channel dispersion over local textures).
    ChromaticAberration,
    /// Specular highlights and directional lighting overlays.
    Lighting,
    /// Post-processing color adjustments (brightness/contrast/saturation).
    ColorAdjustments,
    /// Allow-listed renderer-provided GPU shader profiles.
    CustomGpuShaders,

    // --- Layer 3: Compositor-provided effects (platform-dependent) ---
    /// Desktop compositor background blur behind the window surface.
    /// Impossible via application-local shaders on Wayland.
    CompositorBackgroundBlur,
}

impl Capability {
    /// Human-readable label for diagnostics and logs.
    pub fn label(self) -> &'static str {
        match self {
            Self::GtkCss => "gtk_css",
            Self::Palettes => "palettes",
            Self::Gradients => "gradients",
            Self::SurfaceOpacity => "surface_opacity",
            Self::Borders => "borders",
            Self::Shadows => "shadows",
            Self::ColorTint => "color_tint",
            Self::LocalBlur => "local_blur",
            Self::Noise => "noise",
            Self::RefractionDistortion => "refraction_distortion",
            Self::ChromaticAberration => "chromatic_aberration",
            Self::Lighting => "lighting",
            Self::ColorAdjustments => "color_adjustments",
            Self::CustomGpuShaders => "custom_gpu_shaders",
            Self::CompositorBackgroundBlur => "compositor_background_blur",
        }
    }

    /// Architectural layer owning this capability.
    pub fn layer(self) -> CapabilityLayer {
        match self {
            Self::GtkCss
            | Self::Palettes
            | Self::Gradients
            | Self::SurfaceOpacity
            | Self::Borders
            | Self::Shadows
            | Self::ColorTint => CapabilityLayer::GtkCss,
            Self::LocalBlur
            | Self::Noise
            | Self::RefractionDistortion
            | Self::ChromaticAberration
            | Self::Lighting
            | Self::ColorAdjustments
            | Self::CustomGpuShaders => CapabilityLayer::ApplicationLocal,
            Self::CompositorBackgroundBlur => CapabilityLayer::Compositor,
        }
    }
}

/// Separation between GTK CSS, application-local rendering, and compositor effects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum CapabilityLayer {
    /// Portable GTK4 CSS styling.
    GtkCss,
    /// Window-local rendering effects (cannot read pixels behind Wayland windows).
    ApplicationLocal,
    /// Optional platform/compositor-provided window-backdrop effects.
    Compositor,
}

/// Set of capabilities advertised by a concrete rendering backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct BackendCapabilities {
    supported: BTreeSet<Capability>,
    backend_name: &'static str,
}

impl BackendCapabilities {
    /// Create a capability set for a named backend.
    pub fn new(
        backend_name: &'static str,
        capabilities: impl IntoIterator<Item = Capability>,
    ) -> Self {
        Self {
            supported: capabilities.into_iter().collect(),
            backend_name,
        }
    }

    /// Baseline capabilities guaranteed by pure GTK CSS rendering.
    pub fn gtk_css_baseline() -> Self {
        Self::new(
            "gtk-css",
            [
                Capability::GtkCss,
                Capability::Palettes,
                Capability::Gradients,
                Capability::SurfaceOpacity,
                Capability::Borders,
                Capability::Shadows,
                Capability::ColorTint,
            ],
        )
    }

    /// Name of the backend reporting these capabilities.
    pub fn backend_name(&self) -> &'static str {
        self.backend_name
    }

    /// Check whether `capability` is supported natively by this backend.
    pub fn supports(&self, capability: Capability) -> bool {
        self.supported.contains(&capability)
    }
}

/// Support outcome for a single requested effect.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EffectSupportStatus {
    /// Supported natively by the active rendering backend.
    Supported,
    /// Unsupported natively; will degrade using an explicit fallback.
    Degraded {
        /// Capability that was missing.
        missing: Capability,
        /// Fallback strategy to apply.
        fallback: EffectFallback,
        /// Clear explanation suitable for diagnostics.
        reason: &'static str,
    },
}

/// Evaluation of all optional effects requested by a theme against a backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CapabilityReport {
    /// Effects that the backend can execute natively.
    pub supported_effects: Vec<Capability>,
    /// Effects that will be degraded gracefully.
    pub degraded_effects: Vec<EffectSupportStatus>,
}

/// Evaluate every optional effect declared in `effects` against `caps`.
pub fn evaluate_effects(effects: &EffectSpec, caps: &BackendCapabilities) -> CapabilityReport {
    let mut report = CapabilityReport::default();

    if let Some(blur) = &effects.blur {
        let (cap, reason) = match blur.scope {
            BlurScope::LocalSurface => (
                Capability::LocalBlur,
                "active backend does not support application-local blur",
            ),
            BlurScope::CompositorBackground => (
                Capability::CompositorBackgroundBlur,
                "compositor-provided background blur is unavailable (application-local shaders cannot sample behind Wayland windows)",
            ),
        };
        record(&mut report, caps, cap, blur.fallback, reason);
    }

    if let Some(noise) = &effects.noise {
        record(
            &mut report,
            caps,
            Capability::Noise,
            noise.fallback,
            "active backend does not support noise/grain overlays",
        );
    }

    if let Some(refraction) = &effects.refraction {
        record(
            &mut report,
            caps,
            Capability::RefractionDistortion,
            refraction.fallback,
            "active backend does not support application-local refraction/distortion",
        );
    }

    if let Some(adjust) = &effects.color_adjustments {
        record(
            &mut report,
            caps,
            Capability::ColorAdjustments,
            adjust.fallback,
            "active backend does not support post-processing color adjustments",
        );
    }

    if let Some(shader) = &effects.custom_shader {
        record(
            &mut report,
            caps,
            Capability::CustomGpuShaders,
            shader.fallback,
            "active backend does not support custom GPU shader profiles",
        );
    }

    report
}

fn record(
    report: &mut CapabilityReport,
    caps: &BackendCapabilities,
    cap: Capability,
    fallback: EffectFallback,
    reason: &'static str,
) {
    if caps.supports(cap) {
        report.supported_effects.push(cap);
    } else {
        report.degraded_effects.push(EffectSupportStatus::Degraded {
            missing: cap,
            fallback,
            reason,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::BlurSpec;

    #[test]
    fn gtk_css_baseline_degrades_compositor_blur_explicitly() {
        let caps = BackendCapabilities::gtk_css_baseline();
        let effects = EffectSpec {
            blur: Some(BlurSpec {
                scope: BlurScope::CompositorBackground,
                radius_px: 16.0,
                fallback: EffectFallback::SolidSurface,
            }),
            ..Default::default()
        };

        let report = evaluate_effects(&effects, &caps);
        assert!(report.supported_effects.is_empty());
        assert_eq!(report.degraded_effects.len(), 1);
        assert_eq!(
            Capability::CompositorBackgroundBlur.layer(),
            CapabilityLayer::Compositor
        );
        assert_eq!(
            Capability::LocalBlur.layer(),
            CapabilityLayer::ApplicationLocal
        );
    }
}
