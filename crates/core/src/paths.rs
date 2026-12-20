//! Configuration, application-data, state, cache, and system directory resolution.
//!
//! User paths follow the XDG Base Directory Specification (relative paths in
//! `XDG_*` variables are ignored per spec). System paths are fixed constants
//! owned by `onlyfox-daemon`.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};

use crate::error::{CoreError, PathError, Result};

/// Application subdirectory name appended to XDG base directories.
pub const APP_DIR_NAME: &str = "onlyfox";

/// Fixed system-wide directories used by `onlyfox-daemon`.
pub struct SystemPaths;

impl SystemPaths {
    /// System configuration directory (`/etc/onlyfox`).
    pub const CONFIG_DIR: &'static str = "/etc/onlyfox";

    /// Persistent daemon state directory (`/var/lib/onlyfox`).
    pub const STATE_DIR: &'static str = "/var/lib/onlyfox";

    /// Ephemeral runtime directory (`/run/onlyfox`).
    pub const RUNTIME_DIR: &'static str = "/run/onlyfox";

    /// Backup directory for atomic APT config rollback snapshots (`/var/lib/onlyfox/backups`).
    pub const BACKUP_DIR: &'static str = "/var/lib/onlyfox/backups";
}

/// Snapshot of environment variables needed to resolve [`AppPaths`].
///
/// Passing this struct explicitly allows pure, thread-safe unit tests without
/// mutating process-global environment variables (which is `unsafe` in Rust 2024).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EnvSnapshot {
    /// Value of `HOME`.
    pub home: Option<OsString>,
    /// Value of `XDG_CONFIG_HOME`.
    pub xdg_config_home: Option<OsString>,
    /// Value of `XDG_DATA_HOME`.
    pub xdg_data_home: Option<OsString>,
    /// Value of `XDG_STATE_HOME`.
    pub xdg_state_home: Option<OsString>,
    /// Value of `XDG_CACHE_HOME`.
    pub xdg_cache_home: Option<OsString>,
}

impl EnvSnapshot {
    /// Capture the current process environment.
    pub fn from_process() -> Self {
        Self {
            home: std::env::var_os("HOME"),
            xdg_config_home: std::env::var_os("XDG_CONFIG_HOME"),
            xdg_data_home: std::env::var_os("XDG_DATA_HOME"),
            xdg_state_home: std::env::var_os("XDG_STATE_HOME"),
            xdg_cache_home: std::env::var_os("XDG_CACHE_HOME"),
        }
    }
}

/// Resolved per-user OnlyFox directories following the XDG Base Directory Specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AppPaths {
    /// Configuration files (`$XDG_CONFIG_HOME/onlyfox` or `~/.config/onlyfox`).
    pub config_dir: PathBuf,
    /// Persistent application data (`$XDG_DATA_HOME/onlyfox` or `~/.local/share/onlyfox`).
    pub data_dir: PathBuf,
    /// User-facing state (`$XDG_STATE_HOME/onlyfox` or `~/.local/state/onlyfox`).
    pub state_dir: PathBuf,
    /// Regenerable caches (`$XDG_CACHE_HOME/onlyfox` or `~/.cache/onlyfox`).
    pub cache_dir: PathBuf,
    /// Default destination for profile backup archives (`<data_dir>/backups`).
    pub backup_dir: PathBuf,
}

impl AppPaths {
    /// Resolve user directories from the current process environment.
    pub fn from_process_env() -> Result<Self> {
        Self::resolve_from_env(&EnvSnapshot::from_process())
    }

    /// Resolve user directories from an explicit [`EnvSnapshot`].
    ///
    /// Per the XDG Base Directory Specification, any `XDG_*` value that is empty
    /// or not an absolute path is ignored and falls back to the `$HOME` default.
    pub fn resolve_from_env(env: &EnvSnapshot) -> Result<Self> {
        let home = env.home.as_deref().and_then(absolute_non_empty);

        let config_base = resolve_base(env.xdg_config_home.as_deref(), home.as_deref(), ".config")?;
        let data_base = resolve_base(
            env.xdg_data_home.as_deref(),
            home.as_deref(),
            ".local/share",
        )?;
        let state_base = resolve_base(
            env.xdg_state_home.as_deref(),
            home.as_deref(),
            ".local/state",
        )?;
        let cache_base = resolve_base(env.xdg_cache_home.as_deref(), home.as_deref(), ".cache")?;

        let config_dir = config_base.join(APP_DIR_NAME);
        let data_dir = data_base.join(APP_DIR_NAME);
        let state_dir = state_base.join(APP_DIR_NAME);
        let cache_dir = cache_base.join(APP_DIR_NAME);
        let backup_dir = data_dir.join("backups");

        Ok(Self {
            config_dir,
            data_dir,
            state_dir,
            cache_dir,
            backup_dir,
        })
    }

    /// Ensure all user OnlyFox directories exist on disk.
    pub fn ensure_all(&self) -> Result<()> {
        for dir in [
            &self.config_dir,
            &self.data_dir,
            &self.state_dir,
            &self.cache_dir,
            &self.backup_dir,
        ] {
            ensure_dir(dir)?;
        }
        Ok(())
    }
}

/// Create `path` (and any missing parents) if it does not already exist.
pub fn ensure_dir(path: &Path) -> Result<()> {
    fs::create_dir_all(path).map_err(|source| CoreError::io("create directory", path, source))
}

fn absolute_non_empty(value: &std::ffi::OsStr) -> Option<PathBuf> {
    if value.is_empty() {
        return None;
    }
    let path = Path::new(value);
    path.is_absolute().then(|| path.to_path_buf())
}

fn resolve_base(
    xdg_value: Option<&std::ffi::OsStr>,
    home: Option<&Path>,
    fallback_suffix: &str,
) -> std::result::Result<PathBuf, PathError> {
    if let Some(base) = xdg_value.and_then(absolute_non_empty) {
        return Ok(base);
    }
    match home {
        Some(h) => Ok(h.join(fallback_suffix)),
        None => Err(PathError::MissingHome),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn falls_back_to_home_defaults() {
        let env = EnvSnapshot {
            home: Some(OsString::from("/home/alice")),
            ..Default::default()
        };
        let paths = AppPaths::resolve_from_env(&env);
        assert!(paths.is_ok());
        if let Ok(p) = paths {
            assert_eq!(p.config_dir, PathBuf::from("/home/alice/.config/onlyfox"));
            assert_eq!(
                p.data_dir,
                PathBuf::from("/home/alice/.local/share/onlyfox")
            );
            assert_eq!(
                p.state_dir,
                PathBuf::from("/home/alice/.local/state/onlyfox")
            );
            assert_eq!(p.cache_dir, PathBuf::from("/home/alice/.cache/onlyfox"));
            assert_eq!(
                p.backup_dir,
                PathBuf::from("/home/alice/.local/share/onlyfox/backups")
            );
        }
    }

    #[test]
    fn honors_absolute_xdg_overrides() {
        let env = EnvSnapshot {
            home: Some(OsString::from("/home/alice")),
            xdg_config_home: Some(OsString::from("/custom/cfg")),
            xdg_data_home: Some(OsString::from("/custom/data")),
            xdg_state_home: Some(OsString::from("/custom/state")),
            xdg_cache_home: Some(OsString::from("/custom/cache")),
        };
        let paths = AppPaths::resolve_from_env(&env);
        assert!(paths.is_ok());
        if let Ok(p) = paths {
            assert_eq!(p.config_dir, PathBuf::from("/custom/cfg/onlyfox"));
            assert_eq!(p.data_dir, PathBuf::from("/custom/data/onlyfox"));
            assert_eq!(p.state_dir, PathBuf::from("/custom/state/onlyfox"));
            assert_eq!(p.cache_dir, PathBuf::from("/custom/cache/onlyfox"));
            assert_eq!(p.backup_dir, PathBuf::from("/custom/data/onlyfox/backups"));
        }
    }

    #[test]
    fn ignores_relative_xdg_paths() {
        let env = EnvSnapshot {
            home: Some(OsString::from("/home/alice")),
            xdg_config_home: Some(OsString::from("relative/cfg")),
            xdg_data_home: Some(OsString::from("")),
            ..Default::default()
        };
        let paths = AppPaths::resolve_from_env(&env);
        assert!(paths.is_ok());
        if let Ok(p) = paths {
            assert_eq!(p.config_dir, PathBuf::from("/home/alice/.config/onlyfox"));
            assert_eq!(
                p.data_dir,
                PathBuf::from("/home/alice/.local/share/onlyfox")
            );
        }
    }

    #[test]
    fn fails_cleanly_when_home_missing_and_xdg_unset() {
        let env = EnvSnapshot::default();
        assert!(matches!(
            AppPaths::resolve_from_env(&env),
            Err(CoreError::Path(PathError::MissingHome))
        ));
    }
}
