//! Optional contracts for future platform/compositor-provided effects.
//!
//! **Important Wayland architectural distinction:**
//! - GTK CSS styling applies only within this application's widget tree.
//! - Application-local shaders/effects operate strictly on textures owned by
//!   this application window; on Wayland they **cannot** sample arbitrary
//!   desktop content behind the window.
//! - Background blur behind a window requires an explicit compositor protocol
//!   (such as KDE blur or a future standardized Wayland ext-background-effect).
//!
//! These traits define clean extension points without claiming support where
//! the platform does not provide it.

/// Logical region inside an application window requesting compositor backdrop blur.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BlurRegion {
    /// Left offset in surface-local logical pixels.
    pub x: f32,
    /// Top offset in surface-local logical pixels.
    pub y: f32,
    /// Width in logical pixels.
    pub width: f32,
    /// Height in logical pixels.
    pub height: f32,
    /// Corner radius in logical pixels.
    pub corner_radius: f32,
}

/// Optional interface implemented only when a desktop compositor explicitly
/// advertises backdrop-blur support.
pub trait CompositorBackdropBackend: Send + Sync {
    /// Human-readable protocol name (e.g., `"ext-background-effect"`).
    fn protocol_name(&self) -> &'static str;

    /// Whether the current session compositor actually advertises this protocol.
    fn is_available(&self) -> bool;

    /// Request backdrop blur for the given window-local regions.
    fn set_blur_regions(&self, regions: &[BlurRegion]);

    /// Clear any previously requested backdrop blur regions.
    fn clear_blur_regions(&self);
}

/// No-op compositor backend used when no compositor blur protocol is available.
#[derive(Debug, Default)]
pub struct NullCompositorBackdrop;

impl CompositorBackdropBackend for NullCompositorBackdrop {
    fn protocol_name(&self) -> &'static str {
        "none"
    }

    fn is_available(&self) -> bool {
        false
    }

    fn set_blur_regions(&self, _regions: &[BlurRegion]) {}

    fn clear_blur_regions(&self) {}
}
