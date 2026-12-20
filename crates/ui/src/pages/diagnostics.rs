//! Diagnostics destination: installation, repository, signing-key, policy,
//! profile, and service findings sorted by severity.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::empty_row::empty_state_box;
use crate::components::status_badge::status_badge;
use crate::dialogs::fix_guide::present_fix_guide_dialog;
use crate::dialogs::service_manager::present_service_manager_dialog;
use crate::pages::PageContext;
use crate::remediation::{QuickActionKind, plan_for};
use crate::snapshot::UserCommand;

/// Build the Diagnostics page.
pub(crate) fn build(ctx: &PageContext<'_>) -> gtk4::Widget {
    let page = adw::PreferencesPage::new();
    let snap = ctx.snapshot;

    let header_group = adw::PreferencesGroup::builder()
        .title("Health and Diagnostics")
        .description(format!(
            "{} error(s), {} warning(s), {} finding(s) total.",
            snap.error_count,
            snap.warning_count,
            snap.diagnostics.len()
        ))
        .build();

    let rerun_btn = gtk4::Button::builder()
        .label("Re-run Checks")
        .valign(gtk4::Align::Center)
        .sensitive(!ctx.busy)
        .build();
    {
        let dispatch = Rc::clone(ctx.dispatch);
        rerun_btn.connect_clicked(move |_| dispatch(UserCommand::RefreshAll));
    }
    let action_row = adw::ActionRow::builder()
        .title("Refresh Diagnostics")
        .subtitle(&snap.last_scan_label)
        .use_markup(false)
        .build();
    action_row.add_suffix(&rerun_btn);
    header_group.add(&action_row);
    page.add(&header_group);

    let list_group = adw::PreferencesGroup::builder().title("Findings").build();

    if snap.diagnostics.is_empty() {
        let empty = empty_state_box(
            "object-select-symbolic",
            "No Findings Yet",
            "Run a scan to inspect installations, repositories, signing keys, policies, and profiles.",
        );
        list_group.add(&empty);
    } else {
        for item in &snap.diagnostics {
            let plan = plan_for(item, snap);
            let expander = adw::ExpanderRow::builder()
                .title(&item.title)
                .subtitle(format!("{} • {}", item.category_label, item.code))
                .use_markup(false)
                .build();

            let suffix_box = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();
            if !plan.commands.is_empty() {
                let guide_btn = gtk4::Button::builder()
                    .label("Fix Guide")
                    .valign(gtk4::Align::Center)
                    .css_classes(["flat"])
                    .tooltip_text("Open step-by-step fix guide and copyable commands")
                    .build();
                let item_owned = item.clone();
                let plan_owned = plan.clone();
                let notify = Rc::clone(ctx.notify);
                let snap_owned = snap.clone();
                let navigate = Rc::clone(ctx.navigate);
                let dispatch = Rc::clone(ctx.dispatch);
                guide_btn.connect_clicked(move |btn| {
                    let parent: gtk4::Widget = btn.clone().upcast();
                    let qa_handler = build_quick_action_handler(
                        &plan_owned,
                        &parent,
                        &snap_owned,
                        &notify,
                        &navigate,
                        &dispatch,
                    );
                    present_fix_guide_dialog(
                        &parent,
                        &item_owned,
                        &plan_owned,
                        &notify,
                        qa_handler,
                    );
                });
                suffix_box.append(&guide_btn);
            }
            suffix_box.append(&status_badge(
                &item.severity_label,
                item.severity_tone.into(),
            ));
            expander.add_suffix(&suffix_box);

            let summary_row = adw::ActionRow::builder()
                .title("Details")
                .subtitle(&item.summary)
                .use_markup(false)
                .subtitle_selectable(true)
                .build();
            expander.add_row(&summary_row);

            if let Some(rem) = &item.remediation {
                let rem_row = adw::ActionRow::builder()
                    .title("Suggested Remediation")
                    .subtitle(rem)
                    .use_markup(false)
                    .subtitle_selectable(true)
                    .build();
                rem_row.add_prefix(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
                expander.add_row(&rem_row);
            }

            // Practical action row inside each finding expander.
            let act_row = adw::ActionRow::builder()
                .title("Actions")
                .use_markup(false)
                .build();
            let act_box = gtk4::Box::builder()
                .orientation(gtk4::Orientation::Horizontal)
                .spacing(6)
                .valign(gtk4::Align::Center)
                .build();

            if let Some(qa) = &plan.quick_action {
                let qa_btn = gtk4::Button::builder()
                    .label(qa.label)
                    .sensitive(!ctx.busy)
                    .build();
                if qa.suggested {
                    qa_btn.add_css_class("suggested-action");
                }
                let plan_owned = plan.clone();
                let snap_owned = snap.clone();
                let notify = Rc::clone(ctx.notify);
                let navigate = Rc::clone(ctx.navigate);
                let dispatch = Rc::clone(ctx.dispatch);
                qa_btn.connect_clicked(move |btn| {
                    let parent: gtk4::Widget = btn.clone().upcast();
                    if let Some(handler) = build_quick_action_handler(
                        &plan_owned,
                        &parent,
                        &snap_owned,
                        &notify,
                        &navigate,
                        &dispatch,
                    ) {
                        handler();
                    }
                });
                act_box.append(&qa_btn);
            }

            if !plan.commands.is_empty() || !plan.guide_steps.is_empty() {
                let guide_btn = gtk4::Button::builder().label("Fix Guide…").build();
                let item_owned = item.clone();
                let plan_owned = plan.clone();
                let notify = Rc::clone(ctx.notify);
                let snap_owned = snap.clone();
                let navigate = Rc::clone(ctx.navigate);
                let dispatch = Rc::clone(ctx.dispatch);
                guide_btn.connect_clicked(move |btn| {
                    let parent: gtk4::Widget = btn.clone().upcast();
                    let qa_handler = build_quick_action_handler(
                        &plan_owned,
                        &parent,
                        &snap_owned,
                        &notify,
                        &navigate,
                        &dispatch,
                    );
                    present_fix_guide_dialog(
                        &parent,
                        &item_owned,
                        &plan_owned,
                        &notify,
                        qa_handler,
                    );
                });
                act_box.append(&guide_btn);
            }

            act_row.add_suffix(&act_box);
            expander.add_row(&act_row);

            list_group.add(&expander);
        }
    }

    page.add(&list_group);
    page.upcast()
}

fn build_quick_action_handler(
    plan: &crate::remediation::RemediationPlan,
    parent: &gtk4::Widget,
    snap: &crate::snapshot::AppSnapshot,
    notify: &Rc<dyn Fn(&str)>,
    navigate: &Rc<dyn Fn(crate::navigation::Destination)>,
    dispatch: &Rc<dyn Fn(UserCommand)>,
) -> Option<Rc<dyn Fn()>> {
    let qa = plan.quick_action.as_ref()?;
    match &qa.kind {
        QuickActionKind::Navigate(dest) => {
            let nav = Rc::clone(navigate);
            let target = *dest;
            Some(Rc::new(move || nav(target)))
        }
        QuickActionKind::OpenServiceManager => {
            let parent = parent.clone();
            let snap = snap.clone();
            let notify = Rc::clone(notify);
            let dispatch = Rc::clone(dispatch);
            Some(Rc::new(move || {
                present_service_manager_dialog(&parent, &snap, &notify, &dispatch);
            }))
        }
        QuickActionKind::AddMozillaRepo { arch } => {
            let dispatch = Rc::clone(dispatch);
            let arch = arch.clone();
            Some(Rc::new(move || {
                dispatch(UserCommand::AddMozillaRepository { arch: arch.clone() });
            }))
        }
        QuickActionKind::RefreshDiagnostics => {
            let dispatch = Rc::clone(dispatch);
            Some(Rc::new(move || dispatch(UserCommand::RefreshAll)))
        }
    }
}
