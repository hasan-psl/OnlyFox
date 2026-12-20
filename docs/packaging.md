# OnlyFox Packaging & Desktop Installation Layout

> **Status:** Native Debian/Ubuntu (`.deb`) package built via `scripts/build-deb.sh` (`dist/onlyfox_<version>-1_<arch>.deb`).  
> Targets **Ubuntu 26.04 LTS+**, **Debian 13+**, and **Ubuntu 26.10** (development host).

No development-machine absolute paths are required at runtime, and the installed
package does **not** depend on the source tree or `onlyfox-branding/` remaining present.

## Standard FHS Installation Mapping

| Repository Path | Installed FHS Path | Purpose |
| :--- | :--- | :--- |
| `target/release/onlyfox-desktop` | `/usr/bin/onlyfox-desktop` | Unprivileged GTK4/libadwaita desktop binary |
| `target/release/onlyfox-daemon` | `/usr/libexec/onlyfox-daemon` | Privileged D-Bus system daemon |
| `data/applications/org.onlyfox.Desktop.desktop` | `/usr/share/applications/org.onlyfox.Desktop.desktop` | Freedesktop desktop entry (`Icon=onlyfox`, `StartupWMClass=org.onlyfox.Desktop`) |
| `data/metainfo/org.onlyfox.Desktop.metainfo.xml` | `/usr/share/metainfo/org.onlyfox.Desktop.metainfo.xml` | AppStream metainfo for graphical package managers |
| `data/icons/hicolor/16x16/apps/onlyfox.png` | `/usr/share/icons/hicolor/16x16/apps/onlyfox.png` | Raster app icon (16×16) |
| `data/icons/hicolor/24x24/apps/onlyfox.png` | `/usr/share/icons/hicolor/24x24/apps/onlyfox.png` | Raster app icon (24×24) |
| `data/icons/hicolor/32x32/apps/onlyfox.png` | `/usr/share/icons/hicolor/32x32/apps/onlyfox.png` | Raster app icon (32×32) |
| `data/icons/hicolor/48x48/apps/onlyfox.png` | `/usr/share/icons/hicolor/48x48/apps/onlyfox.png` | Raster app icon (48×48) |
| `data/icons/hicolor/64x64/apps/onlyfox.png` | `/usr/share/icons/hicolor/64x64/apps/onlyfox.png` | Raster app icon (64×64) |
| `data/icons/hicolor/128x128/apps/onlyfox.png` | `/usr/share/icons/hicolor/128x128/apps/onlyfox.png` | Raster app icon (128×128) |
| `data/icons/hicolor/256x256/apps/onlyfox.png` | `/usr/share/icons/hicolor/256x256/apps/onlyfox.png` | Raster app icon (256×256) |
| `data/icons/hicolor/512x512/apps/onlyfox.png` | `/usr/share/icons/hicolor/512x512/apps/onlyfox.png` | Raster app icon (512×512) |
| `data/icons/hicolor/scalable/apps/onlyfox.svg` | `/usr/share/icons/hicolor/scalable/apps/onlyfox.svg` | Scalable vector app icon (256×256 viewBox) |
| `data/themes/onlyfox-reference/theme.toml` | `/usr/share/onlyfox/themes/onlyfox-reference/theme.toml` | Default declarative theme manifest |
| `data/themes/glacier/theme.toml` | `/usr/share/onlyfox/themes/glacier/theme.toml` | Glacier declarative theme manifest |
| `data/themes/aurora/theme.toml` | `/usr/share/onlyfox/themes/aurora/theme.toml` | Aurora declarative theme manifest |
| `data/dbus/org.onlyfox.SystemService1.conf` | `/usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf` | System D-Bus ownership & interface policy |
| `data/dbus/org.onlyfox.SystemService1.service` | `/usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service` | System D-Bus activation descriptor |
| `data/polkit/org.onlyfox.policy` | `/usr/share/polkit-1/actions/org.onlyfox.policy` | Polkit action definitions |
| `data/systemd/onlyfox-daemon.service` | `/usr/lib/systemd/system/onlyfox-daemon.service` | Hardened systemd unit |

## Post-Install Hooks (Debian/Ubuntu)

When building the `.deb` package, `debhelper` / `postinst` triggers:

- `gtk-update-icon-cache -q -t -f /usr/share/icons/hicolor` (handled automatically by `hicolor-icon-theme` dpkg trigger).
- `update-desktop-database -q /usr/share/applications` (handled automatically by `desktop-file-utils` dpkg trigger).
- Reload D-Bus and systemd (`systemctl daemon-reload`).

## Explicitly Excluded from Production Packages

- `onlyfox-branding/exploration/` (design studies A–D, `concepts.png`).
- `onlyfox-branding/onlyfox-editable.svg` (editable live-text master requiring Lato Bold).
- `onlyfox-branding/png/onlyfox-icon-1024.png` (archival high-res export; hicolor ships up to `512x512` + `scalable`).
- Unused wordmark/monochrome lockup variants (kept in `onlyfox-branding/` as authoritative source artwork).

## Runtime Branding Notes

- The standalone `onlyfox` icon is resolved via `gtk4::IconTheme` from `/usr/share/icons/hicolor` when packaged, with automatic relocatable-prefix (`<prefix>/share/icons`) and local-dev (`data/icons`) fallbacks.
- Only `onlyfox-icon.svg` (411 bytes) and `onlyfox-icon-dark.svg` (411 bytes) are embedded inside `onlyfox-ui` (`crates/ui/src/branding.rs`) so the Overview identity mark switches cleanly between light and dark appearances without CSS recoloring.
- Do **not** ship a custom `index.theme` under `/usr/share/icons/hicolor/`; that file is owned by the `hicolor-icon-theme` package.
