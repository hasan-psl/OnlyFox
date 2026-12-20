//! Installations destination: detected Firefox installations, source
//! availability, and daemon-gated APT package actions.

use std::rc::Rc;
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::empty_row::empty_state_box;
use crate::components::status_badge::{BadgeTone, status_badge};
use crate::pages::PageContext;
use crate::snapshot::{FirefoxChannelChoice, UpdateCheckState, UserCommand, format_relative_time};

/// Build the Installations page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let snap = ctx.snapshot;
    let daemon_online = snap.service_status.is_connected();

    let sources_group = adw::PreferencesGroup::builder()
        .title("Package Sources")
        .description("Availability across APT, Snap, Flatpak, and AppImage.")
        .build();

    if snap.sources.is_empty() {
        let row = adw::ActionRow::builder()
            .title("Scanning not completed yet")
            .subtitle("Press Refresh to inspect available Firefox sources.")
            .use_markup(false)
            .build();
        sources_group.add(&row);
    } else {
        for src in &snap.sources {
            let row = adw::ActionRow::builder()
                .title(&src.source_label)
                .subtitle(if src.available {
                    format!("{} installation(s) found", src.count)
                } else {
                    "Source tool or directory unavailable".to_owned()
                })
                .use_markup(false)
                .build();
            let badges = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();
            let (avail_badge, avail_tone) = if src.available {
                ("Available", BadgeTone::Success)
            } else {
                ("Unavailable", BadgeTone::Neutral)
            };
            badges.append(&status_badge(avail_badge, avail_tone));
            if src.count > 0 {
                badges.append(&status_badge("Active", BadgeTone::Success));
            }
            row.add_suffix(&badges);
            sources_group.add(&row);
        }
    }
    page.add(&sources_group);

    let installs_group = adw::PreferencesGroup::builder()
        .title("Detected Installations")
        .description("Channel and package source are tracked separately. Competing installs are never removed automatically.")
        .build();

    if snap.installations.is_empty() {
        let empty = empty_state_box(
            "application-x-executable-symbolic",
            "No Installations Found",
            "No Firefox installations were reported by the scanned sources.",
        );
        installs_group.add(&empty);
    } else {
        for inst in &snap.installations {
            let subtitle = format!(
                "{} • {} • Version {}",
                inst.channel_label, inst.source_label, inst.version
            );
            let expander = adw::ExpanderRow::builder()
                .title(&inst.title)
                .subtitle(&subtitle)
                .use_markup(false)
                .build();
            let suffix_badges = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();
            if inst.update_status.is_update_available() {
                suffix_badges.append(&status_badge("Update Available", BadgeTone::Warning));
            }
            if !inst.running_pids.is_empty() {
                suffix_badges.append(&status_badge("Running", BadgeTone::Accent));
            }
            suffix_badges.append(&status_badge(&inst.health_label, inst.health_tone.into()));
            if inst.is_default_command {
                suffix_badges.append(&status_badge("Default", BadgeTone::Accent));
            }
            expander.add_suffix(&suffix_badges);

            let details: [(&str, String); 6] = [
                ("Installation ID", inst.id.clone()),
                (
                    "Package ID",
                    inst.package_id.clone().unwrap_or_else(|| "n/a".to_owned()),
                ),
                (
                    "Architecture",
                    inst.architecture
                        .clone()
                        .unwrap_or_else(|| "unknown".to_owned()),
                ),
                ("Ownership", inst.ownership_label.clone()),
                ("Update Mechanism", inst.update_mechanism_label.clone()),
                ("Confidence", inst.confidence_label.clone()),
            ];
            for (k, v) in details {
                let row = adw::ActionRow::builder()
                    .title(k)
                    .subtitle(&v)
                    .use_markup(false)
                    .subtitle_selectable(true)
                    .build();
                expander.add_row(&row);
            }

            if let Some(exec) = &inst.executable_path {
                let row = adw::ActionRow::builder()
                    .title("Executable")
                    .subtitle(exec)
                    .use_markup(false)
                    .subtitle_selectable(true)
                    .build();
                expander.add_row(&row);
            }
            if let Some(loc) = &inst.install_location {
                let row = adw::ActionRow::builder()
                    .title("Location")
                    .subtitle(loc)
                    .use_markup(false)
                    .subtitle_selectable(true)
                    .build();
                expander.add_row(&row);
            }
            for diag in &inst.diagnostics {
                let row = adw::ActionRow::builder()
                    .title("Diagnostic")
                    .subtitle(diag)
                    .use_markup(false)
                    .build();
                row.add_prefix(&gtk4::Image::from_icon_name("dialog-warning-symbolic"));
                expander.add_row(&row);
            }

            let now_epoch = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let (upd_title, upd_subtitle, upd_badge, upd_tone) = match &inst.update_status {
                UpdateCheckState::NotChecked => (
                    "Update Status".to_owned(),
                    format!("Installed version: {} • Not checked yet", inst.version),
                    "Not Checked",
                    BadgeTone::Neutral,
                ),
                UpdateCheckState::UpToDate {
                    installed_version,
                    latest_version,
                    checked_at_epoch,
                    note,
                } => {
                    let ago = format_relative_time(*checked_at_epoch, now_epoch);
                    let extra = note
                        .as_deref()
                        .map(|n| format!(" • {n}"))
                        .unwrap_or_default();
                    (
                        "Up to date".to_owned(),
                        format!(
                            "Latest version: {latest_version} • Installed version: {installed_version} • Last checked: {ago}{extra}"
                        ),
                        "Up to Date",
                        BadgeTone::Success,
                    )
                }
                UpdateCheckState::UpdateAvailable {
                    installed_version,
                    latest_version,
                    checked_at_epoch,
                    note,
                } => {
                    let ago = format_relative_time(*checked_at_epoch, now_epoch);
                    let extra = note
                        .as_deref()
                        .map(|n| format!(" • {n}"))
                        .unwrap_or_default();
                    (
                        "Update available".to_owned(),
                        format!(
                            "Latest version: {latest_version} • Installed version: {installed_version} (Outdated) • Last checked: {ago}{extra}"
                        ),
                        "Outdated",
                        BadgeTone::Warning,
                    )
                }
                UpdateCheckState::Unavailable {
                    reason,
                    checked_at_epoch,
                } => {
                    let ago = format_relative_time(*checked_at_epoch, now_epoch);
                    (
                        "Update check unavailable".to_owned(),
                        format!("{reason} • Last checked: {ago}"),
                        "Unavailable",
                        BadgeTone::Warning,
                    )
                }
            };
            let update_row = adw::ActionRow::builder()
                .title(&upd_title)
                .subtitle(&upd_subtitle)
                .use_markup(false)
                .subtitle_selectable(true)
                .build();
            update_row.add_suffix(&status_badge(upd_badge, upd_tone));
            expander.add_row(&update_row);

            let is_running = !inst.running_pids.is_empty();
            let update_available = inst.update_status.is_update_available();
            let actions_subtitle = if is_running {
                format!(
                    "{} running process(es) detected for this installation",
                    inst.running_pids.len()
                )
            } else if inst.apt_channel.is_some() && !daemon_online {
                "System service offline — start onlyfox-daemon for APT Update/Remove".to_owned()
            } else {
                "No running instance detected".to_owned()
            };

            let actions_box = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Vertical)
                .spacing(8)
                .margin_top(10)
                .margin_bottom(10)
                .margin_start(14)
                .margin_end(14)
                .build();
            let actions_title = gtk4::Label::builder().label("Actions").xalign(0.0).build();
            let actions_desc = gtk4::Label::builder()
                .label(&actions_subtitle)
                .xalign(0.0)
                .wrap(true)
                .css_classes(["dim-label", "caption"])
                .build();
            actions_box.append(&actions_title);
            actions_box.append(&actions_desc);

            let btn_row = gtk4::FlowBox::builder()
                .selection_mode(gtk4::SelectionMode::None)
                .column_spacing(6)
                .row_spacing(6)
                .max_children_per_line(4)
                .homogeneous(false)
                .halign(gtk4::Align::Start)
                .build();

            let check_btn = gtk4::Button::builder()
                .label("Check for Update")
                .sensitive(!ctx.busy)
                .tooltip_text(format!(
                    "Check for updates using the {} source",
                    inst.source_label
                ))
                .build();
            {
                let dispatch = Rc::clone(ctx.dispatch);
                let id = inst.id.clone();
                check_btn.connect_clicked(move |_| {
                    dispatch(UserCommand::CheckInstallationUpdate {
                        installation_id: id.clone(),
                    });
                });
            }
            btn_row.insert(&check_btn, -1);

            if let Some(channel) = inst.apt_channel {
                let can_update = update_available && daemon_online && !ctx.busy;
                let update_tooltip = if !daemon_online {
                    "System service offline"
                } else if !update_available {
                    "No update available — run Check for Update first"
                } else {
                    "Update this Firefox APT package via onlyfox-daemon"
                };
                let update_btn = gtk4::Button::builder()
                    .label("Update")
                    .sensitive(can_update)
                    .tooltip_text(update_tooltip)
                    .build();
                if can_update {
                    update_btn.add_css_class("suggested-action");
                }
                {
                    let dispatch = Rc::clone(ctx.dispatch);
                    update_btn.connect_clicked(move |_| {
                        dispatch(UserCommand::UpdateFirefoxApt { channel });
                    });
                }
                btn_row.insert(&update_btn, -1);
            }

            let force_stop_btn = gtk4::Button::builder()
                .label("Force Stop")
                .sensitive(is_running && !ctx.busy)
                .tooltip_text(if is_running {
                    "Close all running processes belonging to this Firefox installation"
                } else {
                    "No running instance of this installation"
                })
                .build();
            if is_running {
                force_stop_btn.add_css_class("destructive-action");
            }
            {
                let dispatch = Rc::clone(ctx.dispatch);
                let id = inst.id.clone();
                force_stop_btn.connect_clicked(move |_| {
                    dispatch(UserCommand::ForceStopInstallation {
                        installation_id: id.clone(),
                    });
                });
            }
            btn_row.insert(&force_stop_btn, -1);

            if let Some(channel) = inst.apt_channel {
                let remove_btn = gtk4::Button::builder()
                    .label("Remove")
                    .sensitive(daemon_online && !ctx.busy)
                    .css_classes(["destructive-action"])
                    .tooltip_text(if daemon_online {
                        "Remove this Firefox APT package via onlyfox-daemon"
                    } else {
                        "System service offline"
                    })
                    .build();
                {
                    let dispatch = Rc::clone(ctx.dispatch);
                    remove_btn.connect_clicked(move |_| {
                        dispatch(UserCommand::RemoveFirefoxApt { channel });
                    });
                }
                btn_row.insert(&remove_btn, -1);
            }

            actions_box.append(&btn_row);
            let actions_row = gtk4::ListBoxRow::builder()
                .activatable(false)
                .selectable(false)
                .child(&actions_box)
                .build();
            expander.add_row(&actions_row);

            installs_group.add(&expander);
        }
    }
    page.add(&installs_group);

    let apt_install_group = adw::PreferencesGroup::builder()
        .title("Install via Mozilla APT")
        .description(if daemon_online {
            "Allow-listed Firefox channels routed through onlyfox-daemon."
        } else {
            "Disabled while onlyfox-daemon is disconnected."
        })
        .build();

    let channels = [
        (FirefoxChannelChoice::Stable, "firefox"),
        (FirefoxChannelChoice::Esr, "firefox-esr"),
        (FirefoxChannelChoice::Beta, "firefox-beta"),
        (FirefoxChannelChoice::Nightly, "firefox-nightly"),
    ];
    for (channel, pkg) in channels {
        let row = adw::ActionRow::builder()
            .title(format!("Firefox {}", channel.label()))
            .subtitle(format!("APT package: {pkg}"))
            .use_markup(false)
            .build();
        let install_btn = gtk4::Button::builder()
            .label("Install")
            .valign(gtk4::Align::Center)
            .sensitive(daemon_online && !ctx.busy && snap.repository.repo_configured)
            .build();
        {
            let dispatch = Rc::clone(ctx.dispatch);
            install_btn.connect_clicked(move |_| {
                dispatch(UserCommand::InstallFirefoxApt { channel });
            });
        }
        row.add_suffix(&install_btn);
        apt_install_group.add(&row);
    }
    page.add(&apt_install_group);

    page.upcast()
}
