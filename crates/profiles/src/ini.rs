//! Strict, deterministic parser for Firefox INI files
//! (`profiles.ini`, `installs.ini`, `compatibility.ini`).

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{ProfileError, Result};
use crate::model::CompatibilityMetadata;

/// Parsed INI document preserving section names and insertion-safe lookups.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IniDocument {
    /// Sections mapped from exact section name to lowercase-keyed properties.
    pub sections: BTreeMap<String, BTreeMap<String, String>>,
}

impl IniDocument {
    /// Parse INI text into structured sections and key-value pairs.
    ///
    /// Handles `;` and `#` comments, blank lines, and `=` inside values.
    pub fn parse(path: &Path, content: &str) -> Result<Self> {
        let mut sections: BTreeMap<String, BTreeMap<String, String>> = BTreeMap::new();
        let mut current_section: Option<String> = None;

        for (idx, raw_line) in content.lines().enumerate() {
            let line = raw_line.trim();
            if line.is_empty() || line.starts_with(';') || line.starts_with('#') {
                continue;
            }
            if line.starts_with('[') {
                if !line.ends_with(']') || line.len() < 3 {
                    return Err(ProfileError::IniParse {
                        path: path.to_path_buf(),
                        message: format!("malformed section header on line {}: '{line}'", idx + 1),
                    });
                }
                let section = line[1..line.len() - 1].trim().to_owned();
                sections.entry(section.clone()).or_default();
                current_section = Some(section);
                continue;
            }

            let Some(section) = current_section.as_deref() else {
                return Err(ProfileError::IniParse {
                    path: path.to_path_buf(),
                    message: format!("key-value pair outside section on line {}", idx + 1),
                });
            };

            let Some((key, value)) = line.split_once('=') else {
                return Err(ProfileError::IniParse {
                    path: path.to_path_buf(),
                    message: format!("expected 'key=value' on line {}: '{line}'", idx + 1),
                });
            };

            if let Some(entries) = sections.get_mut(section) {
                entries.insert(key.trim().to_ascii_lowercase(), value.trim().to_owned());
            }
        }

        Ok(Self { sections })
    }
}

/// Raw entry parsed from a `[ProfileN]` section in `profiles.ini`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniProfileEntry {
    /// Section name (e.g., `"Profile0"`).
    pub section: String,
    /// Display name.
    pub name: String,
    /// Raw path string as recorded in `profiles.ini`.
    pub path: String,
    /// Whether `path` is relative to the profile root directory.
    pub is_relative: bool,
    /// Legacy `Default=1` flag.
    pub is_legacy_default: bool,
    /// Optional `StoreID`.
    pub store_id: Option<String>,
    /// Optional `ShowSelector` flag.
    pub show_selector: Option<bool>,
}

/// Raw entry parsed from `[Install<HASH>]` (`profiles.ini`) or `[<HASH>]` (`installs.ini`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct IniInstallEntry {
    /// Installation hash string (without `Install` prefix).
    pub install_hash: String,
    /// Default profile path string for this installation.
    pub default_path: String,
    /// Whether Firefox locked this association (`Locked=1`).
    pub locked: bool,
}

/// Parsed contents of `profiles.ini`.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ProfilesIni {
    /// `[ProfileN]` entries in deterministic section-name order.
    pub profiles: Vec<IniProfileEntry>,
    /// `[Install<HASH>]` entries.
    pub installs: Vec<IniInstallEntry>,
}

/// Parse `profiles.ini` text into structured profile and install entries.
pub fn parse_profiles_ini(path: &Path, content: &str) -> Result<ProfilesIni> {
    let doc = IniDocument::parse(path, content)?;
    let mut parsed = ProfilesIni::default();

    for (section, fields) in &doc.sections {
        if let Some(suffix) = section.strip_prefix("Install")
            && !suffix.is_empty()
        {
            if let Some(default_path) = fields.get("default")
                && !default_path.is_empty()
            {
                let locked = fields.get("locked").is_some_and(|v| v == "1");
                parsed.installs.push(IniInstallEntry {
                    install_hash: suffix.to_owned(),
                    default_path: default_path.clone(),
                    locked,
                });
            }
            continue;
        }

        if section.starts_with("Profile")
            && let Some(raw_path) = fields.get("path")
            && !raw_path.is_empty()
        {
            let name = fields
                .get("name")
                .filter(|n| !n.is_empty())
                .cloned()
                .unwrap_or_else(|| raw_path.clone());
            let is_relative = fields.get("isrelative").map(|v| v != "0").unwrap_or(true);
            let is_legacy_default = fields.get("default").is_some_and(|v| v == "1");
            let store_id = fields.get("storeid").filter(|s| !s.is_empty()).cloned();
            let show_selector = fields.get("showselector").map(|v| v == "1");

            parsed.profiles.push(IniProfileEntry {
                section: section.clone(),
                name,
                path: raw_path.clone(),
                is_relative,
                is_legacy_default,
                store_id,
                show_selector,
            });
        }
    }

    Ok(parsed)
}

/// Parse `installs.ini` text into structured installation association entries.
pub fn parse_installs_ini(path: &Path, content: &str) -> Result<Vec<IniInstallEntry>> {
    let doc = IniDocument::parse(path, content)?;
    let mut entries = Vec::new();

    for (hash, fields) in &doc.sections {
        if let Some(default_path) = fields.get("default")
            && !default_path.is_empty()
        {
            let locked = fields.get("locked").is_some_and(|v| v == "1");
            entries.push(IniInstallEntry {
                install_hash: hash.clone(),
                default_path: default_path.clone(),
                locked,
            });
        }
    }

    Ok(entries)
}

/// Parse `compatibility.ini` text into [`CompatibilityMetadata`].
pub fn parse_compatibility_ini(path: &Path, content: &str) -> Result<CompatibilityMetadata> {
    let doc = IniDocument::parse(path, content)?;
    let Some(fields) = doc
        .sections
        .get("Compatibility")
        .or_else(|| doc.sections.get("compatibility"))
    else {
        return Ok(CompatibilityMetadata::default());
    };

    let (last_version, last_build_id) = match fields.get("lastversion") {
        Some(raw) => {
            let mut parts = raw.splitn(2, '_');
            let ver = parts
                .next()
                .filter(|v| !v.is_empty())
                .map(ToOwned::to_owned);
            let build = parts
                .next()
                .filter(|b| !b.is_empty())
                .map(ToOwned::to_owned);
            (ver, build)
        }
        None => (None, None),
    };

    Ok(CompatibilityMetadata {
        last_version,
        last_build_id,
        last_os_abi: fields.get("lastosabi").cloned(),
        last_platform_dir: fields.get("lastplatformdir").map(PathBuf::from),
        last_app_dir: fields.get("lastappdir").map(PathBuf::from),
    })
}
