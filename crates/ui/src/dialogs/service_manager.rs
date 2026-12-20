//! Floating `adw::Dialog` for inspecting `onlyfox-daemon` installation state
//! and copying exact Install, Start, Stop, and Remove commands.
//!
//! By design (see `docs/security.md`), `onlyfox-desktop` remains strictly
//! unprivileged and never runs `sudo` or arbitrary root commands directly.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::status_badge::{BadgeTone, status_badge};
use crate::dialogs::command_block::command_block;
use crate::model::ServiceStatus;
use crate::snapshot::{AppSnapshot, UserCommand};

/// Present the System Service Management modal over `parent`.
pub(crate) fn present_service_manager_dialog(
    parent: &gtk4::Widget,
    snap: &AppSnapshot,
    notify: &Rc<dyn Fn(&str)>,
    dispatch: &Rc<dyn Fn(UserCommand)>,
) {
    let dialog = adw::Dialog::builder()
        .title("Manage System Service")
        .content_width(640)
        .content_height(600)
        .build();

    let header = adw::HeaderBar::new();
    let refresh_btn = gtk4::Button::builder()
        .label("Refresh Status")
        .valign(gtk4::Align::Center)
        .build();
    {
        let dispatch = Rc::clone(dispatch);
        let dlg_weak = dialog.downgrade();
        refresh_btn.connect_clicked(move |_| {
            if let Some(dlg) = dlg_weak.upgrade() {
                dlg.close();
            }
            dispatch(UserCommand::RefreshAll);
        });
    }
    header.pack_end(&refresh_btn);

    let toolbar = adw::ToolbarView::new();
    toolbar.add_top_bar(&header);

    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vexpand(true)
        .build();

    let content = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(16)
        .margin_top(16)
        .margin_bottom(24)
        .margin_start(20)
        .margin_end(20)
        .build();

    // Live runtime + FHS installation state summary.
    let status_group = adw::PreferencesGroup::builder()
        .title("Service Status")
        .description("OnlyFox's desktop app stays unprivileged by design. Review and run the commands below in a terminal (or install the native .deb package once built).")
        .build();

    let (run_sub, run_tone) = match &snap.service_status {
        ServiceStatus::Connected { version } => {
            (format!("Connected (version {version})"), BadgeTone::Success)
        }
        ServiceStatus::Unavailable { reason } => (reason.clone(), BadgeTone::Warning),
    };
    let run_row = adw::ActionRow::builder()
        .title("org.onlyfox.SystemService1")
        .subtitle(&run_sub)
        .use_markup(false)
        .build();
    run_row.add_suffix(&status_badge(snap.service_status.badge_label(), run_tone));
    status_group.add(&run_row);

    let install = &snap.service_install;
    let (inst_label, inst_tone) = if install.is_fully_installed() {
        ("Installed", BadgeTone::Success)
    } else if install.is_any_installed() {
        ("Partial", BadgeTone::Warning)
    } else {
        ("Not Installed", BadgeTone::Neutral)
    };
    let files_row = adw::ExpanderRow::builder()
        .title("System Service Files")
        .subtitle("FHS installation locations inspected read-only")
        .use_markup(false)
        .build();
    files_row.add_suffix(&status_badge(inst_label, inst_tone));

    for (path, present) in [
        ("/usr/libexec/onlyfox-daemon", install.binary_present),
        (
            "/usr/lib/systemd/system/onlyfox-daemon.service",
            install.systemd_unit_present,
        ),
        (
            "/usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf",
            install.dbus_conf_present,
        ),
        (
            "/usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service",
            install.dbus_service_present,
        ),
        (
            "/usr/share/polkit-1/actions/org.onlyfox.policy",
            install.polkit_policy_present,
        ),
    ] {
        let r = adw::ActionRow::builder()
            .title(path)
            .use_markup(false)
            .subtitle_selectable(true)
            .build();
        r.add_suffix(&status_badge(
            if present { "Present" } else { "Missing" },
            if present {
                BadgeTone::Success
            } else {
                BadgeTone::Neutral
            },
        ));
        files_row.add_row(&r);
    }
    status_group.add(&files_row);
    content.append(&status_group);

    // Copyable lifecycle commands (Install, Start, Stop, Remove).
    content.append(&command_block(
        "Install (from source checkout)",
        "cargo build --release -p onlyfox-daemon\nsudo install -Dm755 target/release/onlyfox-daemon /usr/libexec/onlyfox-daemon\nsudo install -Dm644 data/systemd/onlyfox-daemon.service /usr/lib/systemd/system/onlyfox-daemon.service\nsudo install -Dm644 data/dbus/org.onlyfox.SystemService1.conf /usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf\nsudo install -Dm644 data/dbus/org.onlyfox.SystemService1.service /usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service\nsudo install -Dm644 data/polkit/org.onlyfox.policy /usr/share/polkit-1/actions/org.onlyfox.policy\nsudo systemctl daemon-reload\nsudo systemctl enable --now onlyfox-daemon.service",
        Some("Run from the OnlyFox repository root. Registers D-Bus, Polkit, and the hardened systemd unit."),
        notify,
    ));

    content.append(&command_block(
        "Start",
        "sudo systemctl start onlyfox-daemon.service\nsystemctl status onlyfox-daemon.service",
        Some("Starts the already-installed daemon on the system D-Bus."),
        notify,
    ));

    content.append(&command_block(
        "Stop",
        "sudo systemctl stop onlyfox-daemon.service",
        Some(
            "Stops the running daemon immediately. Read-only inspection in OnlyFox keeps working.",
        ),
        notify,
    ));

    content.append(&command_block(
        "Remove",
        "sudo systemctl disable --now onlyfox-daemon.service\nsudo rm -f /usr/libexec/onlyfox-daemon \\\n  /usr/lib/systemd/system/onlyfox-daemon.service \\\n  /usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf \\\n  /usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service \\\n  /usr/share/polkit-1/actions/org.onlyfox.policy\nsudo systemctl daemon-reload",
        Some("Removes only OnlyFox's daemon artifacts. Your Firefox installs, profiles, and APT configs are untouched."),
        notify,
    ));

    scroll.set_child(Some(&content));
    toolbar.set_content(Some(&scroll));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}
