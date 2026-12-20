//! `adw::Application` bootstrap wiring `ThemeController`, `BackendPort`, and the main window.

use std::rc::Rc;
use std::sync::Arc;

use gtk4::prelude::*;
use libadwaita as adw;
use onlyfox_theme_engine::ThemeManager;

use crate::branding::configure_app_icon_theme;
use crate::model::UiConfig;
use crate::snapshot::BackendPort;
use crate::theme_adapter::ThemeController;
use crate::window::build_window;

/// Create and run the GTK4 + libadwaita desktop application main loop.
///
/// Returns the process exit code reported by `gio::Application::run_with_args`.
pub fn run_app(
    config: UiConfig,
    theme_manager: ThemeManager,
    backend: Arc<dyn BackendPort>,
) -> i32 {
    let app = adw::Application::builder()
        .application_id(config.app_id)
        .build();

    let controller = ThemeController::new(theme_manager);

    {
        let ctrl = Rc::clone(&controller);
        app.connect_startup(move |_| {
            configure_app_icon_theme();
            ctrl.initialize_on_startup();
        });
    }

    {
        let cfg = config.clone();
        let ctrl = Rc::clone(&controller);
        app.connect_activate(move |application| {
            if let Some(existing) = application.active_window() {
                existing.present();
                return;
            }
            let window = build_window(
                application,
                cfg.clone(),
                Rc::clone(&ctrl),
                Arc::clone(&backend),
            );
            window.present();
        });
    }

    let empty_args: [&str; 0] = [];
    app.run_with_args(&empty_args).into()
}
