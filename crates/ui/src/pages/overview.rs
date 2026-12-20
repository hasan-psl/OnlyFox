//! Overview destination: live summary of installations, profiles, repo,
//! diagnostics, daemon status, and quick navigation.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::branding::build_brand_mark_widget;
use crate::components::status_badge::{BadgeTone, status_badge};
use crate::dialogs::service_manager::present_service_manager_dialog;
use crate::model::ServiceStatus;
use crate::navigation::{DESTINATIONS, Destination};
use crate::pages::PageContext;
use crate::snapshot::UserCommand;

/// Build the Overview page from the latest [`crate::snapshot::AppSnapshot`].
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let snap = ctx.snapshot;

    let hero = adw::PreferencesGroup::new();
    let hero_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(10)
        .halign(gtk4::Align::Center)
        .margin_top(16)
        .margin_bottom(12)
        .margin_start(16)
        .margin_end(16)
        .build();

    let mark = build_brand_mark_widget(84);
    let title_label = gtk4::Label::builder()
        .label("OnlyFox Overview")
        .css_classes(["title-1"])
        .justify(gtk4::Justification::Center)
        .build();
    let desc_label = gtk4::Label::builder()
        .label(format!(
            "Last scan: {} — unprivileged desktop administration for Firefox on Linux.",
            snap.last_scan_label
        ))
        .css_classes(["dim-label"])
        .wrap(true)
        .max_width_chars(56)
        .justify(gtk4::Justification::Center)
        .build();

    let refresh_btn = gtk4::Button::builder()
        .label("Scan Now")
        .halign(gtk4::Align::Center)
        .margin_top(6)
        .sensitive(!ctx.busy)
        .css_classes(["pill", "suggested-action"])
        .build();
    {
        let dispatch = Rc::clone(ctx.dispatch);
        refresh_btn.connect_clicked(move |_| dispatch(UserCommand::RefreshAll));
    }

    hero_box.append(&mark);
    hero_box.append(&title_label);
    hero_box.append(&desc_label);
    hero_box.append(&refresh_btn);
    hero.add(&hero_box);
    page.add(&hero);

    let summary_group = adw::PreferencesGroup::builder()
        .title("System Summary")
        .description("Live read-only snapshot across configured Firefox sources.")
        .build();

    let (service_subtitle, service_tone) = match &snap.service_status {
        ServiceStatus::Connected { version } => {
            (format!("Connected (version {version})"), BadgeTone::Success)
        }
        ServiceStatus::Unavailable { reason } => (reason.clone(), BadgeTone::Warning),
    };
    let daemon_row = adw::ActionRow::builder()
        .title("System Service")
        .subtitle(&service_subtitle)
        .use_markup(false)
        .build();
    daemon_row.add_prefix(&gtk4::Image::from_icon_name("security-high-symbolic"));
    let daemon_suffix = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(6)
        .valign(gtk4::Align::Center)
        .build();
    let manage_btn = gtk4::Button::builder()
        .label("Manage…")
        .valign(gtk4::Align::Center)
        .tooltip_text("View install, start, stop, and remove commands for onlyfox-daemon")
        .build();
    {
        let snap_owned = snap.clone();
        let notify = Rc::clone(ctx.notify);
        let dispatch = Rc::clone(ctx.dispatch);
        manage_btn.connect_clicked(move |btn| {
            let parent: gtk4::Widget = btn.clone().upcast();
            present_service_manager_dialog(&parent, &snap_owned, &notify, &dispatch);
        });
    }
    daemon_suffix.append(&manage_btn);
    daemon_suffix.append(&status_badge(
        snap.service_status.badge_label(),
        service_tone,
    ));
    daemon_row.add_suffix(&daemon_suffix);
    summary_group.add(&daemon_row);

    let avail_sources = snap.sources.iter().filter(|s| s.available).count();
    let install_row = adw::ActionRow::builder()
        .title("Firefox Installations")
        .subtitle(format!(
            "{} detected across {}",
            plural(snap.installations.len(), "installation", "installations"),
            plural(avail_sources, "source", "sources")
        ))
        .use_markup(false)
        .activatable(true)
        .build();
    install_row.add_prefix(&gtk4::Image::from_icon_name(
        "application-x-executable-symbolic",
    ));
    install_row.add_suffix(&status_badge(
        &snap.installations.len().to_string(),
        if snap.installations.is_empty() {
            BadgeTone::Neutral
        } else {
            BadgeTone::Accent
        },
    ));
    {
        let nav = Rc::clone(ctx.navigate);
        install_row.connect_activated(move |_| nav(Destination::Installations));
    }
    summary_group.add(&install_row);

    let profile_row = adw::ActionRow::builder()
        .title("Firefox Profiles")
        .subtitle(format!(
            "{} discovered under user permissions",
            plural(snap.profiles.len(), "profile", "profiles")
        ))
        .use_markup(false)
        .activatable(true)
        .build();
    profile_row.add_prefix(&gtk4::Image::from_icon_name("system-users-symbolic"));
    profile_row.add_suffix(&status_badge(
        &snap.profiles.len().to_string(),
        if snap.profiles.is_empty() {
            BadgeTone::Neutral
        } else {
            BadgeTone::Accent
        },
    ));
    {
        let nav = Rc::clone(ctx.navigate);
        profile_row.connect_activated(move |_| nav(Destination::Profiles));
    }
    summary_group.add(&profile_row);

    let repo_label = if snap.repository.repo_configured && snap.repository.signing_key_valid {
        ("Verified", BadgeTone::Success)
    } else if snap.repository.repo_configured {
        ("Needs Attention", BadgeTone::Warning)
    } else {
        ("Not Configured", BadgeTone::Neutral)
    };
    let repo_row = adw::ActionRow::builder()
        .title("Mozilla APT Repository")
        .subtitle(
            snap.repository
                .source_file
                .as_deref()
                .unwrap_or("No enabled Mozilla APT source detected"),
        )
        .use_markup(false)
        .activatable(true)
        .build();
    repo_row.add_prefix(&gtk4::Image::from_icon_name("network-server-symbolic"));
    repo_row.add_suffix(&status_badge(repo_label.0, repo_label.1));
    {
        let nav = Rc::clone(ctx.navigate);
        repo_row.connect_activated(move |_| nav(Destination::Repositories));
    }
    summary_group.add(&repo_row);

    let diag_tone = if snap.error_count > 0 {
        BadgeTone::Error
    } else if snap.warning_count > 0 {
        BadgeTone::Warning
    } else {
        BadgeTone::Success
    };
    let diag_badge = format!("{}E / {}W", snap.error_count, snap.warning_count);
    let diag_row = adw::ActionRow::builder()
        .title("Diagnostics")
        .subtitle(format!(
            "{}, {}, {} total",
            plural(snap.error_count, "error", "errors"),
            plural(snap.warning_count, "warning", "warnings"),
            plural(snap.diagnostics.len(), "finding", "findings")
        ))
        .use_markup(false)
        .activatable(true)
        .build();
    diag_row.add_prefix(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
    diag_row.add_suffix(&status_badge(&diag_badge, diag_tone));
    {
        let nav = Rc::clone(ctx.navigate);
        diag_row.connect_activated(move |_| nav(Destination::Diagnostics));
    }
    summary_group.add(&diag_row);

    page.add(&summary_group);

    if !snap.subsystem_errors.is_empty() {
        let err_group = adw::PreferencesGroup::builder()
            .title("Partial Scan Notices")
            .description("Some optional subsystems reported errors during discovery.")
            .build();
        for msg in &snap.subsystem_errors {
            let row = adw::ActionRow::builder()
                .title(msg)
                .use_markup(false)
                .build();
            row.add_prefix(&gtk4::Image::from_icon_name("dialog-warning-symbolic"));
            err_group.add(&row);
        }
        page.add(&err_group);
    }

    let nav_group = adw::PreferencesGroup::builder()
        .title("Sections")
        .description("Jump directly to an administration area.")
        .build();
    for spec in DESTINATIONS.iter().filter(|spec| {
        !matches!(
            spec.id,
            Destination::Overview | Destination::Settings | Destination::About
        )
    }) {
        let row = adw::ActionRow::builder()
            .title(spec.title)
            .subtitle(spec.description)
            .use_markup(false)
            .activatable(true)
            .build();
        row.add_prefix(&gtk4::Image::from_icon_name(spec.icon_name));
        row.add_suffix(&gtk4::Image::from_icon_name("go-next-symbolic"));
        let navigate = Rc::clone(ctx.navigate);
        let target = spec.id;
        row.connect_activated(move |_| navigate(target));
        nav_group.add(&row);
    }
    page.add(&nav_group);
    page.upcast()
}

fn plural(count: usize, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}
