//! About destination: official OnlyFox branding lockup, typography, author
//! profile card (with cached async GitHub avatar), repository links, and
//! runtime diagnostics.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::branding::{attach_author_avatar, build_brand_lockup_widget};
use crate::components::status_badge::{BadgeTone, status_badge};
use crate::model::{ServiceStatus, app_meta};
use crate::pages::PageContext;
use crate::toolkit_versions;

/// Build the dedicated About page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();

    // Brand hero: official horizontal lockup (symbol + outlined wordmark) with generous spacing.
    let hero_group = adw::PreferencesGroup::new();
    let hero_box = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(12)
        .halign(gtk4::Align::Center)
        .margin_top(20)
        .margin_bottom(16)
        .margin_start(16)
        .margin_end(16)
        .build();

    let lockup = build_brand_lockup_widget(72);
    hero_box.append(&lockup);

    let meta_line = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk4::Align::Center)
        .build();
    meta_line.append(&status_badge(
        &format!("v{}", ctx.config.version),
        BadgeTone::Accent,
    ));
    meta_line.append(&status_badge(app_meta::LICENSE_LABEL, BadgeTone::Neutral));
    hero_box.append(&meta_line);

    let tagline = gtk4::Label::builder()
        .label(app_meta::DESCRIPTION)
        .wrap(true)
        .max_width_chars(52)
        .justify(gtk4::Justification::Center)
        .css_classes(["dim-label"])
        .build();
    hero_box.append(&tagline);

    hero_group.add(&hero_box);
    page.add(&hero_group);

    // Author card with circular avatar (async GitHub photo with "HI" initials fallback).
    let author_group = adw::PreferencesGroup::builder().title("Author").build();

    let author_card = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(16)
        .margin_top(14)
        .margin_bottom(14)
        .margin_start(16)
        .margin_end(16)
        .build();

    let avatar = adw::Avatar::builder()
        .size(64)
        .text(app_meta::AUTHOR_NAME)
        .show_initials(true)
        .valign(gtk4::Align::Center)
        .build();
    attach_author_avatar(&avatar, &ctx.config.cache_dir);
    author_card.append(&avatar);

    let author_text = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(3)
        .valign(gtk4::Align::Center)
        .hexpand(true)
        .build();
    let author_name = gtk4::Label::builder()
        .label(app_meta::AUTHOR_NAME)
        .xalign(0.0)
        .css_classes(["title-2"])
        .build();
    let author_role = gtk4::Label::builder()
        .label(format!(
            "Creator & Maintainer • {}",
            app_meta::AUTHOR_GITHUB_HANDLE
        ))
        .xalign(0.0)
        .css_classes(["dim-label"])
        .build();
    author_text.append(&author_name);
    author_text.append(&author_role);
    author_card.append(&author_text);

    let author_row = gtk4::ListBoxRow::builder()
        .activatable(false)
        .selectable(false)
        .child(&author_card)
        .build();
    author_group.add(&author_row);

    author_group.add(&link_row(
        "Author GitHub",
        app_meta::AUTHOR_GITHUB_URL,
        "system-users-symbolic",
        app_meta::AUTHOR_GITHUB_URL,
    ));
    author_group.add(&link_row(
        "Author Email",
        app_meta::AUTHOR_EMAIL,
        "mail-unread-symbolic",
        &format!("mailto:{}", app_meta::AUTHOR_EMAIL),
    ));
    page.add(&author_group);

    // Project links & license.
    let project_group = adw::PreferencesGroup::builder()
        .title("Project and Source")
        .build();

    project_group.add(&link_row(
        "GitHub Repository",
        app_meta::REPO_URL,
        "folder-remote-symbolic",
        app_meta::REPO_URL,
    ));
    project_group.add(&link_row(
        "Report an Issue",
        app_meta::ISSUES_URL,
        "dialog-warning-symbolic",
        app_meta::ISSUES_URL,
    ));

    let dialog_btn = gtk4::Button::builder()
        .label("Open Dialog…")
        .valign(gtk4::Align::Center)
        .build();
    {
        let open_about = Rc::clone(ctx.open_about);
        dialog_btn.connect_clicked(move |_| open_about());
    }
    let dialog_row = adw::ActionRow::builder()
        .title("System About Dialog")
        .subtitle("Open the native About dialog with copyable troubleshooting info (F1)")
        .use_markup(false)
        .activatable_widget(&dialog_btn)
        .build();
    dialog_row.add_suffix(&dialog_btn);
    project_group.add(&dialog_row);

    page.add(&project_group);

    // Runtime & identity metadata.
    let versions = toolkit_versions();
    let adw_text = match versions.libadwaita {
        Some((maj, min, mic)) => format!("{maj}.{min}.{mic}"),
        None => "uninitialized".to_owned(),
    };
    let service_text = match &ctx.snapshot.service_status {
        ServiceStatus::Connected { version } => format!("Connected (v{version})"),
        ServiceStatus::Unavailable { reason } => format!("Offline ({reason})"),
    };

    let info_group = adw::PreferencesGroup::builder()
        .title("Application Details")
        .description(app_meta::COPYRIGHT)
        .build();
    for (title, val) in [
        ("Application ID", ctx.config.app_id.to_owned()),
        (
            "GTK / libadwaita",
            format!(
                "GTK {}.{}.{} • libadwaita {adw_text}",
                versions.gtk.0, versions.gtk.1, versions.gtk.2
            ),
        ),
        ("System Service", service_text),
    ] {
        let row = adw::ActionRow::builder()
            .title(title)
            .subtitle(&val)
            .use_markup(false)
            .subtitle_selectable(true)
            .build();
        info_group.add(&row);
    }
    page.add(&info_group);

    page.upcast()
}

fn link_row(title: &str, subtitle: &str, icon_name: &str, uri: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        .subtitle(subtitle)
        .use_markup(false)
        .activatable(true)
        .build();
    row.add_prefix(&gtk4::Image::from_icon_name(icon_name));
    row.add_suffix(&gtk4::Image::from_icon_name("adw-external-link-symbolic"));

    let target = uri.to_owned();
    row.connect_activated(move |_| {
        if let Err(err) = gtk4::gio::AppInfo::launch_default_for_uri(
            &target,
            Option::<&gtk4::gio::AppLaunchContext>::None,
        ) {
            tracing::warn!(uri = %target, error = %err, "failed to open external URI");
        }
    });
    row
}
