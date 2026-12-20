//! Independent, data-driven theme engine for OnlyFox.
//!
//! Responsibilities separated across modules:
//! - [`schema`] — versioned declarative TOML manifest types
//! - [`parser`] — strict TOML parsing
//! - [`validation`] — semantic, compatibility, contrast, and path safety checks
//! - [`color`] — strongly typed sRGB RGBA colors & WCAG contrast calculation
//! - [`capability`] — GTK CSS vs. application-local vs. compositor-provided capability model
//! - [`discovery`] — multi-directory discovery with precedence & diagnostics
//! - [`resources`] — safe read-only resource loading, symlink-escape checks, and unloading
//! - [`persistence`] — atomic TOML persistence interface
//! - [`resolved`] — immutable resolved theme IR
//! - [`manager`] — lifecycle manager with graceful fallback
//!
//! This crate has zero dependencies on `onlyfox-core`, Firefox logic, or GTK4.

pub mod capability;
pub mod color;
pub mod discovery;
pub mod error;
pub mod manager;
pub mod parser;
pub mod persistence;
pub mod resolved;
pub mod resources;
pub mod schema;
pub mod validation;

pub use capability::{
    BackendCapabilities, Capability, CapabilityLayer, CapabilityReport, EffectSupportStatus,
    evaluate_effects,
};
pub use color::Color;
pub use discovery::{
    DiscoveredTheme, DiscoveryDiagnostic, DiscoveryResult, MANIFEST_FILENAME, ThemeSearchPath,
    ThemeSource, discover_themes,
};
pub use error::{Result, ThemeError};
pub use manager::{ActivationOutcome, LoadedTheme, ThemeManager};
pub use parser::{parse_manifest_file, parse_manifest_str};
pub use persistence::{
    FileThemePersistence, MemoryThemePersistence, ThemePersistence, ThemeSelectionState,
};
pub use resolved::{
    ColorSchemePreference, ResolvedBorders, ResolvedGradient, ResolvedPalette, ResolvedShadows,
    ResolvedSurfaces, ResolvedTheme, ResolvedVariant, resolve_theme,
};
pub use resources::{LoadedResource, ResourceBundle};
pub use schema::{
    BlurScope, BlurSpec, BorderSpec, ColorAdjustmentSpec, CompatibilitySpec,
    DEFAULT_MAX_RESOURCE_BYTES, DefaultVariant, EffectFallback, EffectSpec, GradientKind,
    GradientSpec, GradientStopSpec, MetricsSpec, NoiseSpec, PaletteSpec, RefractionSpec,
    ResourceEntry, ResourceKind, ShaderDescriptor, ShadowSpec, SurfaceSpec,
    THEME_ENGINE_API_VERSION, THEME_SCHEMA_VERSION, ThemeManifest, ThemeMetadata, VariantSpec,
    VariantsSpec,
};
pub use validation::{
    ValidationIssue, ValidationReport, check_compatibility, ensure_valid, validate_manifest,
    validate_relative_resource_path,
};
