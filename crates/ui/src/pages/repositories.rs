//! Repositories destination: Mozilla APT source discovery, trusted signing-key
//! fingerprint verification, conflict reporting, and daemon-gated controls.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::status_badge::{BadgeTone, status_badge};
use crate::pages::PageContext;
use crate::snapshot::UserCommand;

/// Build the Repositories page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let repo = &ctx.snapshot.repository;
    let daemon_online = ctx.snapshot.service_status.is_connected();

    let status_group = adw::PreferencesGroup::builder()
        .title("Mozilla APT Repository Status")
        .description("Official https://packages.mozilla.org/apt source verification. Existing external configs are never silently overwritten.")
        .build();

    let cfg_row = adw::ActionRow::builder()
        .title("Repository Configuration")
        .subtitle(
            repo.source_file
                .as_deref()
                .unwrap_or("No enabled Mozilla APT source detected"),
        )
        .use_markup(false)
        .build();
    cfg_row.add_suffix(&status_badge(
        if repo.repo_configured {
            "Configured"
        } else {
            "Absent"
        },
        if repo.repo_configured {
            BadgeTone::Success
        } else {
            BadgeTone::Neutral
        },
    ));
    status_group.add(&cfg_row);

    let key_subtitle = if !repo.key_fingerprints.is_empty() {
        format!(
            "{} (fingerprint: {})",
            repo.signing_key_path
                .as_deref()
                .unwrap_or("/etc/apt/keyrings/packages.mozilla.org.asc"),
            repo.key_fingerprints.join(", ")
        )
    } else {
        repo.signing_key_path
            .clone()
            .unwrap_or_else(|| "Signing key missing or unverified".to_owned())
    };
    let key_row = adw::ActionRow::builder()
        .title("Signing Key Verification")
        .subtitle(&key_subtitle)
        .use_markup(false)
        .subtitle_selectable(true)
        .build();
    key_row.add_suffix(&status_badge(
        if repo.signing_key_valid {
            "Trusted"
        } else {
            "Unverified"
        },
        if repo.signing_key_valid {
            BadgeTone::Success
        } else {
            BadgeTone::Warning
        },
    ));
    status_group.add(&key_row);

    let avail_row = adw::ActionRow::builder()
        .title("Remote Availability")
        .subtitle("HTTPS check against packages.mozilla.org/apt/dists/mozilla/Release")
        .use_markup(false)
        .build();
    let check_btn = gtk4::Button::builder()
        .label("Check")
        .valign(gtk4::Align::Center)
        .sensitive(!ctx.busy)
        .build();
    {
        let dispatch = Rc::clone(ctx.dispatch);
        check_btn.connect_clicked(move |_| dispatch(UserCommand::CheckRepoAvailability));
    }
    avail_row.add_suffix(&status_badge(
        &repo.availability_label,
        repo.availability_tone.into(),
    ));
    avail_row.add_suffix(&check_btn);
    status_group.add(&avail_row);

    let actions_row = adw::ActionRow::builder()
        .title("Manage OnlyFox Repository File")
        .subtitle(if !daemon_online {
            "System service offline — privileged repository actions disabled"
        } else if repo.has_external_mozilla_repo {
            "External Mozilla APT config exists; remove/review it manually before adding OnlyFox's managed file"
        } else {
            "Writes only /etc/apt/sources.list.d/onlyfox-mozilla.sources via Polkit"
        })
        .use_markup(false)
        .build();
    let btn_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk4::Align::Center)
        .build();
    let add_btn = gtk4::Button::builder()
        .label("Add Managed")
        .sensitive(daemon_online && !ctx.busy && !repo.has_external_mozilla_repo)
        .build();
    {
        let dispatch = Rc::clone(ctx.dispatch);
        let arch = repo.host_arch.clone();
        add_btn.connect_clicked(move |_| {
            dispatch(UserCommand::AddMozillaRepository { arch: arch.clone() });
        });
    }
    let rm_btn = gtk4::Button::builder()
        .label("Remove Managed")
        .sensitive(daemon_online && !ctx.busy && repo.has_onlyfox_managed_repo)
        .css_classes(["destructive-action"])
        .build();
    {
        let dispatch = Rc::clone(ctx.dispatch);
        rm_btn.connect_clicked(move |_| dispatch(UserCommand::RemoveMozillaRepository));
    }
    btn_box.append(&add_btn);
    btn_box.append(&rm_btn);
    actions_row.add_suffix(&btn_box);
    status_group.add(&actions_row);

    page.add(&status_group);

    if !repo.discovered_sources.is_empty() {
        let src_group = adw::PreferencesGroup::builder()
            .title("Discovered Source Files")
            .build();
        for src in &repo.discovered_sources {
            let row = adw::ActionRow::builder()
                .title(src.display_label())
                .subtitle(format!(
                    "{} • {}{}",
                    src.format_label,
                    if src.enabled { "enabled" } else { "disabled" },
                    src.signed_by
                        .as_deref()
                        .map(|s| format!(" • Signed-By: {s}"))
                        .unwrap_or_default()
                ))
                .use_markup(false)
                .subtitle_selectable(true)
                .build();
            row.add_suffix(&status_badge(
                if src.managed_by_onlyfox {
                    "OnlyFox"
                } else {
                    "External"
                },
                if src.managed_by_onlyfox {
                    BadgeTone::Accent
                } else {
                    BadgeTone::Neutral
                },
            ));
            src_group.add(&row);
        }
        page.add(&src_group);
    }

    if !repo.conflicts.is_empty() || !repo.notes.is_empty() {
        let diag_group = adw::PreferencesGroup::builder()
            .title("Conflicts and Verification Notes")
            .build();
        for conflict in &repo.conflicts {
            let row = adw::ActionRow::builder()
                .title(conflict)
                .use_markup(false)
                .build();
            row.add_prefix(&gtk4::Image::from_icon_name("dialog-warning-symbolic"));
            diag_group.add(&row);
        }
        for note in &repo.notes {
            let row = adw::ActionRow::builder()
                .title(note)
                .use_markup(false)
                .build();
            row.add_prefix(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
            diag_group.add(&row);
        }
        page.add(&diag_group);
    }

    page.upcast()
}

trait RepoRowLabel {
    fn display_label(&self) -> String;
}

impl RepoRowLabel for crate::snapshot::RepoSourceEntryRow {
    fn display_label(&self) -> String {
        self.path.clone()
    }
}
