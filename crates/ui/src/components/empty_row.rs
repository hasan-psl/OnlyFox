//! Non-scrolling compact empty-state card safe to embed inside `adw::PreferencesGroup`.

use gtk4::prelude::*;

/// Build a clean empty-state widget without `adw::StatusPage`'s nested scroll view.
pub(crate) fn empty_state_box(icon_name: &str, title: &str, description: &str) -> gtk4::Box {
    let container = gtk4::Box::builder()
        .orientation(gtk4::Orientation::Vertical)
        .spacing(8)
        .halign(gtk4::Align::Center)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(16)
        .margin_end(16)
        .build();

    let icon = gtk4::Image::builder()
        .icon_name(icon_name)
        .pixel_size(48)
        .css_classes(["dim-label"])
        .build();
    let heading = gtk4::Label::builder()
        .label(title)
        .css_classes(["title-3"])
        .wrap(true)
        .justify(gtk4::Justification::Center)
        .build();
    let desc = gtk4::Label::builder()
        .label(description)
        .css_classes(["dim-label"])
        .wrap(true)
        .max_width_chars(48)
        .justify(gtk4::Justification::Center)
        .build();

    container.append(&icon);
    container.append(&heading);
    container.append(&desc);
    container
}
