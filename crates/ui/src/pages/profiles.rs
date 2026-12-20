//! Profiles destination: read-only discovered Firefox profiles, storage usage,
//! lock state, and non-exclusive installation associations.

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::empty_row::empty_state_box;
use crate::components::status_badge::{BadgeTone, status_badge};
use crate::pages::PageContext;

/// Build the Profiles page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let snap = ctx.snapshot;

    let group = adw::PreferencesGroup::builder()
        .title("Discovered Profiles")
        .description("Inspected under your normal user permissions without following external symlinks. Destructive mutations remain read-only in this build.")
        .build();

    if snap.profiles.is_empty() {
        let empty = empty_state_box(
            "system-users-symbolic",
            "No Profiles Found",
            "No Firefox profiles were discovered across standard native, Snap, or Flatpak locations.",
        );
        group.add(&empty);
    } else {
        for profile in &snap.profiles {
            let subtitle = format!(
                "{} • {}{}",
                profile.root_label,
                profile.storage_label,
                if profile.storage_partial {
                    " (partial)"
                } else {
                    ""
                }
            );
            let expander = adw::ExpanderRow::builder()
                .title(&profile.name)
                .subtitle(&subtitle)
                .use_markup(false)
                .build();

            if profile.is_default {
                expander.add_suffix(&status_badge("Default", BadgeTone::Accent));
            }
            expander.add_suffix(&status_badge(&profile.lock_label, profile.lock_tone.into()));

            let path_row = adw::ActionRow::builder()
                .title("Path")
                .subtitle(&profile.path)
                .use_markup(false)
                .subtitle_selectable(true)
                .build();
            expander.add_row(&path_row);

            let reg_row = adw::ActionRow::builder()
                .title("Registration")
                .subtitle(if profile.registered_in_ini {
                    "Registered in profiles.ini"
                } else {
                    "Unregistered directory on disk"
                })
                .use_markup(false)
                .build();
            expander.add_row(&reg_row);

            if let Some(ver) = &profile.last_version {
                let ver_row = adw::ActionRow::builder()
                    .title("Last Firefox Version")
                    .subtitle(ver)
                    .use_markup(false)
                    .build();
                expander.add_row(&ver_row);
            }

            if let Some(assoc) = &profile.associations_label {
                let assoc_row = adw::ActionRow::builder()
                    .title("Installation Associations (non-exclusive)")
                    .subtitle(assoc)
                    .use_markup(false)
                    .build();
                expander.add_row(&assoc_row);
            }

            for diag in &profile.diagnostics {
                let row = adw::ActionRow::builder()
                    .title("Diagnostic")
                    .subtitle(diag)
                    .use_markup(false)
                    .build();
                row.add_prefix(&gtk4::Image::from_icon_name("dialog-warning-symbolic"));
                expander.add_row(&row);
            }

            group.add(&expander);
        }
    }

    page.add(&group);
    page.upcast()
}
