//! Central theme manager coordinating discovery, loading, unloading,
//! selection, fallback, resource lifecycle, and persistence.

use std::collections::BTreeMap;

use crate::capability::BackendCapabilities;
use crate::discovery::{
    DiscoveredTheme, DiscoveryDiagnostic, ThemeSearchPath, ThemeSource, discover_themes,
};
use crate::error::{Result, ThemeError};
use crate::parser::parse_manifest_str;
use crate::persistence::{ThemePersistence, ThemeSelectionState};
use crate::resolved::{ColorSchemePreference, ResolvedTheme, resolve_theme};
use crate::resources::{ResourceBundle, default_resource_limit};
use crate::schema::ThemeMetadata;
use crate::validation::{ensure_valid, validate_manifest};

/// A currently loaded theme (manifest metadata + validated resource bundle).
#[derive(Debug, Clone)]
pub struct LoadedTheme {
    /// Catalog entry.
    pub entry: DiscoveredTheme,
    /// Validated static resource buffers (cleared on unload).
    pub resources: ResourceBundle,
}

/// Result returned when activating a theme with automatic graceful fallback.
#[derive(Debug, Clone)]
pub struct ActivationOutcome {
    /// Resolved theme ready to hand to a rendering backend.
    pub resolved: ResolvedTheme,
    /// Whether a fallback theme was substituted because the requested one failed.
    pub fallback_used: bool,
    /// Non-fatal warnings or fallback explanation messages.
    pub messages: Vec<String>,
}

/// Manages the lifecycle of themes without coupling to GTK or Firefox logic.
pub struct ThemeManager {
    search_paths: Vec<ThemeSearchPath>,
    catalog: BTreeMap<String, DiscoveredTheme>,
    loaded: BTreeMap<String, LoadedTheme>,
    discovery_diagnostics: Vec<DiscoveryDiagnostic>,
    fallback_theme_id: String,
    active_theme_id: Option<String>,
    preference: ColorSchemePreference,
    max_resource_bytes: u64,
    persistence: Box<dyn ThemePersistence>,
}

impl ThemeManager {
    /// Create a new [`ThemeManager`] with configured search roots and persistence store.
    pub fn new(
        search_paths: Vec<ThemeSearchPath>,
        fallback_theme_id: impl Into<String>,
        persistence: Box<dyn ThemePersistence>,
    ) -> Self {
        Self {
            search_paths,
            catalog: BTreeMap::new(),
            loaded: BTreeMap::new(),
            discovery_diagnostics: Vec::new(),
            fallback_theme_id: fallback_theme_id.into(),
            active_theme_id: None,
            preference: ColorSchemePreference::System,
            max_resource_bytes: default_resource_limit(),
            persistence,
        }
    }

    /// Register a compiled-in fallback theme from TOML text.
    ///
    /// Disk themes with higher [`ThemeSource`] precedence automatically override it.
    pub fn register_embedded_theme(
        &mut self,
        source_name: &str,
        toml_content: &str,
    ) -> Result<String> {
        let manifest = parse_manifest_str(source_name, toml_content)?;
        let report = validate_manifest(&manifest, None);
        ensure_valid(&manifest, &report)?;

        let id = manifest.metadata.id.clone();
        self.catalog.insert(
            id.clone(),
            DiscoveredTheme {
                metadata: manifest.metadata.clone(),
                source: ThemeSource::Embedded,
                root_dir: None,
                manifest,
                warnings: report.warnings,
            },
        );
        Ok(id)
    }

    /// Scan all configured search directories and refresh the catalog.
    ///
    /// Embedded themes remain registered and are only overridden by higher-precedence
    /// disk themes sharing the same ID.
    pub fn discover(&mut self) -> &[DiscoveryDiagnostic] {
        let embedded: BTreeMap<String, DiscoveredTheme> = self
            .catalog
            .iter()
            .filter(|(_, entry)| entry.source == ThemeSource::Embedded)
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect();

        let scanned = discover_themes(&self.search_paths);
        let mut merged = embedded;
        for (id, entry) in scanned.themes {
            merged.insert(id, entry);
        }

        self.catalog = merged;
        self.discovery_diagnostics = scanned.diagnostics;
        &self.discovery_diagnostics
    }

    /// List metadata for all valid themes currently in the catalog.
    pub fn list_themes(&self) -> Vec<&ThemeMetadata> {
        self.catalog.values().map(|t| &t.metadata).collect()
    }

    /// Retrieve discovery diagnostics from the most recent scan.
    pub fn discovery_diagnostics(&self) -> &[DiscoveryDiagnostic] {
        &self.discovery_diagnostics
    }

    /// Currently active theme ID, if any.
    pub fn active_theme_id(&self) -> Option<&str> {
        self.active_theme_id.as_deref()
    }

    /// Current color-scheme preference.
    pub fn color_scheme_preference(&self) -> ColorSchemePreference {
        self.preference
    }

    /// Explicit ID of the fallback theme.
    pub fn fallback_theme_id(&self) -> &str {
        &self.fallback_theme_id
    }

    /// Whether `theme_id` currently has loaded resources held in memory.
    pub fn is_loaded(&self, theme_id: &str) -> bool {
        self.loaded.contains_key(theme_id)
    }

    /// Load a theme and its validated static resources into memory.
    pub fn load_theme(&mut self, theme_id: &str) -> Result<&LoadedTheme> {
        if !self.loaded.contains_key(theme_id) {
            let entry = self
                .catalog
                .get(theme_id)
                .cloned()
                .ok_or_else(|| ThemeError::NotFound(theme_id.to_owned()))?;

            let resources = match &entry.root_dir {
                Some(root) => ResourceBundle::load_from_dir(
                    theme_id,
                    root,
                    &entry.manifest.resources,
                    self.max_resource_bytes,
                )?,
                None => ResourceBundle::empty(theme_id),
            };

            self.loaded
                .insert(theme_id.to_owned(), LoadedTheme { entry, resources });
        }

        self.loaded
            .get(theme_id)
            .ok_or_else(|| ThemeError::NotFound(theme_id.to_owned()))
    }

    /// Explicitly unload a theme and release its cached resources.
    ///
    /// Returns `true` if the theme had been loaded.
    pub fn unload_theme(&mut self, theme_id: &str) -> bool {
        if let Some(mut removed) = self.loaded.remove(theme_id) {
            removed.resources.unload();
            if self.active_theme_id.as_deref() == Some(theme_id) {
                self.active_theme_id = None;
            }
            true
        } else {
            false
        }
    }

    /// Restore persisted selection (if present) and activate it with graceful fallback.
    pub fn restore_and_activate(
        &mut self,
        system_prefers_dark: bool,
        capabilities: &BackendCapabilities,
    ) -> Result<ActivationOutcome> {
        let mut messages = Vec::new();
        let saved = match self.persistence.load() {
            Ok(Some(state)) => state,
            Ok(None) => ThemeSelectionState {
                theme_id: self.fallback_theme_id.clone(),
                color_scheme: ColorSchemePreference::System,
            },
            Err(err) => {
                messages.push(format!("Could not read saved theme preference: {err}"));
                ThemeSelectionState {
                    theme_id: self.fallback_theme_id.clone(),
                    color_scheme: ColorSchemePreference::System,
                }
            }
        };

        let mut outcome = self.activate_internal(
            &saved.theme_id,
            saved.color_scheme,
            system_prefers_dark,
            capabilities,
            false,
        )?;
        messages.extend(outcome.messages);
        outcome.messages = messages;
        Ok(outcome)
    }

    /// Select, persist, load, and resolve a theme with automatic fallback on failure.
    pub fn select_theme(
        &mut self,
        theme_id: &str,
        preference: ColorSchemePreference,
        system_prefers_dark: bool,
        capabilities: &BackendCapabilities,
    ) -> Result<ActivationOutcome> {
        self.activate_internal(
            theme_id,
            preference,
            system_prefers_dark,
            capabilities,
            true,
        )
    }

    fn activate_internal(
        &mut self,
        requested_id: &str,
        preference: ColorSchemePreference,
        system_prefers_dark: bool,
        capabilities: &BackendCapabilities,
        persist: bool,
    ) -> Result<ActivationOutcome> {
        let mut messages = Vec::new();
        let mut fallback_used = false;
        let previous_id = self.active_theme_id.clone();

        let (resolved_id, resolved) = match self.try_load_and_resolve(
            requested_id,
            preference,
            system_prefers_dark,
            capabilities,
        ) {
            Ok(resolved) => (requested_id.to_owned(), resolved),
            Err(primary_err) => {
                fallback_used = true;
                messages.push(format!(
                        "Theme '{requested_id}' could not be loaded ({primary_err}); falling back to '{}'",
                        self.fallback_theme_id
                    ));
                let fallback_id = self.fallback_theme_id.clone();
                let resolved = self
                    .try_load_and_resolve(
                        &fallback_id,
                        preference,
                        system_prefers_dark,
                        capabilities,
                    )
                    .map_err(|fb_err| {
                        ThemeError::FallbackFailed(format!(
                            "requested='{primary_err}', fallback='{fb_err}'"
                        ))
                    })?;
                (fallback_id, resolved)
            }
        };

        if let Some(entry) = self.catalog.get(&resolved_id) {
            for warn in &entry.warnings {
                messages.push(format!("{}: {}", warn.field, warn.message));
            }
        }

        if let Some(prev) = previous_id
            && prev != resolved_id
        {
            self.unload_theme(&prev);
        }

        self.active_theme_id = Some(resolved_id.clone());
        self.preference = preference;

        if persist {
            let state = ThemeSelectionState {
                theme_id: resolved_id,
                color_scheme: preference,
            };
            if let Err(err) = self.persistence.save(&state) {
                messages.push(format!("Theme applied for session, but save failed: {err}"));
            }
        }

        Ok(ActivationOutcome {
            resolved,
            fallback_used,
            messages,
        })
    }

    fn try_load_and_resolve(
        &mut self,
        theme_id: &str,
        preference: ColorSchemePreference,
        system_prefers_dark: bool,
        capabilities: &BackendCapabilities,
    ) -> Result<ResolvedTheme> {
        let loaded = self.load_theme(theme_id)?;
        resolve_theme(
            &loaded.entry.manifest,
            preference,
            system_prefers_dark,
            capabilities,
        )
    }
}
