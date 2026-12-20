//! Integration tests for `onlyfox-theme-engine`.

use std::fs;
use std::path::Path;

use onlyfox_theme_engine::{
    BackendCapabilities, ColorSchemePreference, FileThemePersistence, MemoryThemePersistence,
    ResolvedVariant, ThemeError, ThemeManager, ThemePersistence, ThemeSearchPath,
    ThemeSelectionState, ThemeSource, parse_manifest_file, validate_manifest,
};

fn minimal_theme_toml(id: &str, name: &str, schema_version: u32, dark_only: bool) -> String {
    let light_section = if dark_only {
        String::new()
    } else {
        r##"
[variants.light.palette]
window_bg = "#ffffff"
window_fg = "#111111"
surface_bg = "#f8f8f8"
surface_fg = "#111111"
header_bg = "#eeeeee"
header_fg = "#111111"
sidebar_bg = "#f0f0f0"
sidebar_fg = "#111111"
accent_bg = "#1c71d8"
accent_fg = "#ffffff"
"##
        .to_owned()
    };

    format!(
        r##"
[metadata]
id = "{id}"
name = "{name}"
version = "1.0.0"

[compatibility]
schema_version = {schema_version}
min_engine_api = 1

[variants]
default_variant = "dark"
{light_section}
[variants.dark.palette]
window_bg = "#1e1e1e"
window_fg = "#f2f2f2"
surface_bg = "#2a2a2a"
surface_fg = "#f2f2f2"
header_bg = "#252525"
header_fg = "#f2f2f2"
sidebar_bg = "#232323"
sidebar_fg = "#f2f2f2"
accent_bg = "#3584e4"
accent_fg = "#ffffff"
"##
    )
}

#[test]
fn reference_theme_manifest_is_valid() -> Result<(), Box<dyn std::error::Error>> {
    let manifest_path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/themes/onlyfox-reference/theme.toml");
    let manifest = parse_manifest_file(&manifest_path)?;
    let report = validate_manifest(&manifest, manifest_path.parent());
    assert!(report.is_valid(), "unexpected errors: {:?}", report.errors);
    Ok(())
}

#[test]
fn discovery_honors_source_precedence_and_skips_invalid() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let system_dir = tmp.path().join("system");
    let user_dir = tmp.path().join("user");

    fs::create_dir_all(system_dir.join("shared"))?;
    fs::write(
        system_dir.join("shared/theme.toml"),
        minimal_theme_toml("shared", "System Shared", 1, false),
    )?;

    // User theme overrides system theme with same ID.
    fs::create_dir_all(user_dir.join("shared"))?;
    fs::write(
        user_dir.join("shared/theme.toml"),
        minimal_theme_toml("shared", "User Override", 1, false),
    )?;

    // Incompatible schema version should be skipped cleanly with a diagnostic.
    fs::create_dir_all(user_dir.join("future"))?;
    fs::write(
        user_dir.join("future/theme.toml"),
        minimal_theme_toml("future", "Future Schema", 99, false),
    )?;

    let mut manager = ThemeManager::new(
        vec![
            ThemeSearchPath {
                path: system_dir,
                source: ThemeSource::System,
            },
            ThemeSearchPath {
                path: user_dir,
                source: ThemeSource::User,
            },
        ],
        "shared",
        Box::new(MemoryThemePersistence::new()),
    );

    let diags = manager.discover();
    assert_eq!(diags.len(), 1);
    assert_eq!(manager.list_themes().len(), 1);
    assert_eq!(manager.list_themes()[0].name, "User Override");
    Ok(())
}

#[test]
fn selection_falls_back_gracefully_and_unloads_previous() -> Result<(), Box<dyn std::error::Error>>
{
    let tmp = tempfile::tempdir()?;
    let dir = tmp.path().join("themes");
    fs::create_dir_all(dir.join("alt"))?;
    fs::write(
        dir.join("alt/theme.toml"),
        minimal_theme_toml("alt", "Alt Dark Only", 1, true),
    )?;

    let mut manager = ThemeManager::new(
        vec![ThemeSearchPath {
            path: dir,
            source: ThemeSource::User,
        }],
        "fallback",
        Box::new(MemoryThemePersistence::new()),
    );
    manager.register_embedded_theme(
        "embedded",
        &minimal_theme_toml("fallback", "Fallback", 1, false),
    )?;
    manager.discover();

    let caps = BackendCapabilities::gtk_css_baseline();

    // Missing theme falls back gracefully without erroring.
    let missing =
        manager.select_theme("does-not-exist", ColorSchemePreference::Light, false, &caps)?;
    assert!(missing.fallback_used);
    assert_eq!(missing.resolved.metadata.id, "fallback");
    assert_eq!(missing.resolved.variant, ResolvedVariant::Light);
    assert!(manager.is_loaded("fallback"));

    // Selecting dark-only theme with Light preference substitutes Dark and unloads previous.
    let alt = manager.select_theme("alt", ColorSchemePreference::Light, false, &caps)?;
    assert!(!alt.fallback_used);
    assert!(alt.resolved.variant_substituted);
    assert_eq!(alt.resolved.variant, ResolvedVariant::Dark);
    assert!(manager.is_loaded("alt"));
    assert!(!manager.is_loaded("fallback"));

    assert!(manager.unload_theme("alt"));
    assert!(!manager.is_loaded("alt"));
    assert!(manager.active_theme_id().is_none());
    Ok(())
}

#[cfg(unix)]
#[test]
fn resource_loader_blocks_symlink_escape() -> Result<(), Box<dyn std::error::Error>> {
    use std::collections::BTreeMap;
    use std::os::unix::fs::symlink;

    use onlyfox_theme_engine::{ResourceBundle, ResourceEntry, ResourceKind};

    let tmp = tempfile::tempdir()?;
    let secret = tmp.path().join("secret.txt");
    fs::write(&secret, b"top-secret")?;

    let theme_dir = tmp.path().join("theme");
    fs::create_dir_all(theme_dir.join("assets"))?;
    symlink(&secret, theme_dir.join("assets/leak.png"))?;

    let mut entries = BTreeMap::new();
    entries.insert(
        "leak".to_owned(),
        ResourceEntry {
            path: "assets/leak.png".to_owned(),
            kind: ResourceKind::Image,
        },
    );

    let err = ResourceBundle::load_from_dir("test", &theme_dir, &entries, 1024);
    assert!(matches!(err, Err(ThemeError::UnsafeResourcePath { .. })));
    Ok(())
}

#[test]
fn file_persistence_round_trips_atomically() -> Result<(), Box<dyn std::error::Error>> {
    let tmp = tempfile::tempdir()?;
    let path = tmp.path().join("nested/theme.toml");
    let store = FileThemePersistence::new(&path);

    assert!(store.load()?.is_none());

    let state = ThemeSelectionState {
        theme_id: "custom-theme".to_owned(),
        color_scheme: ColorSchemePreference::Dark,
    };
    store.save(&state)?;

    let reloaded = store.load()?;
    assert_eq!(reloaded, Some(state));
    assert!(!path.with_extension("toml.tmp").exists());
    Ok(())
}
