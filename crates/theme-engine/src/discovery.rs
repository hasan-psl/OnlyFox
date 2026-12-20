//! Multi-directory theme discovery with source precedence and diagnostics.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::parser::parse_manifest_file;
use crate::schema::{ThemeManifest, ThemeMetadata};
use crate::validation::{ValidationIssue, ensure_valid, validate_manifest};

/// Manifest filename expected inside each theme subdirectory.
pub const MANIFEST_FILENAME: &str = "theme.toml";

/// Origin priority of a discovered theme directory.
///
/// Higher variants override lower variants when two themes share the same ID.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ThemeSource {
    /// Compiled-in fallback theme embedded with the application.
    Embedded,
    /// Built-in repository/packaged themes shipped with OnlyFox.
    BuiltIn,
    /// System-wide installed themes (e.g., `/usr/share/onlyfox/themes`).
    System,
    /// User-installed themes (e.g., `$XDG_DATA_HOME/onlyfox/themes`).
    User,
    /// Caller-supplied custom directory.
    Custom,
}

/// A search root supplied to [`discover_themes`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ThemeSearchPath {
    /// Root directory containing `<theme-dir>/theme.toml` subdirectories.
    pub path: PathBuf,
    /// Precedence source classification.
    pub source: ThemeSource,
}

/// Catalog entry for a valid discovered theme.
#[derive(Debug, Clone, PartialEq)]
pub struct DiscoveredTheme {
    /// Theme identity metadata.
    pub metadata: ThemeMetadata,
    /// Origin precedence tier.
    pub source: ThemeSource,
    /// Directory containing `theme.toml` (None for embedded themes).
    pub root_dir: Option<PathBuf>,
    /// Validated manifest.
    pub manifest: ThemeManifest,
    /// Non-fatal warnings emitted during validation.
    pub warnings: Vec<ValidationIssue>,
}

/// Diagnostic emitted when a candidate theme directory is skipped.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DiscoveryDiagnostic {
    /// Offending manifest or directory path.
    pub path: PathBuf,
    /// Reason the candidate was skipped.
    pub reason: String,
}

/// Outcome of scanning all configured theme search paths.
#[derive(Debug, Clone, Default)]
pub struct DiscoveryResult {
    /// Valid themes keyed by theme ID (highest-precedence source wins).
    pub themes: BTreeMap<String, DiscoveredTheme>,
    /// Non-fatal diagnostics for skipped or broken themes.
    pub diagnostics: Vec<DiscoveryDiagnostic>,
}

/// Scan `search_paths` for `<root>/<subdir>/theme.toml` packages.
///
/// Missing search roots are ignored cleanly. Individual invalid themes are
/// recorded in [`DiscoveryResult::diagnostics`] instead of aborting discovery.
pub fn discover_themes(search_paths: &[ThemeSearchPath]) -> DiscoveryResult {
    let mut result = DiscoveryResult::default();

    for search in search_paths {
        if !search.path.is_dir() {
            continue;
        }
        let entries = match fs::read_dir(&search.path) {
            Ok(iter) => iter,
            Err(err) => {
                result.diagnostics.push(DiscoveryDiagnostic {
                    path: search.path.clone(),
                    reason: format!("failed to read theme directory: {err}"),
                });
                continue;
            }
        };

        for entry_res in entries {
            let entry = match entry_res {
                Ok(e) => e,
                Err(err) => {
                    result.diagnostics.push(DiscoveryDiagnostic {
                        path: search.path.clone(),
                        reason: format!("failed to inspect directory entry: {err}"),
                    });
                    continue;
                }
            };

            let dir_path = entry.path();
            if !dir_path.is_dir() {
                continue;
            }
            let manifest_path = dir_path.join(MANIFEST_FILENAME);
            if !manifest_path.is_file() {
                continue;
            }

            match load_and_validate_entry(&dir_path, &manifest_path, search.source) {
                Ok(discovered) => {
                    let id = discovered.metadata.id.clone();
                    if let Some(existing) = result.themes.get(&id)
                        && existing.source > discovered.source
                    {
                        continue;
                    }
                    result.themes.insert(id, discovered);
                }
                Err(reason) => {
                    result.diagnostics.push(DiscoveryDiagnostic {
                        path: manifest_path,
                        reason,
                    });
                }
            }
        }
    }

    result
}

fn load_and_validate_entry(
    root_dir: &Path,
    manifest_path: &Path,
    source: ThemeSource,
) -> std::result::Result<DiscoveredTheme, String> {
    let manifest = parse_manifest_file(manifest_path).map_err(|e| e.to_string())?;
    let report = validate_manifest(&manifest, Some(root_dir));
    ensure_valid(&manifest, &report).map_err(|e| e.to_string())?;

    Ok(DiscoveredTheme {
        metadata: manifest.metadata.clone(),
        source,
        root_dir: Some(root_dir.to_path_buf()),
        manifest,
        warnings: report.warnings,
    })
}
