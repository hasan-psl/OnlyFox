//! Safe theme resource loading, canonical containment checks, and unloading.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{Result, ThemeError};
use crate::schema::{DEFAULT_MAX_RESOURCE_BYTES, ResourceEntry, ResourceKind};
use crate::validation::validate_relative_resource_path;

/// Read-only in-memory handle for a loaded theme's validated static resources.
#[derive(Debug, Clone, Default)]
pub struct ResourceBundle {
    theme_id: String,
    assets: BTreeMap<String, LoadedResource>,
}

/// Single loaded static asset buffer and metadata.
#[derive(Debug, Clone)]
pub struct LoadedResource {
    /// Asset kind declared in `theme.toml`.
    pub kind: ResourceKind,
    /// Relative path inside the theme directory.
    pub relative_path: String,
    /// Raw file contents (never executed as code).
    pub bytes: Vec<u8>,
}

impl ResourceBundle {
    /// Empty resource bundle for embedded or asset-free themes.
    pub fn empty(theme_id: impl Into<String>) -> Self {
        Self {
            theme_id: theme_id.into(),
            assets: BTreeMap::new(),
        }
    }

    /// Load and validate all declared resources from `theme_root`.
    ///
    /// Enforces:
    /// - relative-path validation (no `..`, no absolute paths, no backslashes),
    /// - canonical containment inside `theme_root` (blocks symlink escapes),
    /// - maximum per-file byte limit (`max_bytes`).
    pub fn load_from_dir(
        theme_id: &str,
        theme_root: &Path,
        entries: &BTreeMap<String, ResourceEntry>,
        max_bytes: u64,
    ) -> Result<Self> {
        if entries.is_empty() {
            return Ok(Self::empty(theme_id));
        }

        let canonical_root = fs::canonicalize(theme_root)
            .map_err(|source| ThemeError::io("canonicalize theme directory", theme_root, source))?;

        let mut assets = BTreeMap::new();
        for (key, entry) in entries {
            validate_relative_resource_path(&entry.path)?;
            let candidate = canonical_root.join(&entry.path);
            if !candidate.exists() {
                return Err(ThemeError::ResourceMissing {
                    theme_id: theme_id.to_owned(),
                    resource: entry.path.clone(),
                });
            }

            let canonical_target: PathBuf = fs::canonicalize(&candidate).map_err(|source| {
                ThemeError::io("canonicalize theme resource", &candidate, source)
            })?;
            if !canonical_target.starts_with(&canonical_root) {
                return Err(ThemeError::UnsafeResourcePath {
                    path: entry.path.clone(),
                    reason: "resolved resource escapes the theme directory (symlink escape)",
                });
            }

            let meta = fs::metadata(&canonical_target).map_err(|source| {
                ThemeError::io("stat theme resource", &canonical_target, source)
            })?;
            if meta.len() > max_bytes {
                return Err(ThemeError::ResourceTooLarge {
                    resource: entry.path.clone(),
                    size_bytes: meta.len(),
                    limit_bytes: max_bytes,
                });
            }

            let bytes = fs::read(&canonical_target).map_err(|source| {
                ThemeError::io("read theme resource", &canonical_target, source)
            })?;

            assets.insert(
                key.clone(),
                LoadedResource {
                    kind: entry.kind,
                    relative_path: entry.path.clone(),
                    bytes,
                },
            );
        }

        Ok(Self {
            theme_id: theme_id.to_owned(),
            assets,
        })
    }

    /// Retrieve a loaded resource by its declared key.
    pub fn get(&self, key: &str) -> Option<&LoadedResource> {
        self.assets.get(key)
    }

    /// Number of loaded resources currently held in memory.
    pub fn len(&self) -> usize {
        self.assets.len()
    }

    /// Whether no resources are currently cached.
    pub fn is_empty(&self) -> bool {
        self.assets.is_empty()
    }

    /// Total byte size of cached resources.
    pub fn total_bytes(&self) -> usize {
        self.assets.values().map(|r| r.bytes.len()).sum()
    }

    /// Theme identifier owning this bundle.
    pub fn theme_id(&self) -> &str {
        &self.theme_id
    }

    /// Explicitly release all cached resource buffers.
    pub fn unload(&mut self) {
        self.assets.clear();
    }
}

/// Default per-asset byte cap re-exported for callers.
pub fn default_resource_limit() -> u64 {
    DEFAULT_MAX_RESOURCE_BYTES
}
