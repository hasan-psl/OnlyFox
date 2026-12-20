//! Read-only Firefox installation discovery across APT, Snap, Flatpak, and AppImage.
//!
//! Never installs, removes, or modifies any Firefox installation or system file.

pub mod appimage;
pub mod engine;

pub use appimage::{AppImageBackend, AppImageManagementBackend, AppImageUpdatePolicy};
pub use engine::{DetectionEngine, DetectionReport, SourceStatus};
