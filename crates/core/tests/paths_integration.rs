//! Integration tests for `onlyfox-core` path resolution and directory creation.

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};

use onlyfox_core::{AppPaths, EnvSnapshot, SystemPaths};

fn unique_temp_root(label: &str) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let nanos = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "onlyfox-test-{label}-{}-{nanos}",
        std::process::id()
    ));
    fs::create_dir_all(&dir)?;
    Ok(dir)
}

#[test]
fn ensure_all_creates_expected_xdg_hierarchy() -> Result<(), Box<dyn std::error::Error>> {
    let root = unique_temp_root("xdg")?;

    let env = EnvSnapshot {
        home: Some(OsString::from(root.as_os_str())),
        xdg_config_home: Some(OsString::from(root.join("cfg").as_os_str())),
        xdg_data_home: Some(OsString::from(root.join("data").as_os_str())),
        xdg_state_home: Some(OsString::from(root.join("state").as_os_str())),
        xdg_cache_home: Some(OsString::from(root.join("cache").as_os_str())),
    };

    let paths = AppPaths::resolve_from_env(&env)?;
    paths.ensure_all()?;

    assert!(paths.config_dir.is_dir());
    assert!(paths.data_dir.is_dir());
    assert!(paths.state_dir.is_dir());
    assert!(paths.cache_dir.is_dir());
    assert!(paths.backup_dir.is_dir());
    assert_eq!(paths.backup_dir, paths.data_dir.join("backups"));

    fs::remove_dir_all(&root)?;
    Ok(())
}

#[test]
fn system_paths_are_absolute_and_namespaced() {
    for path in [
        SystemPaths::CONFIG_DIR,
        SystemPaths::STATE_DIR,
        SystemPaths::RUNTIME_DIR,
        SystemPaths::BACKUP_DIR,
    ] {
        assert!(path.starts_with('/'));
        assert!(path.contains("onlyfox"));
    }
}
