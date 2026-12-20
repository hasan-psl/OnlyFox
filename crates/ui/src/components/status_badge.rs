//! Compact semantic status badge component.

use gtk4::prelude::*;

use crate::snapshot::RowTone;

/// Semantic visual tone for a [`status_badge`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum BadgeTone {
    /// Muted informational label.
    Neutral,
    /// Highlighted primary label.
    Accent,
    /// Attention label.
    Warning,
    /// Error / broken label.
    Error,
    /// Positive state label.
    Success,
}

impl From<RowTone> for BadgeTone {
    fn from(value: RowTone) -> Self {
        match value {
            RowTone::Neutral => Self::Neutral,
            RowTone::Accent => Self::Accent,
            RowTone::Warning => Self::Warning,
            RowTone::Error => Self::Error,
            RowTone::Success => Self::Success,
        }
    }
}

/// Build a compact pill badge styled strictly with native libadwaita classes.
pub(crate) fn status_badge(label: &str, tone: BadgeTone) -> gtk4::Label {
    let badge = gtk4::Label::builder()
        .label(label)
        .valign(gtk4::Align::Center)
        .halign(gtk4::Align::End)
        .css_classes(["caption-heading"])
        .build();

    badge.add_css_class("onlyfox-badge");
    match tone {
        BadgeTone::Neutral => badge.add_css_class("dim-label"),
        BadgeTone::Accent => badge.add_css_class("accent"),
        BadgeTone::Warning => badge.add_css_class("warning"),
        BadgeTone::Error => badge.add_css_class("error"),
        BadgeTone::Success => badge.add_css_class("success"),
    }

    badge
}
