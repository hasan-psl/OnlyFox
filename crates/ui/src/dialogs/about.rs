//! Application `adw::AboutDialog`.

use libadwaita as adw;
use libadwaita::prelude::*;

use crate::branding::APP_ICON_NAME;
use crate::model::{UiConfig, app_meta};
use crate::toolkit_versions;

/// Present the native `adw::AboutDialog` with official metadata and diagnostics.
pub(crate) fn present_about_dialog(parent: &adw::ApplicationWindow, config: &UiConfig) {
    let versions = toolkit_versions();
    let adw_text = match versions.libadwaita {
        Some((maj, min, mic)) => format!("{maj}.{min}.{mic}"),
        None => "uninitialized".to_owned(),
    };
    let debug_info = format!(
        "Application ID: {}\nVersion: {}\nRepository: {}\nAuthor: {} <{}>\nGTK: {}.{}.{}\nlibadwaita: {}\nConfig Dir: {}\nData Dir: {}\nCache Dir: {}\nSystem Service: {}",
        config.app_id,
        config.version,
        app_meta::REPO_URL,
        app_meta::AUTHOR_NAME,
        app_meta::AUTHOR_EMAIL,
        versions.gtk.0,
        versions.gtk.1,
        versions.gtk.2,
        adw_text,
        config.config_dir.display(),
        config.data_dir.display(),
        config.cache_dir.display(),
        config.service_status.badge_label(),
    );

    let dialog = adw::AboutDialog::builder()
        .application_name("OnlyFox")
        .application_icon(APP_ICON_NAME)
        .version(config.version)
        .developer_name(app_meta::AUTHOR_NAME)
        .developers([format!(
            "{} <{}>",
            app_meta::AUTHOR_NAME,
            app_meta::AUTHOR_EMAIL
        )])
        .website(app_meta::REPO_URL)
        .issue_url(app_meta::ISSUES_URL)
        .license_type(gtk4::License::Gpl30)
        .comments(app_meta::DESCRIPTION)
        .copyright(app_meta::COPYRIGHT)
        .debug_info(&debug_info)
        .debug_info_filename("onlyfox-debug-info.txt")
        .build();

    dialog.add_link("Author GitHub", app_meta::AUTHOR_GITHUB_URL);
    dialog.add_link("GitHub Repository", app_meta::REPO_URL);

    dialog.present(Some(parent));
}
