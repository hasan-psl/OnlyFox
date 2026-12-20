//! Resolved, immutable theme IR passed from `onlyfox-theme-engine` to renderers.

use serde::{Deserialize, Serialize};

use crate::capability::{BackendCapabilities, CapabilityReport, evaluate_effects};
use crate::color::Color;
use crate::error::{Result, ThemeError};
use crate::schema::{
    DefaultVariant, EffectSpec, GradientKind, MetricsSpec, PaletteSpec, ThemeManifest,
    ThemeMetadata, VariantSpec,
};

/// User's light/dark/automatic preference.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ColorSchemePreference {
    /// Follow the desktop environment's dark/light appearance automatically.
    #[default]
    System,
    /// Force the light variant when available.
    Light,
    /// Force the dark variant when available.
    Dark,
}

impl ColorSchemePreference {
    /// Ordered list of supported preferences.
    pub const ALL: [Self; 3] = [Self::System, Self::Light, Self::Dark];

    /// Human-readable display label.
    pub fn label(self) -> &'static str {
        match self {
            Self::System => "Follow System",
            Self::Light => "Light",
            Self::Dark => "Dark",
        }
    }

    /// Stable index within [`Self::ALL`].
    pub fn to_index(self) -> u32 {
        match self {
            Self::System => 0,
            Self::Light => 1,
            Self::Dark => 2,
        }
    }

    /// Convert an index back to a [`ColorSchemePreference`].
    pub fn from_index(index: u32) -> Self {
        match index {
            1 => Self::Light,
            2 => Self::Dark,
            _ => Self::System,
        }
    }
}

/// Concrete resolved theme variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ResolvedVariant {
    /// Light variant.
    Light,
    /// Dark variant.
    Dark,
}

/// Fully parsed sRGB palette tokens for the resolved variant.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedPalette {
    /// Primary window background.
    pub window_bg: Color,
    /// Primary window text/foreground.
    pub window_fg: Color,
    /// Card/elevated surface background.
    pub surface_bg: Color,
    /// Card/elevated surface text.
    pub surface_fg: Color,
    /// Header bar background.
    pub header_bg: Color,
    /// Header bar foreground.
    pub header_fg: Color,
    /// Sidebar background.
    pub sidebar_bg: Color,
    /// Sidebar foreground.
    pub sidebar_fg: Color,
    /// Primary accent background.
    pub accent_bg: Color,
    /// Foreground over `accent_bg`.
    pub accent_fg: Color,
    /// Warning semantic color.
    pub warning_fg: Color,
    /// Success semantic color.
    pub success_fg: Color,
    /// Error semantic color.
    pub error_fg: Color,
}

/// Resolved gradient descriptor with validated colors.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedGradient {
    /// Gradient geometry.
    pub kind: GradientKind,
    /// Angle in degrees (used for linear gradients).
    pub angle_deg: f32,
    /// Validated `(position, color)` stops.
    pub stops: Vec<(f32, Color)>,
}

/// Resolved surface opacity and optional gradient tokens.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedSurfaces {
    /// Window opacity (`0.0..=1.0`).
    pub window_opacity: f32,
    /// Card opacity (`0.0..=1.0`).
    pub card_opacity: f32,
    /// Optional accent gradient.
    pub accent_gradient: Option<ResolvedGradient>,
}

/// Resolved border configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedBorders {
    /// Border width in CSS pixels.
    pub width_px: f32,
    /// Optional explicit border color.
    pub color: Option<Color>,
}

/// Resolved shadow configuration.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ResolvedShadows {
    /// Whether shadows are enabled.
    pub enabled: bool,
    /// Vertical offset in CSS pixels.
    pub offset_y_px: f32,
    /// Blur radius in CSS pixels.
    pub blur_px: f32,
    /// Optional explicit shadow color.
    pub color: Option<Color>,
}

/// Complete, validated, immutable theme snapshot ready for a rendering backend.
#[derive(Debug, Clone, PartialEq)]
pub struct ResolvedTheme {
    /// Theme metadata.
    pub metadata: ThemeMetadata,
    /// Preference requested by the user.
    pub preference: ColorSchemePreference,
    /// Concrete variant selected after applying preference + availability.
    pub variant: ResolvedVariant,
    /// Whether the opposite variant was substituted because the requested one was missing.
    pub variant_substituted: bool,
    /// Resolved palette tokens.
    pub palette: ResolvedPalette,
    /// Resolved surface tokens.
    pub surfaces: ResolvedSurfaces,
    /// Resolved border tokens.
    pub borders: ResolvedBorders,
    /// Resolved shadow tokens.
    pub shadows: ResolvedShadows,
    /// Shared layout metrics.
    pub metrics: MetricsSpec,
    /// Requested optional effects.
    pub effects: EffectSpec,
    /// Evaluation of requested effects against the target backend's capabilities.
    pub capability_report: CapabilityReport,
}

/// Resolve a validated [`ThemeManifest`] for a color preference and backend capability set.
pub fn resolve_theme(
    manifest: &ThemeManifest,
    preference: ColorSchemePreference,
    system_prefers_dark: bool,
    capabilities: &BackendCapabilities,
) -> Result<ResolvedTheme> {
    let desired = match preference {
        ColorSchemePreference::System => {
            if system_prefers_dark {
                ResolvedVariant::Dark
            } else {
                ResolvedVariant::Light
            }
        }
        ColorSchemePreference::Light => ResolvedVariant::Light,
        ColorSchemePreference::Dark => ResolvedVariant::Dark,
    };

    let (variant, variant_spec, variant_substituted) = select_variant(manifest, desired)?;

    let palette = resolve_palette(&manifest.metadata.id, &variant_spec.palette)?;
    let accent_gradient = match &variant_spec.surfaces.accent_gradient {
        Some(grad) => {
            let mut stops = Vec::with_capacity(grad.stops.len());
            for s in &grad.stops {
                stops.push((
                    s.position,
                    parse_required(&manifest.metadata.id, "gradient.stop", &s.color)?,
                ));
            }
            Some(ResolvedGradient {
                kind: grad.kind,
                angle_deg: grad.angle_deg,
                stops,
            })
        }
        None => None,
    };

    let borders = ResolvedBorders {
        width_px: variant_spec.borders.width_px,
        color: match &variant_spec.borders.color {
            Some(c) => Some(parse_required(&manifest.metadata.id, "borders.color", c)?),
            None => None,
        },
    };

    let shadows = ResolvedShadows {
        enabled: variant_spec.shadows.enabled,
        offset_y_px: variant_spec.shadows.offset_y_px,
        blur_px: variant_spec.shadows.blur_px,
        color: match &variant_spec.shadows.color {
            Some(c) => Some(parse_required(&manifest.metadata.id, "shadows.color", c)?),
            None => None,
        },
    };

    let capability_report = evaluate_effects(&manifest.effects, capabilities);

    Ok(ResolvedTheme {
        metadata: manifest.metadata.clone(),
        preference,
        variant,
        variant_substituted,
        palette,
        surfaces: ResolvedSurfaces {
            window_opacity: variant_spec.surfaces.window_opacity,
            card_opacity: variant_spec.surfaces.card_opacity,
            accent_gradient,
        },
        borders,
        shadows,
        metrics: manifest.metrics.clone(),
        effects: manifest.effects.clone(),
        capability_report,
    })
}

fn select_variant(
    manifest: &ThemeManifest,
    desired: ResolvedVariant,
) -> Result<(ResolvedVariant, &VariantSpec, bool)> {
    let pick = |v: ResolvedVariant| match v {
        ResolvedVariant::Light => manifest.variants.light.as_ref(),
        ResolvedVariant::Dark => manifest.variants.dark.as_ref(),
    };

    if let Some(spec) = pick(desired) {
        return Ok((desired, spec, false));
    }

    let fallback_order = match manifest.variants.default_variant {
        DefaultVariant::Light => [ResolvedVariant::Light, ResolvedVariant::Dark],
        DefaultVariant::Dark => [ResolvedVariant::Dark, ResolvedVariant::Light],
    };

    for v in fallback_order {
        if let Some(spec) = pick(v) {
            return Ok((v, spec, true));
        }
    }

    Err(ThemeError::Validation {
        theme_id: manifest.metadata.id.clone(),
        error_count: 1,
        summary: "no light or dark variant defined".to_owned(),
    })
}

fn resolve_palette(theme_id: &str, p: &PaletteSpec) -> Result<ResolvedPalette> {
    Ok(ResolvedPalette {
        window_bg: parse_required(theme_id, "window_bg", &p.window_bg)?,
        window_fg: parse_required(theme_id, "window_fg", &p.window_fg)?,
        surface_bg: parse_required(theme_id, "surface_bg", &p.surface_bg)?,
        surface_fg: parse_required(theme_id, "surface_fg", &p.surface_fg)?,
        header_bg: parse_required(theme_id, "header_bg", &p.header_bg)?,
        header_fg: parse_required(theme_id, "header_fg", &p.header_fg)?,
        sidebar_bg: parse_required(theme_id, "sidebar_bg", &p.sidebar_bg)?,
        sidebar_fg: parse_required(theme_id, "sidebar_fg", &p.sidebar_fg)?,
        accent_bg: parse_required(theme_id, "accent_bg", &p.accent_bg)?,
        accent_fg: parse_required(theme_id, "accent_fg", &p.accent_fg)?,
        warning_fg: parse_required(theme_id, "warning_fg", &p.warning_fg)?,
        success_fg: parse_required(theme_id, "success_fg", &p.success_fg)?,
        error_fg: parse_required(theme_id, "error_fg", &p.error_fg)?,
    })
}

fn parse_required(theme_id: &str, field: &str, value: &str) -> Result<Color> {
    Color::parse_hex(value).ok_or_else(|| ThemeError::Validation {
        theme_id: theme_id.to_owned(),
        error_count: 1,
        summary: format!("{field}: invalid hex color '{value}'"),
    })
}
