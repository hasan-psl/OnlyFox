//! Floating `adw::Dialog` presenting step-by-step remediation guidance and
//! copyable bash commands for a diagnostic finding.

use std::rc::Rc;

use gtk4::prelude::*;
use libadwaita as adw;
use libadwaita::prelude::*;

use crate::components::status_badge::status_badge;
use crate::dialogs::command_block::command_block;
use crate::remediation::RemediationPlan;
use crate::snapshot::DiagnosticRow;

/// Present a floating Fix Guide modal centered over `parent`.
pub(crate) fn present_fix_guide_dialog(
    parent: &gtk4::Widget,
    item: &DiagnosticRow,
    plan: &RemediationPlan,
    notify: &Rc<dyn Fn(&str)>,
    on_quick_action: Option<Rc<dyn Fn()>>,
) {
    let dialog = adw::Dialog::builder()
        .title("Fix Guide")
        .content_width(600)
        .content_height(520)
        .build();

    let header = adw::HeaderBar::new();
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

    // Finding summary header.
    let meta_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    meta_row.append(&status_badge(
        &item.severity_label,
        item.severity_tone.into(),
    ));
    meta_row.append(
        &gtk4::Label::builder()
            .label(format!("{} • {}", item.category_label, item.code))
            .xalign(0.0)
            .hexpand(true)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    content.append(&meta_row);

    content.append(
        &gtk4::Label::builder()
            .label(&item.title)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["title-2"])
            .build(),
    );
    content.append(
        &gtk4::Label::builder()
            .label(&item.summary)
            .xalign(0.0)
            .wrap(true)
            .selectable(true)
            .css_classes(["dim-label"])
            .build(),
    );

    if !plan.guide_steps.is_empty() {
        let steps_heading = gtk4::Label::builder()
            .label("How to Fix")
            .xalign(0.0)
            .css_classes(["title-4"])
            .build();
        content.append(&steps_heading);

        let steps_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Vertical)
            .spacing(6)
            .build();
        for (idx, step) in plan.guide_steps.iter().enumerate() {
            let lbl = gtk4::Label::builder()
                .label(format!("{}. {step}", idx + 1))
                .xalign(0.0)
                .wrap(true)
                .selectable(true)
                .build();
            steps_box.append(&lbl);
        }
        content.append(&steps_box);
    }

    if !plan.commands.is_empty() {
        content.append(
            &gtk4::Label::builder()
                .label("Terminal Commands")
                .xalign(0.0)
                .css_classes(["title-4"])
                .build(),
        );
        for cmd in &plan.commands {
            content.append(&command_block(cmd.title, &cmd.command, cmd.note, notify));
        }
    }

    if let Some(note) = plan.safety_note {
        let warn_box = gtk4::Box::builder()
            .orientation(gtk4::Orientation::Horizontal)
            .spacing(8)
            .margin_top(4)
            .build();
        warn_box.append(&gtk4::Image::from_icon_name("dialog-information-symbolic"));
        warn_box.append(
            &gtk4::Label::builder()
                .label(note)
                .xalign(0.0)
                .wrap(true)
                .hexpand(true)
                .css_classes(["dim-label", "caption"])
                .build(),
        );
        content.append(&warn_box);
    }

    // Bottom action row.
    let btn_row = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .halign(gtk4::Align::End)
        .margin_top(6)
        .build();

    if let (Some(qa), Some(handler)) = (&plan.quick_action, on_quick_action) {
        let action_btn = gtk4::Button::builder().label(qa.label).build();
        if qa.suggested {
            action_btn.add_css_class("suggested-action");
        }
        let dlg_weak = dialog.downgrade();
        action_btn.connect_clicked(move |_| {
            if let Some(dlg) = dlg_weak.upgrade() {
                dlg.close();
            }
            handler();
        });
        btn_row.append(&action_btn);
    }

    let close_btn = gtk4::Button::builder().label("Close").build();
    {
        let dlg_weak = dialog.downgrade();
        close_btn.connect_clicked(move |_| {
            if let Some(dlg) = dlg_weak.upgrade() {
                dlg.close();
            }
        });
    }
    btn_row.append(&close_btn);
    content.append(&btn_row);

    scroll.set_child(Some(&content));
    toolbar.set_content(Some(&scroll));
    dialog.set_child(Some(&toolbar));
    dialog.present(Some(parent));
}
