//! Theme manifest validation and compatibility checking.

use std::path::Path;

use crate::color::Color;
use crate::error::{Result, ThemeError};
use crate::schema::{
    EffectSpec, GradientSpec, PaletteSpec, THEME_ENGINE_API_VERSION, THEME_SCHEMA_VERSION,
    ThemeManifest, VariantSpec,
};

/// Minimum recommended WCAG contrast ratio for primary text (AA normal text).
const MIN_TEXT_CONTRAST: f64 = 4.5;

/// Single validation error or warning with field location.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ValidationIssue {
    /// Dotted field path inside `theme.toml` (e.g., `variants.dark.palette.window_bg`).
    pub field: String,
    /// Human-readable diagnostic message.
    pub message: String,
}

/// Complete outcome of validating a [`ThemeManifest`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ValidationReport {
    /// Fatal errors preventing the theme from loading.
    pub errors: Vec<ValidationIssue>,
    /// Non-fatal warnings (e.g., low contrast or future engine test note).
    pub warnings: Vec<ValidationIssue>,
}

impl ValidationReport {
    /// Whether the manifest passed all fatal validation rules.
    pub fn is_valid(&self) -> bool {
        self.errors.is_empty()
    }

    fn err(&mut self, field: impl Into<String>, message: impl Into<String>) {
        self.errors.push(ValidationIssue {
            field: field.into(),
            message: message.into(),
        });
    }

    fn warn(&mut self, field: impl Into<String>, message: impl Into<String>) {
        self.warnings.push(ValidationIssue {
            field: field.into(),
            message: message.into(),
        });
    }
}

/// Check schema and engine API version compatibility for `manifest`.
pub fn check_compatibility(manifest: &ThemeManifest) -> Result<()> {
    let id = &manifest.metadata.id;
    let compat = &manifest.compatibility;

    if compat.schema_version != THEME_SCHEMA_VERSION {
        return Err(ThemeError::Incompatible {
            theme_id: id.clone(),
            reason: format!(
                "schema version {} is unsupported (supported: {})",
                compat.schema_version, THEME_SCHEMA_VERSION
            ),
        });
    }

    if compat.min_engine_api > THEME_ENGINE_API_VERSION {
        return Err(ThemeError::Incompatible {
            theme_id: id.clone(),
            reason: format!(
                "requires engine API >= {} (current: {})",
                compat.min_engine_api, THEME_ENGINE_API_VERSION
            ),
        });
    }

    Ok(())
}

/// Validate metadata, compatibility, variants, colors, metrics, effects, and resource paths.
pub fn validate_manifest(manifest: &ThemeManifest, theme_root: Option<&Path>) -> ValidationReport {
    let mut report = ValidationReport::default();

    validate_id(&manifest.metadata.id, &mut report);
    if manifest.metadata.name.trim().is_empty() {
        report.err("metadata.name", "display name must not be empty");
    }
    if manifest.metadata.version.trim().is_empty() {
        report.err("metadata.version", "version string must not be empty");
    }

    if let Err(err) = check_compatibility(manifest) {
        report.err("compatibility", err.to_string());
    } else if let Some(max_api) = manifest.compatibility.max_engine_api
        && max_api < THEME_ENGINE_API_VERSION
    {
        report.warn(
            "compatibility.max_engine_api",
            format!(
                "theme was tested up to engine API {max_api} (current: {THEME_ENGINE_API_VERSION})"
            ),
        );
    }

    if manifest.variants.light.is_none() && manifest.variants.dark.is_none() {
        report.err(
            "variants",
            "theme must declare at least one variant ('light' or 'dark')",
        );
    }
    if let Some(light) = &manifest.variants.light {
        validate_variant("variants.light", light, &mut report);
    }
    if let Some(dark) = &manifest.variants.dark {
        validate_variant("variants.dark", dark, &mut report);
    }

    validate_range(
        "metrics.card_radius_px",
        manifest.metrics.card_radius_px,
        0.0,
        32.0,
        &mut report,
    );
    validate_range(
        "metrics.badge_radius_px",
        manifest.metrics.badge_radius_px,
        0.0,
        999.0,
        &mut report,
    );
    validate_range(
        "metrics.spacing_px",
        manifest.metrics.spacing_px,
        2.0,
        32.0,
        &mut report,
    );

    validate_effects(&manifest.effects, manifest, &mut report);

    for (key, entry) in &manifest.resources {
        if key.trim().is_empty() {
            report.err("resources", "resource key must not be empty");
        }
        if let Err(err) = validate_relative_resource_path(&entry.path) {
            report.err(format!("resources.{key}.path"), err.to_string());
        } else if let Some(root) = theme_root {
            let candidate = root.join(&entry.path);
            if !candidate.exists() {
                report.err(
                    format!("resources.{key}.path"),
                    format!("declared resource '{}' does not exist", entry.path),
                );
            }
        }
    }

    report
}

/// Convert a failing [`ValidationReport`] into a typed [`ThemeError::Validation`].
pub fn ensure_valid(manifest: &ThemeManifest, report: &ValidationReport) -> Result<()> {
    if report.is_valid() {
        return Ok(());
    }
    let summary = report
        .errors
        .iter()
        .take(3)
        .map(|issue| format!("{}: {}", issue.field, issue.message))
        .collect::<Vec<_>>()
        .join("; ");
    let theme_id = if manifest.metadata.id.trim().is_empty() {
        "<unknown>".to_owned()
    } else {
        manifest.metadata.id.clone()
    };
    Err(ThemeError::Validation {
        theme_id,
        error_count: report.errors.len(),
        summary,
    })
}

/// Reject absolute paths, parent traversal (`..`), backslashes, and null bytes.
pub fn validate_relative_resource_path(raw: &str) -> Result<()> {
    if raw.is_empty() {
        return Err(ThemeError::UnsafeResourcePath {
            path: raw.to_owned(),
            reason: "path must not be empty",
        });
    }
    if raw.contains('\0') {
        return Err(ThemeError::UnsafeResourcePath {
            path: raw.to_owned(),
            reason: "path must not contain null bytes",
        });
    }
    if raw.contains('\\') {
        return Err(ThemeError::UnsafeResourcePath {
            path: raw.to_owned(),
            reason: "path must use forward slashes only",
        });
    }
    if raw.starts_with('/') {
        return Err(ThemeError::UnsafeResourcePath {
            path: raw.to_owned(),
            reason: "absolute paths are forbidden",
        });
    }
    for segment in raw.split('/') {
        if segment == ".." {
            return Err(ThemeError::UnsafeResourcePath {
                path: raw.to_owned(),
                reason: "parent-directory traversal ('..') is forbidden",
            });
        }
        if segment.is_empty() || segment == "." {
            return Err(ThemeError::UnsafeResourcePath {
                path: raw.to_owned(),
                reason: "empty or '.' path segments are forbidden",
            });
        }
    }
    Ok(())
}

fn validate_id(id: &str, report: &mut ValidationReport) {
    let bytes = id.as_bytes();
    if bytes.is_empty() || bytes.len() > 64 {
        report.err("metadata.id", "id length must be between 1 and 64 bytes");
        return;
    }
    let first_ok = bytes[0].is_ascii_lowercase() || bytes[0].is_ascii_digit();
    let rest_ok = bytes
        .iter()
        .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_' | b'.'));
    if !first_ok || !rest_ok {
        report.err(
            "metadata.id",
            "id must start with lowercase ASCII letter/digit and contain only [a-z0-9._-]",
        );
    }
}

fn validate_variant(prefix: &str, variant: &VariantSpec, report: &mut ValidationReport) {
    validate_palette(&format!("{prefix}.palette"), &variant.palette, report);
    validate_range(
        &format!("{prefix}.surfaces.window_opacity"),
        variant.surfaces.window_opacity,
        0.0,
        1.0,
        report,
    );
    validate_range(
        &format!("{prefix}.surfaces.card_opacity"),
        variant.surfaces.card_opacity,
        0.0,
        1.0,
        report,
    );
    if let Some(gradient) = &variant.surfaces.accent_gradient {
        validate_gradient(
            &format!("{prefix}.surfaces.accent_gradient"),
            gradient,
            report,
        );
    }
    validate_range(
        &format!("{prefix}.borders.width_px"),
        variant.borders.width_px,
        0.0,
        8.0,
        report,
    );
    if let Some(color) = &variant.borders.color {
        check_hex(&format!("{prefix}.borders.color"), color, report);
    }
    validate_range(
        &format!("{prefix}.shadows.offset_y_px"),
        variant.shadows.offset_y_px,
        0.0,
        32.0,
        report,
    );
    validate_range(
        &format!("{prefix}.shadows.blur_px"),
        variant.shadows.blur_px,
        0.0,
        64.0,
        report,
    );
    if let Some(color) = &variant.shadows.color {
        check_hex(&format!("{prefix}.shadows.color"), color, report);
    }
}

fn validate_palette(prefix: &str, p: &PaletteSpec, report: &mut ValidationReport) {
    let win_bg = check_hex(&format!("{prefix}.window_bg"), &p.window_bg, report);
    let win_fg = check_hex(&format!("{prefix}.window_fg"), &p.window_fg, report);
    let surf_bg = check_hex(&format!("{prefix}.surface_bg"), &p.surface_bg, report);
    let surf_fg = check_hex(&format!("{prefix}.surface_fg"), &p.surface_fg, report);
    check_hex(&format!("{prefix}.header_bg"), &p.header_bg, report);
    check_hex(&format!("{prefix}.header_fg"), &p.header_fg, report);
    check_hex(&format!("{prefix}.sidebar_bg"), &p.sidebar_bg, report);
    check_hex(&format!("{prefix}.sidebar_fg"), &p.sidebar_fg, report);
    let acc_bg = check_hex(&format!("{prefix}.accent_bg"), &p.accent_bg, report);
    let acc_fg = check_hex(&format!("{prefix}.accent_fg"), &p.accent_fg, report);
    check_hex(&format!("{prefix}.warning_fg"), &p.warning_fg, report);
    check_hex(&format!("{prefix}.success_fg"), &p.success_fg, report);
    check_hex(&format!("{prefix}.error_fg"), &p.error_fg, report);

    check_contrast(&format!("{prefix}.window_fg"), win_fg, win_bg, report);
    check_contrast(&format!("{prefix}.surface_fg"), surf_fg, surf_bg, report);
    check_contrast(&format!("{prefix}.accent_fg"), acc_fg, acc_bg, report);
}

fn validate_gradient(prefix: &str, grad: &GradientSpec, report: &mut ValidationReport) {
    validate_range(
        &format!("{prefix}.angle_deg"),
        grad.angle_deg,
        0.0,
        360.0,
        report,
    );
    if grad.stops.len() < 2 {
        report.err(
            format!("{prefix}.stops"),
            "gradient requires at least 2 color stops",
        );
        return;
    }
    let mut prev_pos = -1.0_f32;
    for (i, stop) in grad.stops.iter().enumerate() {
        validate_range(
            &format!("{prefix}.stops[{i}].position"),
            stop.position,
            0.0,
            1.0,
            report,
        );
        if stop.position < prev_pos {
            report.err(
                format!("{prefix}.stops[{i}].position"),
                "gradient stops must be sorted in ascending order",
            );
        }
        prev_pos = stop.position;
        check_hex(&format!("{prefix}.stops[{i}].color"), &stop.color, report);
    }
}

fn validate_effects(effects: &EffectSpec, manifest: &ThemeManifest, report: &mut ValidationReport) {
    if let Some(blur) = &effects.blur {
        validate_range("effects.blur.radius_px", blur.radius_px, 0.0, 128.0, report);
    }
    if let Some(noise) = &effects.noise {
        validate_range("effects.noise.intensity", noise.intensity, 0.0, 1.0, report);
        if let Some(key) = &noise.texture_resource
            && !manifest.resources.contains_key(key)
        {
            report.err(
                "effects.noise.texture_resource",
                format!("references undeclared resource '{key}'"),
            );
        }
    }
    if let Some(refraction) = &effects.refraction {
        validate_range(
            "effects.refraction.strength",
            refraction.strength,
            0.0,
            1.0,
            report,
        );
    }
    if let Some(adj) = &effects.color_adjustments {
        validate_range(
            "effects.color_adjustments.brightness",
            adj.brightness,
            0.2,
            2.0,
            report,
        );
        validate_range(
            "effects.color_adjustments.contrast",
            adj.contrast,
            0.2,
            2.0,
            report,
        );
        validate_range(
            "effects.color_adjustments.saturation",
            adj.saturation,
            0.0,
            2.0,
            report,
        );
    }
    if let Some(shader) = &effects.custom_shader {
        if shader.shader_id.trim().is_empty() {
            report.err(
                "effects.custom_shader.shader_id",
                "shader_id must not be empty",
            );
        }
        for (name, val) in &shader.parameters {
            if !val.is_finite() {
                report.err(
                    format!("effects.custom_shader.parameters.{name}"),
                    "shader parameter must be a finite number",
                );
            }
        }
    }
}

fn check_hex(field: &str, value: &str, report: &mut ValidationReport) -> Option<Color> {
    let parsed = Color::parse_hex(value);
    if parsed.is_none() {
        report.err(field, format!("invalid hex color '{value}'"));
    }
    parsed
}

fn check_contrast(
    field: &str,
    fg: Option<Color>,
    bg: Option<Color>,
    report: &mut ValidationReport,
) {
    if let (Some(fg), Some(bg)) = (fg, bg) {
        let ratio = fg.contrast_ratio(bg);
        if ratio < MIN_TEXT_CONTRAST {
            report.warn(
                field,
                format!("contrast ratio {ratio:.2}:1 is below WCAG AA ({MIN_TEXT_CONTRAST:.1}:1)"),
            );
        }
    }
}

fn validate_range(field: &str, value: f32, min: f32, max: f32, report: &mut ValidationReport) {
    if !value.is_finite() || value < min || value > max {
        report.err(field, format!("value {value} must be within {min}..={max}"));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_unsafe_resource_paths() {
        for bad in [
            "",
            "/etc/passwd",
            "../secret.png",
            "assets/../../secret.png",
            "assets\\noise.png",
            "./noise.png",
            "assets//noise.png",
            "bad\0.png",
        ] {
            assert!(
                validate_relative_resource_path(bad).is_err(),
                "expected rejection for {bad:?}"
            );
        }
        assert!(validate_relative_resource_path("assets/noise.png").is_ok());
    }
}
