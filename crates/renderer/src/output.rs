//! Toolkit-agnostic rendering output and effect degradation records.

use onlyfox_theme_engine::{Capability, EffectFallback};

/// Result produced by a [`crate::RenderingBackend`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RenderOutput {
    /// Backend identifier that produced this output.
    pub backend_id: &'static str,
    /// Theme identifier rendered.
    pub theme_id: String,
    /// Generated GTK CSS stylesheet text (pure string; no `gtk4` dependency).
    pub gtk_css: String,
    /// Capabilities exercised natively.
    pub active_effects: Vec<Capability>,
    /// Requested effects that were degraded gracefully.
    pub degraded_effects: Vec<DegradedEffect>,
    /// Non-fatal diagnostics safe to surface in UI/logs.
    pub warnings: Vec<String>,
}

/// Record describing an effect that could not run natively and how it fell back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DegradedEffect {
    /// Missing backend capability.
    pub capability: Capability,
    /// Selected graceful fallback strategy.
    pub fallback: EffectFallback,
    /// Explanation suitable for logs and diagnostics.
    pub reason: &'static str,
}
