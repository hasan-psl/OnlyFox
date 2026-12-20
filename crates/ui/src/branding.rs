//! Official OnlyFox branding asset integration for GTK4 and libadwaita.
//!
//! Resolves the Freedesktop `onlyfox` application icon from the standard
//! `hicolor` icon theme (with relocatable prefix and local-dev fallbacks),
//! embeds only the exact light/dark vector artwork directly from
//! `onlyfox-branding/` without CSS recoloring, and provides an optional
//! non-blocking cached GitHub author avatar loader with graceful fallback.

use std::fs::{self, File};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use gtk4::prelude::*;
use gtk4::{gdk, glib};
use libadwaita as adw;

use crate::model::app_meta;

/// Canonical Freedesktop icon theme name for OnlyFox (standalone mark).
pub(crate) const APP_ICON_NAME: &str = "onlyfox";

/// Authoritative light-surface standalone vector mark (411 bytes).
const ICON_LIGHT_SVG: &[u8] = include_bytes!("../../../onlyfox-branding/onlyfox-icon.svg");

/// Authoritative dark-surface standalone vector mark (411 bytes).
const ICON_DARK_SVG: &[u8] = include_bytes!("../../../onlyfox-branding/onlyfox-icon-dark.svg");

/// Authoritative light-surface horizontal lockup with outlined wordmark.
const LOCKUP_LIGHT_SVG: &[u8] = include_bytes!("../../../onlyfox-branding/onlyfox-horizontal.svg");

/// Authoritative dark-surface horizontal lockup with outlined wordmark.
const LOCKUP_DARK_SVG: &[u8] = include_bytes!("../../../onlyfox-branding/onlyfox-dark.svg");

/// Maximum allowed size for the downloaded author avatar (512 KiB).
const MAX_AVATAR_BYTES: usize = 512 * 1024;

/// Cache filename for the author's GitHub profile photo inside `cache_dir`.
const AUTHOR_AVATAR_FILENAME: &str = "author-avatar.img";

/// Register fallback icon-theme search paths for uninstalled or relocated runs
/// and set the default GTK window icon name to [`APP_ICON_NAME`].
///
/// Packaged installs resolve `onlyfox` directly from `/usr/share/icons/hicolor`.
pub(crate) fn configure_app_icon_theme() {
    gtk4::Window::set_default_icon_name(APP_ICON_NAME);

    let Some(display) = gdk::Display::default() else {
        return;
    };
    let icon_theme = gtk4::IconTheme::for_display(&display);

    if icon_theme.has_icon(APP_ICON_NAME) {
        return;
    }

    // Relocatable prefix install (e.g., <prefix>/bin/onlyfox-desktop -> <prefix>/share/icons).
    if let Ok(exe) = std::env::current_exe()
        && let Some(share_icons) = exe
            .parent()
            .and_then(|dir| dir.parent())
            .map(|prefix| prefix.join("share/icons"))
        && share_icons.join("hicolor").is_dir()
    {
        icon_theme.add_search_path(share_icons);
        if icon_theme.has_icon(APP_ICON_NAME) {
            return;
        }
    }

    // Uninstalled local development run from the repository root.
    let dev_icons = PathBuf::from("data/icons");
    if dev_icons.join("hicolor").is_dir() {
        icon_theme.add_search_path(dev_icons);
    }
}

/// Decode the official standalone brand mark matching the active light/dark mode.
pub(crate) fn load_brand_mark(is_dark: bool) -> Option<gdk::Texture> {
    decode_static_svg(
        if is_dark {
            ICON_DARK_SVG
        } else {
            ICON_LIGHT_SVG
        },
        "standalone mark",
        is_dark,
    )
}

/// Decode the official horizontal lockup (symbol + wordmark) matching light/dark mode.
pub(crate) fn load_brand_lockup(is_dark: bool) -> Option<gdk::Texture> {
    decode_static_svg(
        if is_dark {
            LOCKUP_DARK_SVG
        } else {
            LOCKUP_LIGHT_SVG
        },
        "horizontal lockup",
        is_dark,
    )
}

fn decode_static_svg(raw: &'static [u8], label: &str, is_dark: bool) -> Option<gdk::Texture> {
    match gdk::Texture::from_bytes(&glib::Bytes::from_static(raw)) {
        Ok(texture) => Some(texture),
        Err(err) => {
            tracing::warn!(error = %err, label, is_dark, "failed to decode OnlyFox SVG asset");
            None
        }
    }
}

/// Build a crisp, non-scrolling standalone brand mark widget that tracks system appearance.
pub(crate) fn build_brand_mark_widget(pixel_size: i32) -> gtk4::Picture {
    let picture = gtk4::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk4::ContentFit::Contain)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .width_request(pixel_size)
        .height_request(pixel_size)
        .alternative_text("OnlyFox logo")
        .build();

    let style_manager = adw::StyleManager::default();
    if let Some(tex) = load_brand_mark(style_manager.is_dark()) {
        picture.set_paintable(Some(&tex));
    }

    let pic_weak = picture.downgrade();
    style_manager.connect_dark_notify(move |mgr| {
        if let Some(pic) = pic_weak.upgrade()
            && let Some(tex) = load_brand_mark(mgr.is_dark())
        {
            pic.set_paintable(Some(&tex));
        }
    });

    picture
}

/// Build a crisp, non-scrolling horizontal wordmark lockup widget that tracks system appearance.
pub(crate) fn build_brand_lockup_widget(height_px: i32) -> gtk4::Picture {
    // Preserve official 697:256 aspect ratio without clipping or stretching.
    let width_px = ((height_px as f64) * (697.0 / 256.0)).round() as i32;
    let picture = gtk4::Picture::builder()
        .can_shrink(true)
        .content_fit(gtk4::ContentFit::Contain)
        .halign(gtk4::Align::Center)
        .valign(gtk4::Align::Center)
        .width_request(width_px)
        .height_request(height_px)
        .alternative_text("OnlyFox")
        .build();

    let style_manager = adw::StyleManager::default();
    if let Some(tex) = load_brand_lockup(style_manager.is_dark()) {
        picture.set_paintable(Some(&tex));
    }

    let pic_weak = picture.downgrade();
    style_manager.connect_dark_notify(move |mgr| {
        if let Some(pic) = pic_weak.upgrade()
            && let Some(tex) = load_brand_lockup(mgr.is_dark())
        {
            pic.set_paintable(Some(&tex));
        }
    });

    picture
}

/// Attach the author's GitHub avatar to `avatar`, loading from cache immediately
/// or fetching asynchronously over HTTPS in the background. Falls back cleanly
/// to initials if offline or validation fails.
pub(crate) fn attach_author_avatar(avatar: &adw::Avatar, cache_dir: &Path) {
    let cache_path = cache_dir.join(AUTHOR_AVATAR_FILENAME);

    // Fast path: load already-cached validated avatar image.
    if let Ok(bytes) = fs::read(&cache_path)
        && is_supported_image(&bytes)
        && apply_avatar_bytes(avatar, &bytes)
    {
        return;
    }

    // Background fetch so the GTK main loop never blocks.
    let slot: Arc<Mutex<Option<Vec<u8>>>> = Arc::new(Mutex::new(None));
    let done: Arc<Mutex<bool>> = Arc::new(Mutex::new(false));
    let slot_worker = Arc::clone(&slot);
    let done_worker = Arc::clone(&done);
    let cache_target = cache_path;

    let _ = std::thread::Builder::new()
        .name("onlyfox-avatar".to_owned())
        .spawn(move || {
            if let Some(bytes) = fetch_avatar_bytes() {
                save_avatar_cache(&cache_target, &bytes);
                if let Ok(mut guard) = slot_worker.lock() {
                    *guard = Some(bytes);
                }
            }
            if let Ok(mut finished) = done_worker.lock() {
                *finished = true;
            }
        });

    let avatar_weak = avatar.downgrade();
    glib::timeout_add_local(Duration::from_millis(120), move || {
        let finished = done.lock().map(|g| *g).unwrap_or(true);
        if !finished {
            return glib::ControlFlow::Continue;
        }
        if let Some(av) = avatar_weak.upgrade()
            && let Ok(mut guard) = slot.lock()
            && let Some(bytes) = guard.take()
        {
            let _ = apply_avatar_bytes(&av, &bytes);
        }
        glib::ControlFlow::Break
    });
}

fn apply_avatar_bytes(avatar: &adw::Avatar, bytes: &[u8]) -> bool {
    let glib_bytes = glib::Bytes::from(bytes);
    match gdk::Texture::from_bytes(&glib_bytes) {
        Ok(texture) => {
            avatar.set_custom_image(Some(&texture));
            true
        }
        Err(err) => {
            tracing::warn!(error = %err, "failed to decode cached author avatar");
            false
        }
    }
}

fn fetch_avatar_bytes() -> Option<Vec<u8>> {
    let max_size = MAX_AVATAR_BYTES.to_string();
    let output = Command::new("curl")
        .args([
            "--silent",
            "--show-error",
            "--fail",
            "--location",
            "--proto",
            "=https",
            "--proto-redir",
            "=https",
            "--max-time",
            "6",
            "--max-filesize",
            &max_size,
            app_meta::AUTHOR_AVATAR_URL,
        ])
        .output()
        .ok()?;

    if !output.status.success() {
        tracing::debug!(
            status = ?output.status.code(),
            "author avatar fetch unavailable; keeping initials fallback"
        );
        return None;
    }

    if !is_supported_image(&output.stdout) {
        tracing::warn!("author avatar response failed image format/size validation");
        return None;
    }

    Some(output.stdout)
}

fn save_avatar_cache(path: &Path, bytes: &[u8]) {
    if let Some(parent) = path.parent()
        && fs::create_dir_all(parent).is_err()
    {
        return;
    }
    let tmp = path.with_extension("img.tmp");
    let write_ok = File::create(&tmp).and_then(|mut f| {
        f.write_all(bytes)?;
        f.sync_all()
    });
    if write_ok.is_ok() {
        let _ = fs::rename(&tmp, path);
    } else {
        let _ = fs::remove_file(&tmp);
    }
}

/// Validate image magic bytes (PNG, JPEG, or WebP) and upper byte bound.
fn is_supported_image(bytes: &[u8]) -> bool {
    if bytes.is_empty() || bytes.len() > MAX_AVATAR_BYTES {
        return false;
    }
    let is_png = bytes.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]);
    let is_jpeg = bytes.starts_with(&[0xFF, 0xD8, 0xFF]);
    let is_webp = bytes.len() >= 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP";
    is_png || is_jpeg || is_webp
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_svg_marks_preserve_authoritative_colors() {
        assert_eq!(APP_ICON_NAME, "onlyfox");

        for (raw, expected_primary) in [
            (ICON_LIGHT_SVG, "#243340"),
            (ICON_DARK_SVG, "#E7EDF2"),
            (LOCKUP_LIGHT_SVG, "#243340"),
            (LOCKUP_DARK_SVG, "#E7EDF2"),
        ] {
            let text = std::str::from_utf8(raw);
            assert!(text.is_ok());
            if let Ok(svg) = text {
                assert!(svg.contains("<svg"));
                assert!(svg.contains(expected_primary));
                assert!(svg.contains("#E89A49"));
            }
        }
    }

    #[test]
    fn avatar_image_validator_accepts_only_bounded_rasters() {
        assert!(is_supported_image(&[
            0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A, 0x00
        ]));
        assert!(is_supported_image(&[0xFF, 0xD8, 0xFF, 0xE0]));
        assert!(is_supported_image(b"RIFF\x00\x00\x00\x00WEBPxxxx"));
        assert!(!is_supported_image(b"<html>error</html>"));
        assert!(!is_supported_image(b""));
        assert!(!is_supported_image(&vec![0xFF; MAX_AVATAR_BYTES + 1]));
    }
}
