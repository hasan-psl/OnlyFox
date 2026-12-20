//! Thin GTK4/libadwaita adapter applying `onlyfox-theme-engine` + `onlyfox-renderer`
//! output without exposing theme internals to individual UI pages.

use std::cell::{Cell, RefCell};
use std::rc::Rc;

use libadwaita as adw;
use onlyfox_renderer::{
    EffectPipeline, GtkCssRenderer, QualityProfile, RenderCache, RenderingBackend,
};
use onlyfox_theme_engine::{ActivationOutcome, ColorSchemePreference, ThemeManager, ThemeMetadata};

/// Lightweight summary of the currently applied theme safe to show in Settings/Preferences.
#[derive(Debug, Clone)]
pub(crate) struct AppliedThemeSummary {
    pub theme_name: String,
    pub backend_id: &'static str,
    pub fallback_used: bool,
    pub degraded_summary: Option<String>,
}

/// Coordinates a [`ThemeManager`], [`GtkCssRenderer`], and a single replaceable
/// `gtk4::CssProvider` bound to the default GDK display.
pub(crate) struct ThemeController {
    manager: RefCell<ThemeManager>,
    renderer: GtkCssRenderer,
    cache: RefCell<RenderCache>,
    quality: Cell<QualityProfile>,
    provider: RefCell<Option<gtk4::CssProvider>>,
    summary: RefCell<Option<AppliedThemeSummary>>,
    in_apply: Cell<bool>,
}

impl ThemeController {
    /// Wrap a prepared [`ThemeManager`] in a UI-thread controller.
    pub(crate) fn new(manager: ThemeManager) -> Rc<Self> {
        Rc::new(Self {
            manager: RefCell::new(manager),
            renderer: GtkCssRenderer::new(),
            cache: RefCell::new(RenderCache::default()),
            quality: Cell::new(QualityProfile::Full),
            provider: RefCell::new(None),
            summary: RefCell::new(None),
            in_apply: Cell::new(false),
        })
    }

    /// Attach the single application CSS provider to the default display and
    /// restore/apply the persisted theme selection.
    pub(crate) fn initialize_on_startup(self: &Rc<Self>) {
        if let Some(display) = gtk4::gdk::Display::default() {
            let provider = gtk4::CssProvider::new();
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
            *self.provider.borrow_mut() = Some(provider);
        }

        let system_dark = adw::StyleManager::default().is_dark();
        let caps = self.renderer.capabilities();
        let outcome = self
            .manager
            .borrow_mut()
            .restore_and_activate(system_dark, &caps);

        match outcome {
            Ok(activated) => self.apply_outcome(activated),
            Err(err) => {
                // Keep UI usable even if both requested and fallback themes fail.
                tracing::error!(error = %err, "failed to activate any theme; using native libadwaita styling");
            }
        }

        // Re-resolve automatically when the desktop toggles light/dark mode.
        let controller_weak = Rc::downgrade(self);
        adw::StyleManager::default().connect_dark_notify(move |style_mgr| {
            let Some(ctrl) = controller_weak.upgrade() else {
                return;
            };
            if ctrl.in_apply.get() {
                return;
            }
            let pref = ctrl.color_scheme_preference();
            if pref != ColorSchemePreference::System {
                return;
            }
            let caps = ctrl.renderer.capabilities();
            let active_id = ctrl
                .active_theme_id()
                .unwrap_or_else(|| ctrl.fallback_theme_id());
            if let Ok(activated) =
                ctrl.manager
                    .borrow_mut()
                    .select_theme(&active_id, pref, style_mgr.is_dark(), &caps)
            {
                ctrl.apply_outcome(activated);
            }
        });
    }

    /// List discovered valid theme metadata sorted by theme ID.
    pub(crate) fn themes(&self) -> Vec<ThemeMetadata> {
        self.manager
            .borrow()
            .list_themes()
            .into_iter()
            .cloned()
            .collect()
    }

    /// Currently active theme ID.
    pub(crate) fn active_theme_id(&self) -> Option<String> {
        self.manager
            .borrow()
            .active_theme_id()
            .map(ToOwned::to_owned)
    }

    /// Configured fallback theme ID.
    pub(crate) fn fallback_theme_id(&self) -> String {
        self.manager.borrow().fallback_theme_id().to_owned()
    }

    /// Currently selected color-scheme preference.
    pub(crate) fn color_scheme_preference(&self) -> ColorSchemePreference {
        self.manager.borrow().color_scheme_preference()
    }

    /// Most recent applied theme summary.
    pub(crate) fn summary(&self) -> Option<AppliedThemeSummary> {
        self.summary.borrow().clone()
    }

    /// Select, persist, render, and apply a theme and color-scheme preference.
    pub(crate) fn select(
        &self,
        theme_id: &str,
        preference: ColorSchemePreference,
    ) -> Option<String> {
        let caps = self.renderer.capabilities();
        let system_dark = adw::StyleManager::default().is_dark();
        let result =
            self.manager
                .borrow_mut()
                .select_theme(theme_id, preference, system_dark, &caps);

        match result {
            Ok(outcome) => {
                let fallback_note = outcome.fallback_used.then(|| {
                    format!(
                        "Theme '{}' unavailable; fell back to '{}'",
                        theme_id, outcome.resolved.metadata.name
                    )
                });
                self.apply_outcome(outcome);
                fallback_note
            }
            Err(err) => {
                tracing::error!(error = %err, theme_id, "failed to apply theme");
                Some(format!("Could not apply theme '{theme_id}': {err}"))
            }
        }
    }

    fn apply_outcome(&self, outcome: ActivationOutcome) {
        self.in_apply.set(true);

        let adw_scheme = match outcome.resolved.preference {
            ColorSchemePreference::System => adw::ColorScheme::Default,
            ColorSchemePreference::Light => adw::ColorScheme::ForceLight,
            ColorSchemePreference::Dark => adw::ColorScheme::ForceDark,
        };
        adw::StyleManager::default().set_color_scheme(adw_scheme);

        for msg in &outcome.messages {
            tracing::warn!(theme_id = %outcome.resolved.metadata.id, "{msg}");
        }

        let pipeline = EffectPipeline::from_theme_effects(&outcome.resolved.effects);
        let quality = self.quality.get();
        let rendered_res = self.renderer.render_cached(
            &outcome.resolved,
            &pipeline,
            quality,
            &mut self.cache.borrow_mut(),
        );
        match rendered_res {
            Ok(rendered) => {
                if let Some(provider) = self.provider.borrow().as_ref() {
                    provider.load_from_string(&rendered.gtk_css);
                }
                for warning in &rendered.warnings {
                    tracing::info!(theme_id = %rendered.theme_id, "{warning}");
                }
                let degraded_summary = if rendered.degraded_effects.is_empty() {
                    None
                } else {
                    let labels = rendered
                        .degraded_effects
                        .iter()
                        .map(|d| format!("{} -> {:?}", d.capability.label(), d.fallback))
                        .collect::<Vec<_>>()
                        .join(", ");
                    Some(format!(
                        "{} optional effect(s) degraded ({labels})",
                        rendered.degraded_effects.len()
                    ))
                };

                *self.summary.borrow_mut() = Some(AppliedThemeSummary {
                    theme_name: outcome.resolved.metadata.name,
                    backend_id: rendered.backend_id,
                    fallback_used: outcome.fallback_used,
                    degraded_summary,
                });
            }
            Err(err) => {
                tracing::error!(error = %err, "renderer failed to compile theme CSS");
            }
        }

        self.in_apply.set(false);
    }
}
