//! Policies destination: independent source-policy cards per package manager.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::status_badge::status_badge;
use crate::pages::PageContext;
use crate::snapshot::{AptPreferenceChoice, UserCommand};

/// Build the Policies page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let snap = ctx.snapshot;
    let daemon_online = snap.service_status.is_connected();

    if snap.policies.is_empty() {
        let group = adw::PreferencesGroup::builder()
            .title("Source Policies")
            .description("Press Refresh to inspect supported policy capabilities.")
            .build();
        page.add(&group);
        return page.upcast();
    }

    for card in &snap.policies {
        let group = adw::PreferencesGroup::builder()
            .title(&card.source_label)
            .description(&card.scope_note)
            .build();

        let cap_row = adw::ActionRow::builder()
            .title("Policy Support")
            .subtitle(&card.scope_note)
            .use_markup(false)
            .build();
        cap_row.add_suffix(&status_badge(&card.support_label, card.support_tone.into()));
        group.add(&cap_row);

        if card.is_apt_editable {
            let model = gtk4::StringList::new(&[
                AptPreferenceChoice::PreferMozillaApt.label(),
                AptPreferenceChoice::PreferDistroDefault.label(),
                AptPreferenceChoice::NoPreference.label(),
            ]);
            let combo = adw::ComboRow::builder()
                .title("OnlyFox APT Preference")
                .subtitle("Applies only to APT Firefox packages via /etc/apt/preferences.d/onlyfox-mozilla")
                .model(&model)
                .sensitive(daemon_online && !ctx.busy)
                .build();
            let apply_btn = gtk4::Button::builder()
                .label("Apply")
                .valign(gtk4::Align::Center)
                .sensitive(daemon_online && !ctx.busy)
                .build();
            {
                let dispatch = Rc::clone(ctx.dispatch);
                let combo_ref = combo.clone();
                apply_btn.connect_clicked(move |_| {
                    let preference = AptPreferenceChoice::from_index(combo_ref.selected());
                    dispatch(UserCommand::ApplyAptPreference { preference });
                });
            }
            combo.add_suffix(&apply_btn);
            group.add(&combo);
        }

        for rule in &card.rules {
            let row = adw::ActionRow::builder()
                .title("Rule")
                .subtitle(rule)
                .use_markup(false)
                .subtitle_selectable(true)
                .build();
            group.add(&row);
        }

        for conflict in &card.conflicts {
            let row = adw::ActionRow::builder()
                .title("Conflict")
                .subtitle(conflict)
                .use_markup(false)
                .build();
            row.add_prefix(&gtk4::Image::from_icon_name("dialog-warning-symbolic"));
            group.add(&row);
        }

        page.add(&group);
    }

    page.upcast()
}
