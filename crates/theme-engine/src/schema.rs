//! Declarative, versioned theme configuration schema (`theme.toml`).
//!
//! Themes are pure data—no executable scripts, shared libraries, or arbitrary
//! code are permitted in a theme package.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

/// Current manifest schema version implemented by this build.
pub const THEME_SCHEMA_VERSION: u32 = 1;

/// Current theme-engine API version used for compatibility checks.
pub const THEME_ENGINE_API_VERSION: u32 = 1;

/// Default maximum byte size allowed for a single theme resource file (4 MiB).
pub const DEFAULT_MAX_RESOURCE_BYTES: u64 = 4 * 1024 * 1024;

/// Top-level deserialized `theme.toml` manifest.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeManifest {
    /// Theme identity and descriptive metadata.
    pub metadata: ThemeMetadata,
    /// Schema and engine compatibility requirements.
    pub compatibility: CompatibilitySpec,
    /// Variant definitions (`light`, `dark`, or both).
    pub variants: VariantsSpec,
    /// Optional shared layout, border, shadow, and typography tokens.
    #[serde(default)]
    pub metrics: MetricsSpec,
    /// Optional advanced visual effect declarations with graceful fallbacks.
    #[serde(default)]
    pub effects: EffectSpec,
    /// Optional static non-executable assets referenced by relative path.
    #[serde(default)]
    pub resources: BTreeMap<String, ResourceEntry>,
}

/// Descriptive metadata identifying a theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ThemeMetadata {
    /// Stable lowercase identifier (`[a-z0-9][a-z0-9._-]{0,63}`).
    pub id: String,
    /// Human-readable display name.
    pub name: String,
    /// Theme semantic version string.
    pub version: String,
    /// Optional short description shown in theme selectors.
    #[serde(default)]
    pub description: Option<String>,
    /// Optional author or maintainer attribution.
    #[serde(default)]
    pub author: Option<String>,
    /// Optional SPDX license identifier.
    #[serde(default)]
    pub license: Option<String>,
}

/// Version compatibility constraints declared by a theme.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CompatibilitySpec {
    /// Manifest schema version (`THEME_SCHEMA_VERSION`).
    pub schema_version: u32,
    /// Minimum theme-engine API version required.
    #[serde(default = "default_min_engine_api")]
    pub min_engine_api: u32,
    /// Optional maximum tested theme-engine API version.
    #[serde(default)]
    pub max_engine_api: Option<u32>,
}

fn default_min_engine_api() -> u32 {
    THEME_ENGINE_API_VERSION
}

/// Supported theme variants. At least one of `light` or `dark` must be present.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantsSpec {
    /// Default variant when automatic preference cannot match a missing variant.
    #[serde(default)]
    pub default_variant: DefaultVariant,
    /// Light variant definition.
    #[serde(default)]
    pub light: Option<VariantSpec>,
    /// Dark variant definition.
    #[serde(default)]
    pub dark: Option<VariantSpec>,
}

/// Preferred fallback variant declared by the theme itself.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum DefaultVariant {
    /// Prefer light when available.
    Light,
    /// Prefer dark when available.
    #[default]
    Dark,
}

/// Visual tokens for a single concrete variant (light or dark).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct VariantSpec {
    /// Core color palette tokens.
    pub palette: PaletteSpec,
    /// Surface opacity and optional background gradient configuration.
    #[serde(default)]
    pub surfaces: SurfaceSpec,
    /// Border widths and colors.
    #[serde(default)]
    pub borders: BorderSpec,
    /// Box-shadow declarations.
    #[serde(default)]
    pub shadows: ShadowSpec,
}

/// Semantic color palette tokens (hex strings validated during validation).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PaletteSpec {
    /// Primary window background color.
    pub window_bg: String,
    /// Primary window foreground/text color.
    pub window_fg: String,
    /// Elevated surface/card background color.
    pub surface_bg: String,
    /// Elevated surface/card text color.
    pub surface_fg: String,
    /// Header bar background color.
    pub header_bg: String,
    /// Header bar text/icon color.
    pub header_fg: String,
    /// Navigation sidebar background color.
    pub sidebar_bg: String,
    /// Navigation sidebar text/icon color.
    pub sidebar_fg: String,
    /// Primary accent color.
    pub accent_bg: String,
    /// Foreground color used over `accent_bg`.
    pub accent_fg: String,
    /// Warning semantic color.
    #[serde(default = "default_warning")]
    pub warning_fg: String,
    /// Success semantic color.
    #[serde(default = "default_success")]
    pub success_fg: String,
    /// Error/destructive semantic color.
    #[serde(default = "default_error")]
    pub error_fg: String,
}

fn default_warning() -> String {
    "#e5a50a".to_owned()
}
fn default_success() -> String {
    "#2ec27e".to_owned()
}
fn default_error() -> String {
    "#e01b24".to_owned()
}

/// Surface opacity and optional decorative gradient definitions.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SurfaceSpec {
    /// Window surface opacity (`0.0..=1.0`).
    #[serde(default = "default_opacity")]
    pub window_opacity: f32,
    /// Card/panel surface opacity (`0.0..=1.0`).
    #[serde(default = "default_opacity")]
    pub card_opacity: f32,
    /// Optional accent or header gradient.
    #[serde(default)]
    pub accent_gradient: Option<GradientSpec>,
}

impl Default for SurfaceSpec {
    fn default() -> Self {
        Self {
            window_opacity: 1.0,
            card_opacity: 1.0,
            accent_gradient: None,
        }
    }
}

fn default_opacity() -> f32 {
    1.0
}

/// Declarative linear or radial gradient.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradientSpec {
    /// Gradient geometry.
    #[serde(default)]
    pub kind: GradientKind,
    /// Angle in degrees for linear gradients (`0.0..=360.0`).
    #[serde(default = "default_angle")]
    pub angle_deg: f32,
    /// Ordered color stops (at least 2 required).
    pub stops: Vec<GradientStopSpec>,
}

fn default_angle() -> f32 {
    135.0
}

/// Supported gradient geometries.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GradientKind {
    /// Directional linear gradient.
    #[default]
    Linear,
    /// Centered radial gradient.
    Radial,
}

/// Single color stop in a [`GradientSpec`].
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GradientStopSpec {
    /// Position along the gradient (`0.0..=1.0`).
    pub position: f32,
    /// Hex color value.
    pub color: String,
}

/// Border styling tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BorderSpec {
    /// Border width in CSS pixels (`0.0..=8.0`).
    #[serde(default = "default_border_width")]
    pub width_px: f32,
    /// Optional hex color override for borders.
    #[serde(default)]
    pub color: Option<String>,
}

impl Default for BorderSpec {
    fn default() -> Self {
        Self {
            width_px: default_border_width(),
            color: None,
        }
    }
}

fn default_border_width() -> f32 {
    1.0
}

/// Shadow styling tokens.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShadowSpec {
    /// Enable elevation shadows on cards/surfaces.
    #[serde(default)]
    pub enabled: bool,
    /// Vertical offset in CSS pixels (`0.0..=32.0`).
    #[serde(default = "default_shadow_y")]
    pub offset_y_px: f32,
    /// Blur radius in CSS pixels (`0.0..=64.0`).
    #[serde(default = "default_shadow_blur")]
    pub blur_px: f32,
    /// Optional hex color for the shadow (supports alpha).
    #[serde(default)]
    pub color: Option<String>,
}

impl Default for ShadowSpec {
    fn default() -> Self {
        Self {
            enabled: false,
            offset_y_px: default_shadow_y(),
            blur_px: default_shadow_blur(),
            color: None,
        }
    }
}

fn default_shadow_y() -> f32 {
    2.0
}
fn default_shadow_blur() -> f32 {
    8.0
}

/// Shared layout geometry tokens independent of Firefox business logic.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MetricsSpec {
    /// Corner radius for cards/panels (`0.0..=32.0`).
    #[serde(default = "default_card_radius")]
    pub card_radius_px: f32,
    /// Corner radius for compact badges (`0.0..=999.0`).
    #[serde(default = "default_badge_radius")]
    pub badge_radius_px: f32,
    /// Standard spacing unit (`2.0..=32.0`).
    #[serde(default = "default_spacing")]
    pub spacing_px: f32,
}

impl Default for MetricsSpec {
    fn default() -> Self {
        Self {
            card_radius_px: default_card_radius(),
            badge_radius_px: default_badge_radius(),
            spacing_px: default_spacing(),
        }
    }
}

fn default_card_radius() -> f32 {
    12.0
}
fn default_badge_radius() -> f32 {
    999.0
}
fn default_spacing() -> f32 {
    12.0
}

/// Optional visual effect declarations.
///
/// Backends evaluate each effect against their runtime capabilities and degrade
/// gracefully when an effect is unsupported or platform-restricted.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EffectSpec {
    /// Optional application-local or compositor-provided blur request.
    #[serde(default)]
    pub blur: Option<BlurSpec>,
    /// Optional grain/noise overlay effect (application-local only).
    #[serde(default)]
    pub noise: Option<NoiseSpec>,
    /// Optional refraction/distortion effect (application-local only).
    #[serde(default)]
    pub refraction: Option<RefractionSpec>,
    /// Optional global color adjustments (application-local only).
    #[serde(default)]
    pub color_adjustments: Option<ColorAdjustmentSpec>,
    /// Optional declarative custom GPU shader metadata (never arbitrary code execution).
    #[serde(default)]
    pub custom_shader: Option<ShaderDescriptor>,
}

/// Blur scope distinguishing window-local blur from compositor background blur.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BlurScope {
    /// Blur rendered strictly over content owned by this application window.
    #[default]
    LocalSurface,
    /// Blur requested from the desktop compositor for regions *behind* the window.
    /// Application-local shaders cannot perform this on Wayland.
    CompositorBackground,
}

/// Declarative blur configuration.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BlurSpec {
    /// Whether the blur targets local content or compositor-provided background.
    #[serde(default)]
    pub scope: BlurScope,
    /// Requested blur radius in logical pixels (`0.0..=128.0`).
    pub radius_px: f32,
    /// Explicit fallback strategy when the active backend lacks support.
    #[serde(default)]
    pub fallback: EffectFallback,
}

/// Declarative noise/grain texture overlay configuration (application-local).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NoiseSpec {
    /// Intensity factor (`0.0..=1.0`).
    pub intensity: f32,
    /// Optional declared resource key referencing a static tileable texture.
    #[serde(default)]
    pub texture_resource: Option<String>,
    /// Fallback strategy when unsupported.
    #[serde(default)]
    pub fallback: EffectFallback,
}

/// Declarative refraction/distortion effect configuration (application-local).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RefractionSpec {
    /// Distortion strength (`0.0..=1.0`).
    pub strength: f32,
    /// Fallback strategy when unsupported.
    #[serde(default)]
    pub fallback: EffectFallback,
}

/// Declarative post-processing color adjustment parameters (application-local).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ColorAdjustmentSpec {
    /// Brightness multiplier (`0.2..=2.0`, neutral `1.0`).
    #[serde(default = "default_unit")]
    pub brightness: f32,
    /// Contrast multiplier (`0.2..=2.0`, neutral `1.0`).
    #[serde(default = "default_unit")]
    pub contrast: f32,
    /// Saturation multiplier (`0.0..=2.0`, neutral `1.0`).
    #[serde(default = "default_unit")]
    pub saturation: f32,
    /// Fallback strategy when unsupported.
    #[serde(default)]
    pub fallback: EffectFallback,
}

fn default_unit() -> f32 {
    1.0
}

/// Declarative descriptor for an optional renderer-provided shader effect.
///
/// Theme packages MUST NOT execute arbitrary code or supply unvetted native plugins;
/// this struct only names a pre-registered/allow-listed shader profile and parameters.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ShaderDescriptor {
    /// Allow-listed shader identifier recognized by a capable renderer backend.
    pub shader_id: String,
    /// Bounded numeric parameters passed to the named shader profile.
    #[serde(default)]
    pub parameters: BTreeMap<String, f32>,
    /// Fallback strategy when the backend does not support this shader.
    #[serde(default)]
    pub fallback: EffectFallback,
}

/// Graceful degradation strategy requested when an effect is unsupported.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EffectFallback {
    /// Omit the effect cleanly while keeping standard theme colors.
    #[default]
    Disable,
    /// Render surfaces with solid opaque backing instead of translucent/blurred fills.
    SolidSurface,
    /// Use a reduced translucent fill without blur/distortion.
    TranslucentTint,
}

/// Declarative metadata for a static asset inside a theme directory.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ResourceEntry {
    /// Relative POSIX-style path inside the theme package root.
    pub path: String,
    /// Asset kind used for validation and size limits.
    pub kind: ResourceKind,
}

/// Allowed static asset types in a theme package.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ResourceKind {
    /// Static image or texture (PNG, WebP, SVG).
    Image,
    /// Static font asset (OTF, TTF, WOFF2).
    Font,
    /// Supplementary static CSS fragment (parsed strictly as CSS, never executed).
    Stylesheet,
}
