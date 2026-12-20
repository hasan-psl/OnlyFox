//! Strict TOML parser for `theme.toml` manifests.

use std::fs;
use std::path::Path;

use crate::error::{Result, ThemeError};
use crate::schema::ThemeManifest;

/// Parse a [`ThemeManifest`] from TOML text.
pub fn parse_manifest_str(source_name: &str, content: &str) -> Result<ThemeManifest> {
    toml::from_str(content).map_err(|err| ThemeError::Parse {
        source_name: source_name.to_owned(),
        message: err.to_string(),
    })
}

/// Read and parse a `theme.toml` file from disk.
pub fn parse_manifest_file(path: &Path) -> Result<ThemeManifest> {
    let content = fs::read_to_string(path)
        .map_err(|source| ThemeError::io("read theme manifest", path, source))?;
    let source_name = path.display().to_string();
    parse_manifest_str(&source_name, &content)
}
