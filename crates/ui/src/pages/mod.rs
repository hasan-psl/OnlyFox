//! Page builders for every [`Destination`].

mod about;
mod diagnostics;
mod installations;
mod overview;
mod policies;
mod profiles;
mod repositories;
mod settings;

use std::rc::Rc;

use crate::model::UiConfig;
use crate::navigation::Destination;
use crate::snapshot::{AppSnapshot, UserCommand};
use crate::theme_adapter::ThemeController;

/// Shared callbacks and immutable snapshot state passed to page builders.
pub(crate) struct PageContext<'a> {
    pub config: &'a UiConfig,
    pub snapshot: &'a AppSnapshot,
    pub busy: bool,
    pub theme_controller: &'a Rc<ThemeController>,
    pub navigate: &'a Rc<dyn Fn(Destination)>,
    pub notify: &'a Rc<dyn Fn(&str)>,
    pub dispatch: &'a Rc<dyn Fn(UserCommand)>,
    pub open_preferences: &'a Rc<dyn Fn()>,
    pub open_about: &'a Rc<dyn Fn()>,
}

/// Build the widget for a given navigation [`Destination`].
pub(crate) fn build_page(destination: Destination, ctx: &PageContext<'_>) -> gtk4::Widget {
    match destination {
        Destination::Overview => overview::build(ctx),
        Destination::Installations => installations::build(ctx),
        Destination::Profiles => profiles::build(ctx),
        Destination::Repositories => repositories::build(ctx),
        Destination::Policies => policies::build(ctx),
        Destination::Diagnostics => diagnostics::build(ctx),
        Destination::Settings => settings::build(ctx),
        Destination::About => about::build(ctx),
    }
}
