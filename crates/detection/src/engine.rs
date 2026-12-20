//! Multi-source Firefox detection orchestrator.
//!
//! Runs each configured [`PackageBackend`] independently so a failure or
//! missing tool in one source never blocks discovery in others. Deduplicates
//! identical IDs, flags duplicate/coexisting installs, and identifies which
//! installation handles the default `firefox` command.

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use onlyfox_core::{
    DetectionDiagnostic, InstallSource, Installation, PackageBackend, ProcessRunner,
    StdProcessRunner,
};
use onlyfox_pkg_apt::AptBackend;
use onlyfox_pkg_flatpak::FlatpakBackend;
use onlyfox_pkg_snap::SnapBackend;

use crate::appimage::AppImageBackend;

/// Availability status for a single queried package source.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceStatus {
    /// Package source kind.
    pub source: InstallSource,
    /// Whether the backend/tool appeared available on this host.
    pub available: bool,
    /// Number of installations discovered from this source.
    pub count: usize,
}

/// Complete read-only report returned by [`DetectionEngine::scan`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DetectionReport {
    /// Discovered Firefox installations across all sources.
    pub installations: Vec<Installation>,
    /// Per-source availability summary.
    pub sources: Vec<SourceStatus>,
    /// Cross-source diagnostics (backend errors, duplicates, shadowing).
    pub diagnostics: Vec<DetectionDiagnostic>,
    /// Resolved target of the default `firefox` binary (e.g., `/usr/lib/firefox/firefox`).
    pub default_command_target: Option<PathBuf>,
}

/// Orchestrates read-only Firefox discovery across APT, Snap, Flatpak, and AppImage.
pub struct DetectionEngine {
    backends: Vec<Box<dyn PackageBackend>>,
    default_binary_path: PathBuf,
}

impl DetectionEngine {
    /// Create a [`DetectionEngine`] with explicit backends and default command path.
    pub fn new(backends: Vec<Box<dyn PackageBackend>>, default_binary_path: PathBuf) -> Self {
        Self {
            backends,
            default_binary_path,
        }
    }

    /// Create the standard Ubuntu/Linux [`DetectionEngine`] using read-only probes.
    pub fn default_linux() -> Self {
        let runner: Arc<dyn ProcessRunner> = Arc::new(StdProcessRunner);
        let home = std::env::var_os("HOME").map(PathBuf::from);
        let appimage_dirs = AppImageBackend::default_dirs(home.as_deref());

        Self::new(
            vec![
                Box::new(AptBackend::new(Arc::clone(&runner))),
                Box::new(SnapBackend::new()),
                Box::new(FlatpakBackend::new(runner)),
                Box::new(AppImageBackend::new(appimage_dirs)),
            ],
            PathBuf::from("/usr/bin/firefox"),
        )
    }

    /// Execute all configured read-only detectors and return a unified [`DetectionReport`].
    pub fn scan(&self) -> DetectionReport {
        let mut report = DetectionReport::default();
        let mut seen_ids = BTreeSet::new();

        for backend in &self.backends {
            let source = backend.source_kind();
            match backend.detect() {
                Ok(result) => {
                    let mut accepted = 0usize;
                    for inst in result.installations {
                        if !seen_ids.insert(inst.id.clone()) {
                            report.diagnostics.push(DetectionDiagnostic::warning(
                                "detection.duplicate_id",
                                format!("Duplicate installation entry '{}' ignored.", inst.id),
                            ));
                            continue;
                        }
                        report.installations.push(inst);
                        accepted += 1;
                    }
                    report.diagnostics.extend(result.diagnostics);
                    report.sources.push(SourceStatus {
                        source,
                        available: result.available,
                        count: accepted,
                    });
                }
                Err(err) => {
                    report.diagnostics.push(DetectionDiagnostic::error(
                        "detection.backend_failed",
                        format!("{} detection failed: {err}", source.as_str()),
                    ));
                    report.sources.push(SourceStatus {
                        source,
                        available: false,
                        count: 0,
                    });
                }
            }
        }

        // Annotate which installation owns the default `firefox` executable.
        if let Some(target) = resolve_default_target(&self.default_binary_path) {
            for inst in &mut report.installations {
                if inst
                    .executable_path
                    .as_deref()
                    .is_some_and(|p| paths_match(p, &target))
                {
                    inst.is_default_command = true;
                }
            }
            report.default_command_target = Some(target);
        }

        if report.installations.len() > 1 {
            report.diagnostics.push(DetectionDiagnostic::info(
                "detection.multiple_installations",
                format!(
                    "Detected {} Firefox installations across available sources. OnlyFox does not remove competing installations automatically.",
                    report.installations.len()
                ),
            ));
        }

        // Deterministic ordering: source -> channel -> id.
        report
            .installations
            .sort_by(|a, b| (a.source, a.channel, &a.id).cmp(&(b.source, b.channel, &b.id)));

        report
    }
}

fn resolve_default_target(path: &Path) -> Option<PathBuf> {
    if !path.exists() {
        return None;
    }
    fs::canonicalize(path)
        .ok()
        .or_else(|| Some(path.to_path_buf()))
}

fn paths_match(a: &Path, b: &Path) -> bool {
    if a == b {
        return true;
    }
    match (fs::canonicalize(a), fs::canonicalize(b)) {
        (Ok(ca), Ok(cb)) => ca == cb,
        _ => false,
    }
}
