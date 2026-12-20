//! Abstract rendering backend interface separating styling/effects from GTK.

use onlyfox_theme_engine::{BackendCapabilities, ResolvedTheme};

use crate::error::Result;
use crate::output::RenderOutput;

/// Toolkit-agnostic renderer producing consumable style/effect output from a [`ResolvedTheme`].
pub trait RenderingBackend: Send + Sync {
    /// Stable backend identifier (e.g., `"gtk-css"`).
    fn id(&self) -> &'static str;

    /// Advertise the exact capabilities natively supported by this backend.
    fn capabilities(&self) -> BackendCapabilities;

    /// Render a resolved theme snapshot into a [`RenderOutput`].
    fn render(&self, theme: &ResolvedTheme) -> Result<RenderOutput>;
}
