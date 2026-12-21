<p align="center">
  <img src="./assets/readme/hero.svg" width="100%" alt="OnlyFox — Native GTK4 and libadwaita Firefox administration for Linux, with multi-source detection, verified Mozilla APT trust, user-scoped profiles, and a Polkit-gated daemon.">
</p>

<p align="center">
  <strong>A focused, native Linux utility for managing Firefox installations, Mozilla's APT repository, diagnostics, and profiles — never a general-purpose package manager.</strong>
</p>

<p align="center">
  <a href="#inside-onlyfox">Preview</a> ·
  <a href="#install--first-use">Install</a> ·
  <a href="#key-capabilities">Capabilities</a> ·
  <a href="#security--architecture">Architecture</a> ·
  <a href="./docs/development.md">Development</a> ·
  <a href="https://github.com/hasan-psl/OnlyFox/issues">Issues</a>
</p>

---

<p align="center">
  <img src="./assets/readme/section-preview.svg" width="100%" alt="01 Inside OnlyFox">
</p>

## Inside OnlyFox

Real screenshots running natively on Ubuntu 26.10 with `onlyfox-daemon` connected over D-Bus and Polkit:

<p align="center">
  <img src="./assets/screenshots/overview-dark.png" width="49%" alt="OnlyFox Overview page showing connected system service, detected Firefox installation, discovered profiles, verified Mozilla APT repository, and diagnostics summary.">
  <img src="./assets/screenshots/installations-detected_installations-highlight.png" width="49%" alt="OnlyFox Installations page showing APT marked Available and Active, Running/Healthy/Default badges, Up to Date status, and Check for Update, Update, Force Stop, and Remove actions.">
</p>

<p align="center">
  <sub><strong>Overview</strong> (connected daemon &amp; live summary) &nbsp;·&nbsp; <strong>Installations</strong> (source-sensitive update checks &amp; process control)</sub>
</p>

### Built-In Declarative Themes

Switch instantly between **Reference**, **Glacier**, and **Aurora** across **Follow System**, **Light**, and **Dark** modes — zero arbitrary code execution:

<p align="center">
  <img src="./assets/screenshots/settings-with_glacier_theme_active.png" width="32%" alt="OnlyFox Settings page with Glacier dark theme active.">
  <img src="./assets/screenshots/settings-with_aurora_theme_active.png" width="32%" alt="OnlyFox Settings page with Aurora dark theme active.">
  <img src="./assets/screenshots/settings-light_theme.png" width="32%" alt="OnlyFox Settings page with Aurora light theme active.">
</p>

<p align="center">
  <sub><strong>Glacier</strong> (Dark) &nbsp;·&nbsp; <strong>Aurora</strong> (Dark) &nbsp;·&nbsp; <strong>Aurora</strong> (Light)</sub>
</p>

<details>
  <summary><strong>Explore Repositories, Policies, Profiles &amp; Diagnostics</strong></summary>
  <br>
  <p align="center">
    <img src="./assets/screenshots/repositories.png" width="49%" alt="OnlyFox Repositories page showing configured Mozilla APT source, trusted OpenPGP fingerprint verification, and remote availability check.">
    <img src="./assets/screenshots/policies.png" width="49%" alt="OnlyFox Policies page showing APT pinning rules separately from Snap, Flatpak, and AppImage.">
  </p>
  <p align="center">
    <sub><strong>Repositories</strong> (fingerprint verification &amp; conflict detection) &nbsp;·&nbsp; <strong>Policies</strong> (independent per-source rules)</sub>
  </p>
  <p align="center">
    <img src="./assets/screenshots/profiles.png" width="49%" alt="OnlyFox Profiles page showing discovered user profiles, lock status, storage sizes, and safe symlink warnings.">
    <img src="./assets/screenshots/diagnostics.png" width="49%" alt="OnlyFox Diagnostics page showing sorted errors, warnings, and info findings with quick actions and Fix Guide buttons.">
  </p>
  <p align="center">
    <sub><strong>Profiles</strong> (unprivileged inspection &amp; lock detection) &nbsp;·&nbsp; <strong>Diagnostics</strong> (actionable findings &amp; Fix Guides)</sub>
  </p>
</details>

<br>

<p align="center">
  <img src="./assets/readme/sources-themes.svg" width="100%" alt="Supported Firefox package sources (APT, Snap, Flatpak, AppImage) and built-in declarative themes (Reference, Glacier, Aurora).">
</p>

<p align="center">
  <img src="./assets/readme/section-install.svg" width="100%" alt="02 Install and First Use">
</p>

## Install & First Use

Targets **Ubuntu 26.04 LTS+**, **Ubuntu 26.10**, and **Debian 13+** (`amd64`).

### Option 1 · Download the pre-built `.deb` package (Recommended)

Grab **`onlyfox_0.1.0-1_amd64.deb`** (and optional `SHA256SUMS`) from [**GitHub Releases**](https://github.com/hasan-psl/OnlyFox/releases/latest) ([direct `v0.1.0` download](https://github.com/hasan-psl/OnlyFox/releases/download/v0.1.0/onlyfox_0.1.0-1_amd64.deb)):

```bash
# Verify integrity (optional, when SHA256SUMS is downloaded alongside the .deb)
sha256sum -c SHA256SUMS

# Install (resolves dependencies and enables onlyfox-daemon automatically)
sudo apt install ./onlyfox_0.1.0-1_amd64.deb
```

### Option 2 · Build and install from source

```bash
git clone https://github.com/hasan-psl/OnlyFox.git
cd OnlyFox
./scripts/build-deb.sh
sudo apt install ./dist/onlyfox_0.1.0-1_amd64.deb
```

Installing the package registers the desktop entry, hicolor icons, AppStream metadata, D-Bus policy, Polkit actions, and enables `onlyfox-daemon.service` automatically.

### Option 3 · Run the desktop app directly

```bash
cargo run -p onlyfox-desktop
```

Read-only detection, update checks, profile inspection, diagnostics, and theming work immediately even when `onlyfox-daemon` is stopped or not installed.

### Remove

```bash
sudo apt remove onlyfox
```

Removing OnlyFox stops and removes only its own service and files — your Firefox installations, profiles, and Mozilla APT configurations are never touched.

---

<p align="center">
  <img src="./assets/readme/section-features.svg" width="100%" alt="03 Key Capabilities">
</p>

## Key Capabilities

| Area | What OnlyFox Does for You |
| :--- | :--- |
| **Installations** | Discovers multiple Firefox installs across **APT**, **Snap**, **Flatpak**, and **AppImage**, keeping release channel (`Stable`, `ESR`, `Beta`, `Nightly`) separate from package source. |
| **Updates & Control** | Runs source-sensitive **Check for Update** checks with persisted `Last checked` timestamps, keeps **Update** disabled until an update is available, and provides **Force Stop** strictly for your own running instances. |
| **Mozilla APT & Keys** | Inspects and manages the official Mozilla APT `deb822` repository while verifying OpenPGP keys against Mozilla's trusted fingerprint (`35BAA0B33E9EB396F59CA838C0BA5CE6DC6315A3`). |
| **Source Policies** | Applies scoped APT priority pinning without assuming APT preferences govern Snap or Flatpak updates. Competing installs are never removed automatically. |
| **Profiles** | Discovers, inspects, checks lock state, and measures storage usage for Firefox profiles strictly under normal user permissions — safely skipping external symlinks. |
| **Diagnostics** | Evaluates installations, repositories, signing keys, policies, and profiles into sorted findings paired with practical quick actions and floating copyable **Fix Guides**. |
| **Themes** | Ships with declarative **Reference**, **Glacier**, and **Aurora** themes supporting Light, Dark, and Follow System variants with zero arbitrary code execution. |

---

<p align="center">
  <img src="./assets/readme/section-architecture.svg" width="100%" alt="04 Security and Architecture">
</p>

## Security & Architecture

<p align="center">
  <img src="./assets/readme/architecture.svg" width="100%" alt="Two-process privilege separation: unprivileged onlyfox-desktop communicates over D-Bus and fail-closed Polkit authorization with hardened onlyfox-daemon.">
</p>

- **Unprivileged by default** — `onlyfox-desktop` never requires root and handles all UI, detection, profile inspection, update checks, and theming directly.
- **Explicit, narrow IPC** — Privileged operations cross `org.onlyfox.SystemService1` with typed D-Bus calls and fail-closed Polkit checks (`auth_admin_keep`).
- **No arbitrary root execution** — External commands use structured argument lists with zero shell interpolation and `LC_ALL=C.UTF-8`.
- **Hardened daemon** — `onlyfox-daemon` runs under `ProtectHome=true`, `ProtectSystem=strict`, and an explicit `StateDirectory=onlyfox` scope.

## Documentation

- [Architecture & ADRs](./docs/architecture.md)
- [Security Model & Polkit Mapping](./docs/security.md)
- [Development Prerequisites](./docs/development.md)
- [Packaging & FHS Layout](./docs/packaging.md)
- [Theme Engine](./docs/theme-engine.md) · [Rendering Backend](./docs/rendering.md)

## Author & License

Created and maintained by **Hasan Imroz** ([@hasan-psl](https://github.com/hasan-psl) · `hasanimroz.personal@gmail.com`).

Licensed under [**GPL-3.0-or-later**](./LICENSE) (see [copyright notice](./NOTICE)). Official OnlyFox brand artwork lives in [`onlyfox-branding/`](./onlyfox-branding/) and is not derived from Firefox trademarks.
