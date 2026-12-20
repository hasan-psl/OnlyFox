//! Persistence interface and atomic TOML file store for selected theme state.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Result, ThemeError};
use crate::resolved::ColorSchemePreference;

/// Persisted user selection state.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ThemeSelectionState {
    /// Selected theme identifier.
    pub theme_id: String,
    /// Selected light/dark/system preference.
    #[serde(default)]
    pub color_scheme: ColorSchemePreference,
}

impl Default for ThemeSelectionState {
    fn default() -> Self {
        Self {
            theme_id: "onlyfox-reference".to_owned(),
            color_scheme: ColorSchemePreference::System,
        }
    }
}

/// Abstract persistence store for [`ThemeSelectionState`].
pub trait ThemePersistence: Send + Sync {
    /// Load saved selection state, returning `Ok(None)` if no state file exists yet.
    fn load(&self) -> Result<Option<ThemeSelectionState>>;
    /// Persist selection state durably.
    fn save(&self, state: &ThemeSelectionState) -> Result<()>;
}

/// Atomic TOML file-backed [`ThemePersistence`] implementation.
#[derive(Debug, Clone)]
pub struct FileThemePersistence {
    path: PathBuf,
}

impl FileThemePersistence {
    /// Create a persistence store targeting `path` (e.g., `$XDG_CONFIG_HOME/onlyfox/theme.toml`).
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    /// Target file path.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ThemePersistence for FileThemePersistence {
    fn load(&self) -> Result<Option<ThemeSelectionState>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let raw = fs::read_to_string(&self.path)
            .map_err(|source| ThemeError::io("read theme selection", &self.path, source))?;
        let state = toml::from_str(&raw).map_err(|err| ThemeError::Persistence {
            path: self.path.clone(),
            message: err.to_string(),
        })?;
        Ok(Some(state))
    }

    fn save(&self, state: &ThemeSelectionState) -> Result<()> {
        if let Some(parent) = self.path.parent() {
            fs::create_dir_all(parent).map_err(|source| {
                ThemeError::io("create theme config directory", parent, source)
            })?;
        }

        let serialized = toml::to_string_pretty(state).map_err(|err| ThemeError::Persistence {
            path: self.path.clone(),
            message: err.to_string(),
        })?;

        let tmp_path = self.path.with_extension("toml.tmp");
        {
            let mut file = File::create(&tmp_path).map_err(|source| {
                ThemeError::io("create temporary theme state file", &tmp_path, source)
            })?;
            file.write_all(serialized.as_bytes()).map_err(|source| {
                ThemeError::io("write temporary theme state file", &tmp_path, source)
            })?;
            file.sync_all().map_err(|source| {
                ThemeError::io("sync temporary theme state file", &tmp_path, source)
            })?;
        }

        fs::rename(&tmp_path, &self.path)
            .map_err(|source| ThemeError::io("replace theme state file", &self.path, source))?;
        Ok(())
    }
}

/// In-memory persistence store useful for unit tests and ephemeral sessions.
#[derive(Debug, Default)]
pub struct MemoryThemePersistence {
    state: std::sync::Mutex<Option<ThemeSelectionState>>,
}

impl MemoryThemePersistence {
    /// Construct an empty in-memory persistence store.
    pub fn new() -> Self {
        Self::default()
    }
}

impl ThemePersistence for MemoryThemePersistence {
    fn load(&self) -> Result<Option<ThemeSelectionState>> {
        let guard = self.state.lock().map_err(|_| ThemeError::Persistence {
            path: PathBuf::from("<memory>"),
            message: "in-memory lock poisoned".to_owned(),
        })?;
        Ok(guard.clone())
    }

    fn save(&self, state: &ThemeSelectionState) -> Result<()> {
        let mut guard = self.state.lock().map_err(|_| ThemeError::Persistence {
            path: PathBuf::from("<memory>"),
            message: "in-memory lock poisoned".to_owned(),
        })?;
        *guard = Some(state.clone());
        Ok(())
    }
}
