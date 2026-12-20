//! Settings destination wired to `ThemeController` and `PreferencesDialog`.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;
use onlyfox_theme_engine::ColorSchemePreference;

use crate::components::status_badge::{BadgeTone, status_badge};
use crate::pages::PageContext;

/// Build the Settings page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();

    let appearance_group = adw::PreferencesGroup::builder()
        .title("Appearance")
        .description("Driven by onlyfox-theme-engine and persisted to your config directory.")
        .build();

    let themes = ctx.theme_controller.themes();
    let active_id = ctx.theme_controller.active_theme_id();
    let theme_names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    let theme_ids: Vec<String> = themes.iter().map(|t| t.id.clone()).collect();
    let selected_theme_idx = active_id
        .as_deref()
        .and_then(|id| theme_ids.iter().position(|candidate| candidate == id))
        .unwrap_or(0) as u32;

    let theme_model = gtk4::StringList::new(&theme_names);
    let theme_row = adw::ComboRow::builder()
        .title("Theme")
        .subtitle("Declarative theme loaded from built-in, system, or user theme directories")
        .model(&theme_model)
        .selected(selected_theme_idx)
        .sensitive(!themes.is_empty())
        .build();

    let renderer_row = adw::ActionRow::builder()
        .title("Active Renderer")
        .use_markup(false)
        .build();
    let renderer_badge = status_badge("gtk-css", BadgeTone::Neutral);
    renderer_row.add_suffix(&renderer_badge);

    let sync_renderer_row = {
        let ctrl = Rc::clone(ctx.theme_controller);
        let row = renderer_row.clone();
        let badge = renderer_badge.clone();
        Rc::new(move || {
            let Some(summary) = ctrl.summary() else {
                row.set_visible(false);
                return;
            };
            row.set_visible(true);
            let subtitle = match &summary.degraded_summary {
                Some(degraded) => format!("{} — {degraded}", summary.theme_name),
                None => format!(
                    "{} — all requested effects supported natively.",
                    summary.theme_name
                ),
            };
            row.set_subtitle(&subtitle);
            badge.set_label(summary.backend_id);
            for cls in ["dim-label", "accent", "warning", "error", "success"] {
                badge.remove_css_class(cls);
            }
            let cls = if summary.fallback_used || summary.degraded_summary.is_some() {
                "warning"
            } else {
                "success"
            };
            badge.add_css_class(cls);
        })
    };
    sync_renderer_row();

    {
        let ctrl = Rc::clone(ctx.theme_controller);
        let ids = theme_ids;
        let notify = Rc::clone(ctx.notify);
        let sync = Rc::clone(&sync_renderer_row);
        theme_row.connect_selected_notify(move |row| {
            let idx = row.selected() as usize;
            if let Some(id) = ids.get(idx)
                && ctrl.active_theme_id().as_deref() != Some(id.as_str())
            {
                let pref = ctrl.color_scheme_preference();
                if let Some(note) = ctrl.select(id, pref) {
                    notify(&note);
                } else {
                    let display = ctrl
                        .summary()
                        .map(|s| s.theme_name)
                        .unwrap_or_else(|| id.clone());
                    notify(&format!("Theme changed to {display}"));
                }
                sync();
            }
        });
    }
    appearance_group.add(&theme_row);

    let scheme_model = gtk4::StringList::new(&[
        ColorSchemePreference::System.label(),
        ColorSchemePreference::Light.label(),
        ColorSchemePreference::Dark.label(),
    ]);

    let color_row = adw::ComboRow::builder()
        .title("Color Scheme")
        .subtitle("Switch between automatic system, light, and dark variants")
        .model(&scheme_model)
        .selected(ctx.theme_controller.color_scheme_preference().to_index())
        .build();

    {
        let ctrl = Rc::clone(ctx.theme_controller);
        let notify = Rc::clone(ctx.notify);
        let sync = Rc::clone(&sync_renderer_row);
        color_row.connect_selected_notify(move |row| {
            let pref = ColorSchemePreference::from_index(row.selected());
            if ctrl.color_scheme_preference() != pref {
                let id = ctrl
                    .active_theme_id()
                    .unwrap_or_else(|| ctrl.fallback_theme_id());
                if let Some(note) = ctrl.select(&id, pref) {
                    notify(&note);
                } else {
                    notify(&format!("Appearance set to {}", pref.label()));
                }
                sync();
            }
        });
    }

    // Keep the Settings ComboRow synchronized when changed from Preferences.
    {
        let row_weak = color_row.downgrade();
        adw::StyleManager::default().connect_color_scheme_notify(move |manager| {
            let pref = match manager.color_scheme() {
                adw::ColorScheme::ForceLight => ColorSchemePreference::Light,
                adw::ColorScheme::ForceDark => ColorSchemePreference::Dark,
                _ => ColorSchemePreference::System,
            };
            if let Some(row) = row_weak.upgrade()
                && row.selected() != pref.to_index()
            {
                row.set_selected(pref.to_index());
            }
        });
    }
    appearance_group.add(&color_row);
    appearance_group.add(&renderer_row);

    let prefs_button = gtk4::Button::builder()
        .label("Open Preferences…")
        .valign(gtk4::Align::Center)
        .build();
    let open_prefs = Rc::clone(ctx.open_preferences);
    prefs_button.connect_clicked(move |_| open_prefs());

    let prefs_row = adw::ActionRow::builder()
        .title("Application Preferences")
        .subtitle("Open the searchable Preferences dialog (Ctrl+,)")
        .activatable_widget(&prefs_button)
        .build();
    prefs_row.add_suffix(&prefs_button);
    appearance_group.add(&prefs_row);

    page.add(&appearance_group);

    let paths_group = adw::PreferencesGroup::builder()
        .title("Directories")
        .description("Per-user XDG directories resolved by onlyfox-core.")
        .build();

    for (title, path) in [
        ("Configuration", ctx.config.config_dir.display().to_string()),
        (
            "Application Data",
            ctx.config.data_dir.display().to_string(),
        ),
        (
            "Profile Backups",
            ctx.config.backup_dir.display().to_string(),
        ),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(&path)
            .use_markup(false)
            .subtitle_selectable(true)
            .build();
        paths_group.add(&row);
    }

    page.add(&paths_group);
    page.upcast()
}
