//! Application `adw::PreferencesDialog`.

use std::rc::Rc;

use libadwaita as adw;
use libadwaita::prelude::*;
use onlyfox_theme_engine::ColorSchemePreference;

use crate::components::status_badge::{BadgeTone, status_badge};
use crate::model::{ServiceStatus, UiConfig};
use crate::theme_adapter::ThemeController;

/// Present the native `adw::PreferencesDialog` centered on `parent`.
pub(crate) fn present_preferences_dialog(
    parent: &adw::ApplicationWindow,
    config: &UiConfig,
    theme_controller: &Rc<ThemeController>,
) {
    let dialog = adw::PreferencesDialog::builder()
        .title("Preferences")
        .search_enabled(true)
        .build();

    let general_page = adw::PreferencesPage::builder()
        .title("General")
        .icon_name("preferences-system-symbolic")
        .build();

    let appearance_group = adw::PreferencesGroup::builder()
        .title("Appearance")
        .description("Theme and color-scheme selections persist to your XDG config directory.")
        .build();

    let themes = theme_controller.themes();
    let active_id = theme_controller.active_theme_id();
    let theme_names: Vec<&str> = themes.iter().map(|t| t.name.as_str()).collect();
    let theme_ids: Vec<String> = themes.iter().map(|t| t.id.clone()).collect();
    let selected_theme_idx = active_id
        .as_deref()
        .and_then(|id| theme_ids.iter().position(|candidate| candidate == id))
        .unwrap_or(0) as u32;

    let theme_model = gtk4::StringList::new(&theme_names);
    let theme_row = adw::ComboRow::builder()
        .title("Theme")
        .subtitle("Select an installed declarative OnlyFox theme")
        .model(&theme_model)
        .selected(selected_theme_idx)
        .sensitive(!themes.is_empty())
        .build();

    {
        let ctrl = Rc::clone(theme_controller);
        let ids = theme_ids;
        theme_row.connect_selected_notify(move |row| {
            let idx = row.selected() as usize;
            if let Some(id) = ids.get(idx)
                && ctrl.active_theme_id().as_deref() != Some(id.as_str())
            {
                let pref = ctrl.color_scheme_preference();
                let _ = ctrl.select(id, pref);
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
        .subtitle("Follow desktop theme or override light and dark mode")
        .model(&scheme_model)
        .selected(theme_controller.color_scheme_preference().to_index())
        .build();

    {
        let ctrl = Rc::clone(theme_controller);
        color_row.connect_selected_notify(move |row| {
            let pref = ColorSchemePreference::from_index(row.selected());
            if ctrl.color_scheme_preference() != pref {
                let id = ctrl
                    .active_theme_id()
                    .unwrap_or_else(|| ctrl.fallback_theme_id());
                let _ = ctrl.select(&id, pref);
            }
        });
    }
    appearance_group.add(&color_row);

    if let Some(summary) = theme_controller.summary() {
        let subtitle = summary
            .degraded_summary
            .as_deref()
            .unwrap_or("All requested effects supported natively.");
        let row = adw::ActionRow::builder()
            .title("Renderer Capabilities")
            .subtitle(subtitle)
            .use_markup(false)
            .build();
        let tone = if summary.fallback_used || summary.degraded_summary.is_some() {
            BadgeTone::Warning
        } else {
            BadgeTone::Success
        };
        row.add_suffix(&status_badge(summary.backend_id, tone));
        appearance_group.add(&row);
    }

    general_page.add(&appearance_group);

    let paths_group = adw::PreferencesGroup::builder()
        .title("Application Directories")
        .description("XDG paths resolved by onlyfox-core for the unprivileged desktop app.")
        .build();

    for (title, path) in [
        ("Configuration", config.config_dir.display().to_string()),
        ("Application Data", config.data_dir.display().to_string()),
        ("Profile Backups", config.backup_dir.display().to_string()),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(&path)
            .use_markup(false)
            .subtitle_selectable(true)
            .build();
        paths_group.add(&row);
    }
    general_page.add(&paths_group);

    let service_group = adw::PreferencesGroup::builder()
        .title("System Service")
        .description("Privileged operations run in a separate Polkit-gated daemon.")
        .build();

    let (subtitle, tone) = match &config.service_status {
        ServiceStatus::Connected { version } => {
            (format!("Connected (version {version})"), BadgeTone::Success)
        }
        ServiceStatus::Unavailable { reason } => (reason.clone(), BadgeTone::Warning),
    };
    let status_row = adw::ActionRow::builder()
        .title("OnlyFox System Service")
        .subtitle(&subtitle)
        .use_markup(false)
        .build();
    status_row.add_suffix(&status_badge(config.service_status.badge_label(), tone));
    service_group.add(&status_row);
    general_page.add(&service_group);

    dialog.add(&general_page);
    dialog.present(Some(parent));
}
