//! Unprivileged desktop entrypoint (`onlyfox-desktop`).
//!
//! Composition root wiring GLib main context, `ThemeManager`, `DesktopBackend`
//! (read-only local inspection + `onlyfox-ipc` system daemon client), and
//! `onlyfox-ui`.

mod backend;
mod logging;
mod process_control;
mod service_client;
mod update_check;

use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

use onlyfox_core::AppPaths;
use onlyfox_ipc::constants::DESKTOP_APP_ID;
use onlyfox_theme_engine::{FileThemePersistence, ThemeManager, ThemeSearchPath, ThemeSource};
use onlyfox_ui::UiConfig;

const EMBEDDED_REFERENCE_THEME: &str =
    include_str!("../../../data/themes/onlyfox-reference/theme.toml");
const EMBEDDED_GLACIER_THEME: &str = include_str!("../../../data/themes/glacier/theme.toml");
const EMBEDDED_AURORA_THEME: &str = include_str!("../../../data/themes/aurora/theme.toml");
const FALLBACK_THEME_ID: &str = "onlyfox-reference";

fn main() -> ExitCode {
    logging::init_tracing();

    let paths = match AppPaths::from_process_env() {
        Ok(paths) => paths,
        Err(err) => {
            tracing::error!(error = %err, "failed to resolve OnlyFox user directories");
            return ExitCode::FAILURE;
        }
    };

    let theme_manager = build_theme_manager(&paths);

    tracing::info!(
        app_id = DESKTOP_APP_ID,
        version = env!("CARGO_PKG_VERSION"),
        config_dir = %paths.config_dir.display(),
        data_dir = %paths.data_dir.display(),
        themes_found = theme_manager.list_themes().len(),
        "starting onlyfox-desktop"
    );

    let cache_dir = paths.cache_dir.clone();
    let config = UiConfig {
        app_id: DESKTOP_APP_ID,
        version: env!("CARGO_PKG_VERSION"),
        config_dir: paths.config_dir,
        data_dir: paths.data_dir,
        cache_dir: paths.cache_dir,
        backup_dir: paths.backup_dir,
        service_status: service_client::probe_service_status(),
    };

    let backend = Arc::new(backend::DesktopBackend::new(&cache_dir));
    let status = onlyfox_ui::run_app(config, theme_manager, backend);
    if status == 0 {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn build_theme_manager(paths: &AppPaths) -> ThemeManager {
    let search_paths = vec![
        ThemeSearchPath {
            path: PathBuf::from("data/themes"),
            source: ThemeSource::BuiltIn,
        },
        ThemeSearchPath {
            path: PathBuf::from("/usr/share/onlyfox/themes"),
            source: ThemeSource::System,
        },
        ThemeSearchPath {
            path: paths.data_dir.join("themes"),
            source: ThemeSource::User,
        },
    ];

    let persistence = FileThemePersistence::new(paths.config_dir.join("theme.toml"));
    let mut manager = ThemeManager::new(search_paths, FALLBACK_THEME_ID, Box::new(persistence));

    for (source_name, toml) in [
        ("embedded://onlyfox-reference", EMBEDDED_REFERENCE_THEME),
        ("embedded://glacier", EMBEDDED_GLACIER_THEME),
        ("embedded://aurora", EMBEDDED_AURORA_THEME),
    ] {
        if let Err(err) = manager.register_embedded_theme(source_name, toml) {
            tracing::error!(error = %err, source = source_name, "failed to register embedded theme");
        }
    }

    for diag in manager.discover() {
        tracing::warn!(path = %diag.path.display(), reason = %diag.reason, "skipped invalid theme");
    }

    manager
}
