//! Reusable copyable monospace shell command card for floating guide dialogs.

use std::rc::Rc;

use gtk4::prelude::*;

/// Build a bordered monospace bash command block with a copy-to-clipboard button.
pub(crate) fn command_block(
    title: &str,
    command: &str,
    note: Option<&str>,
    notify: &Rc<dyn Fn(&str)>,
) -> gtk4::Box {
    let container = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(6)
        .build();

    let header = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Horizontal)
        .spacing(8)
        .build();
    let title_label = gtk4::Label::builder()
        .label(title)
        .xalign(0.0)
        .hexpand(true)
        .wrap(true)
        .css_classes(["heading"])
        .build();
    let copy_btn = gtk4::Button::builder()
        .icon_name("edit-copy-symbolic")
        .label("Copy")
        .valign(gtk4::Align::Center)
        .css_classes(["flat"])
        .tooltip_text("Copy command to clipboard")
        .build();

    {
        let cmd = command.to_owned();
        let notify = Rc::clone(notify);
        copy_btn.connect_clicked(move |btn| {
            if let Some(display) = gtk4::gdk::Display::default() {
                display.clipboard().set_text(&cmd);
                notify("Command copied to clipboard");
                btn.set_label("Copied");
                let btn_weak = btn.downgrade();
                gtk4::glib::timeout_add_local_once(std::time::Duration::from_secs(2), move || {
                    if let Some(b) = btn_weak.upgrade() {
                        b.set_label("Copy");
                    }
                });
            } else {
                notify("Clipboard unavailable on this display");
            }
        });
    }

    header.append(&title_label);
    header.append(&copy_btn);
    container.append(&header);

    let frame = gtk4::Frame::builder()
        .css_classes(["card", "onlyfox-card"])
        .build();
    let code_label = gtk4::Label::builder()
        .label(command)
        .xalign(0.0)
        .selectable(true)
        .wrap(true)
        .wrap_mode(gtk4::pango::WrapMode::WordChar)
        .margin_top(10)
        .margin_bottom(10)
        .margin_start(12)
        .margin_end(12)
        .css_classes(["monospace", "caption"])
        .build();
    frame.set_child(Some(&code_label));
    container.append(&frame);

    if let Some(note_text) = note {
        let note_label = gtk4::Label::builder()
            .label(note_text)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .build();
        container.append(&note_label);
    }

    container
}
