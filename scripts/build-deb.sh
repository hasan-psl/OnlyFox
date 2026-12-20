#!/usr/bin/env bash
set -euo pipefail

# Build a native Debian/Ubuntu (.deb) package for OnlyFox.
# Outputs dist/onlyfox_<version>-<revision>_<arch>.deb.

SCRIPT_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd -- "$SCRIPT_DIR/.." && pwd)"
cd "$ROOT_DIR"

PKG_NAME="onlyfox"
PKG_REV="${ONLYFOX_DEB_REV:-1}"
PKG_VER="$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n1)"
if [[ -z "$PKG_VER" ]]; then
    echo "error: could not determine workspace version from Cargo.toml" >&2
    exit 1
fi
DEB_VER="${PKG_VER}-${PKG_REV}"
ARCH="$(dpkg --print-architecture)"

BUILD_DIR="$ROOT_DIR/target/deb-build"
STAGE_DIR="$BUILD_DIR/${PKG_NAME}_${DEB_VER}_${ARCH}"
DIST_DIR="$ROOT_DIR/dist"
OUT_DEB="$DIST_DIR/${PKG_NAME}_${DEB_VER}_${ARCH}.deb"

echo "==> Building release binaries (${PKG_NAME} ${DEB_VER}, ${ARCH})"
cargo build --release --workspace --bins

echo "==> Validating desktop entry and AppStream metainfo"
desktop-file-validate data/applications/org.onlyfox.Desktop.desktop
appstreamcli validate --no-net data/metainfo/org.onlyfox.Desktop.metainfo.xml

echo "==> Staging FHS layout at $STAGE_DIR"
rm -rf "$BUILD_DIR"
mkdir -p \
    "$STAGE_DIR/DEBIAN" \
    "$STAGE_DIR/usr/bin" \
    "$STAGE_DIR/usr/libexec" \
    "$STAGE_DIR/usr/share/applications" \
    "$STAGE_DIR/usr/share/metainfo" \
    "$STAGE_DIR/usr/share/dbus-1/system.d" \
    "$STAGE_DIR/usr/share/dbus-1/system-services" \
    "$STAGE_DIR/usr/share/polkit-1/actions" \
    "$STAGE_DIR/usr/lib/systemd/system" \
    "$STAGE_DIR/usr/share/onlyfox/themes" \
    "$STAGE_DIR/usr/share/doc/${PKG_NAME}"

# Binaries (stripped for clean package size; preserve build-id if supported).
install -m 0755 target/release/onlyfox-desktop "$STAGE_DIR/usr/bin/onlyfox-desktop"
install -m 0755 target/release/onlyfox-daemon "$STAGE_DIR/usr/libexec/onlyfox-daemon"
if command -v strip >/dev/null 2>&1; then
    strip --strip-unneeded "$STAGE_DIR/usr/bin/onlyfox-desktop" "$STAGE_DIR/usr/libexec/onlyfox-daemon"
fi

# Desktop entry & AppStream metainfo.
install -m 0644 data/applications/org.onlyfox.Desktop.desktop \
    "$STAGE_DIR/usr/share/applications/org.onlyfox.Desktop.desktop"
install -m 0644 data/metainfo/org.onlyfox.Desktop.metainfo.xml \
    "$STAGE_DIR/usr/share/metainfo/org.onlyfox.Desktop.metainfo.xml"

# Official hicolor icons (16..512 PNG + scalable SVG; no exploration assets).
for size in 16 24 32 48 64 128 256 512; do
    dest="$STAGE_DIR/usr/share/icons/hicolor/${size}x${size}/apps"
    mkdir -p "$dest"
    install -m 0644 "data/icons/hicolor/${size}x${size}/apps/onlyfox.png" "$dest/onlyfox.png"
done
mkdir -p "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps"
install -m 0644 data/icons/hicolor/scalable/apps/onlyfox.svg \
    "$STAGE_DIR/usr/share/icons/hicolor/scalable/apps/onlyfox.svg"

# Built-in declarative themes.
for theme_dir in data/themes/*/; do
    [[ -f "${theme_dir}theme.toml" ]] || continue
    theme_name="$(basename "$theme_dir")"
    mkdir -p "$STAGE_DIR/usr/share/onlyfox/themes/${theme_name}"
    install -m 0644 "${theme_dir}theme.toml" \
        "$STAGE_DIR/usr/share/onlyfox/themes/${theme_name}/theme.toml"
done

# D-Bus, Polkit, and hardened systemd unit.
install -m 0644 data/dbus/org.onlyfox.SystemService1.conf \
    "$STAGE_DIR/usr/share/dbus-1/system.d/org.onlyfox.SystemService1.conf"
install -m 0644 data/dbus/org.onlyfox.SystemService1.service \
    "$STAGE_DIR/usr/share/dbus-1/system-services/org.onlyfox.SystemService1.service"
install -m 0644 data/polkit/org.onlyfox.policy \
    "$STAGE_DIR/usr/share/polkit-1/actions/org.onlyfox.policy"
install -m 0644 data/systemd/onlyfox-daemon.service \
    "$STAGE_DIR/usr/lib/systemd/system/onlyfox-daemon.service"

# Debian documentation (DEP-5 copyright + compressed changelog).
install -m 0644 packaging/debian/copyright "$STAGE_DIR/usr/share/doc/${PKG_NAME}/copyright"
gzip -9n -c packaging/debian/changelog > "$STAGE_DIR/usr/share/doc/${PKG_NAME}/changelog.Debian.gz"
chmod 0644 "$STAGE_DIR/usr/share/doc/${PKG_NAME}/changelog.Debian.gz"

# Compute exact shared-library dependencies via dpkg-shlibdeps inside a scratch debian/ dir.
SHLIBS_WORK="$BUILD_DIR/shlibs-work"
mkdir -p "$SHLIBS_WORK/debian"
printf 'Source: %s\n\nPackage: %s\nArchitecture: %s\n' "$PKG_NAME" "$PKG_NAME" "$ARCH" \
    > "$SHLIBS_WORK/debian/control"
SHLIBS_RAW="$(
    cd "$SHLIBS_WORK"
    dpkg-shlibdeps -O \
        "$STAGE_DIR/usr/bin/onlyfox-desktop" \
        "$STAGE_DIR/usr/libexec/onlyfox-daemon"
)"
SHLIBS_DEPENDS="${SHLIBS_RAW#shlibs:Depends=}"
if [[ -z "$SHLIBS_DEPENDS" ]]; then
    echo "error: dpkg-shlibdeps produced empty dependencies" >&2
    exit 1
fi

INSTALLED_SIZE="$(du -sk --exclude="$STAGE_DIR/DEBIAN" "$STAGE_DIR" | awk '{print $1}')"

sed \
    -e "s|@VERSION@|${DEB_VER}|g" \
    -e "s|@ARCH@|${ARCH}|g" \
    -e "s|@INSTALLED_SIZE@|${INSTALLED_SIZE}|g" \
    -e "s|@SHLIBS_DEPENDS@|${SHLIBS_DEPENDS}|g" \
    packaging/debian/control.in > "$STAGE_DIR/DEBIAN/control"
chmod 0644 "$STAGE_DIR/DEBIAN/control"

for script in postinst prerm postrm; do
    install -m 0755 "packaging/debian/${script}" "$STAGE_DIR/DEBIAN/${script}"
done

# Generate DEBIAN/md5sums for dpkg integrity checks.
(
    cd "$STAGE_DIR"
    find usr -type f -print0 | sort -z | xargs -0 md5sum > DEBIAN/md5sums
)
chmod 0644 "$STAGE_DIR/DEBIAN/md5sums"

# Normalize all directory permissions to standard 0755 (independent of caller umask).
find "$STAGE_DIR" -type d -exec chmod 0755 {} +

mkdir -p "$DIST_DIR"
echo "==> Building $OUT_DEB"
dpkg-deb --build --root-owner-group "$STAGE_DIR" "$OUT_DEB"

echo "==> Done: $OUT_DEB ($(du -h "$OUT_DEB" | awk '{print $1}'))"
