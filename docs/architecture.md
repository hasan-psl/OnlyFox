# OnlyFox — Initial Workspace Architecture Design

> **Status:** Approved (2026-12-19) — Phase 0 scaffold in progress  
> **Target OS:** Ubuntu 26.10 (`libgtk-4-1 4.24.1+ds-1`, `libadwaita-1-0 1.10.0-0ubuntu2`)  
> **Toolchain:** Rust `1.97.1` / Cargo `1.97.1`

---

## 1. Architecture Overview

OnlyFox is structured as a **strictly layered, modular monolith** compiled into **two static-linked Rust binaries**:

1. **`onlyfox-desktop` (`apps/desktop`)** — Unprivileged GTK4 + libadwaita desktop application. Handles UI rendering, theming, read-only installation detection, read-only diagnostics, user-owned profile inspection/backup/migration, and delegates privileged mutations over D-Bus.
2. **`onlyfox-daemon` (`apps/system-service`)** — Privileged system daemon. Exposes a narrow, strongly typed D-Bus API, enforces Polkit authorization on every mutating call, validates inputs against strict allow-lists, and executes only fixed Firefox/Mozilla-APT system operations.

Key architectural properties:

- **Shallow, acyclic dependency graph (max 4 layers):** Shared domain models and trait contracts live in `onlyfox-core`. Feature crates sit side-by-side as siblings rather than chaining horizontally.
- **Process isolation & minimal trusted computing base (TCB):** `onlyfox-daemon` only compiles `onlyfox-core`, `onlyfox-ipc`, and `onlyfox-pkg-apt`. It never links GTK, libadwaita, theming, rendering, or user-profile code.
- **Pure UI/visual decoupling:** `onlyfox-theme-engine` is completely independent of Firefox domain logic and GTK. `onlyfox-renderer` translates resolved theme tokens into backend-agnostic style/scene outputs without depending on `gtk4`, `libadwaita`, or Firefox domain logic.
- **Safe, testable system access:** All external commands go through a structured `ProcessRunner` trait (program + `OsString` argument slice—never shell interpolation), enabling deterministic fixture-based unit tests without root or host mutation.
- **Future multi-distro extensibility without premature plugins:** Distribution-specific behavior is encapsulated behind static Rust traits in `onlyfox-core` and selected in binary composition roots via `/etc/os-release`. No dynamic `.so` plugin loading.

---

## 2. Evaluation of the Proposed Structure

| Proposed Path | Verdict | Architectural Rationale |
| :--- | :--- | :--- |
| `apps/desktop/` | **Keep** | Thin composition root for the unprivileged desktop binary (`onlyfox-desktop`). |
| `apps/system-service/` | **Keep** | Thin composition root for the privileged D-Bus daemon (`onlyfox-daemon`). |
| `crates/core/` | **Keep** | Canonical home for domain models, typed IDs, domain errors, `ProcessRunner`, and backend traits (`PackageBackend`, `RepositoryBackend`). |
| `crates/common/` | **Drop (merge into `core`)** | Having both `core` and `common` creates ambiguous ownership and invites circular dependencies. Anything shared across domain crates belongs in `core`; anything theme/renderer-related stays independent of `core`. |
| *(missing)* `crates/ipc/` | **Add** | Mandatory explicit boundary between `apps/desktop` and `apps/system-service`. Defines versioned D-Bus wire DTOs, error codes, interface names, and `zbus` proxy/service contracts without coupling the two binaries. |
| `crates/detection/` | **Keep** | Aggregates read-only probes from `pkg-apt`, `pkg-snap`, `pkg-flatpak`, plus manual tarball/desktop-entry scanning into unified `Installation` snapshots with shadowing/conflict metadata. |
| `crates/profiles/` | **Keep** | Cohesive, unprivileged crate for `profiles.ini` / `installs.ini`, lock detection, metadata inspection, integrity-checked backups, and copy-first migration across native, Snap, and Flatpak profile paths. |
| `crates/repositories/` | **Defer (fold into `core` + `pkg-apt`)** | On Ubuntu 26.10, Mozilla repository management (deb822 `.sources`, OpenPGP keyring, APT pinning) is tightly coupled to APT. Keep repo/key *models & traits* in `onlyfox-core::repository` and the Debian/APT *implementation* in `onlyfox-pkg-apt`. Split out `onlyfox-repositories` only when adding a second native repo ecosystem (e.g., Fedora DNF/RPM). |
| `crates/package-managers/apt/` | **Keep** | Focused crate (`onlyfox-pkg-apt`): APT policy/package queries, `.sources`/`.list` parsing & atomic writes, Mozilla signing key validation/placement, `/etc/apt/preferences.d/` pinning, and structured `apt-get` operations. |
| `crates/package-managers/snap/` | **Keep** | Focused crate (`onlyfox-pkg-snap`): read-only Snap detection/channel inspection and Ubuntu transition-package awareness (plus future explicit opt-in Snap actions if approved). |
| `crates/package-managers/flatpak/` | **Keep** | Focused crate (`onlyfox-pkg-flatpak`): read-only Flatpak installation/remote inspection for `org.mozilla.firefox` (system and user scopes). |
| `crates/policies/` | **Defer (fold into `core` + `pkg-apt`)** | Package-source preference rules are small domain logic best placed in `onlyfox-core::policy`, with APT pin-file serialization inside `onlyfox-pkg-apt`. Split out later only if cross-distro policy orchestration grows complex. |
| `crates/diagnostics/` | **Keep** | Pure, stateless analysis engine evaluating domain snapshots (`Installation`, `RepositoryStatus`, `ProfileSummary`) and emitting typed `DiagnosticFinding` items with severity and remediation IDs. |
| `crates/theme-engine/` | **Keep** | Completely independent of Firefox business logic and GTK. Parses theme manifests, validates contrast/schema, resolves light/dark/system variants into immutable `ResolvedTheme` tokens. |
| `crates/renderer/` | **Keep (tightly scoped)** | Depends **only** on `onlyfox-theme-engine`. Compiles resolved tokens into target stylesheets (e.g., pure GTK CSS text output) and optional backend-agnostic drawing descriptors (e.g., SVG/scene primitives for status diagrams). Does **not** build a speculative custom GPU/widget engine. |
| `crates/ui/` | **Keep** | GTK4 + libadwaita presentation layer, view models, UI resources, and thin GTK adapter applying `onlyfox-renderer` output. Communicates through narrow trait boundaries—never calls `zbus`, `apt`, or filesystem mutations directly. |
| `data/` | **Expand** | Add `dbus/` (system bus policy & activation), `systemd/` (hardened unit file), and `applications/` (`.desktop` file) alongside `ui/`, `icons/`, `themes/`, and `polkit/`. |
| `packaging/debian/` | **Add (Phase 6)** | Native `.deb` packaging metadata kept distinct from `scripts/`. |
| `scripts/`, `tests/`, `docs/` | **Keep** | Supporting scripts only; workspace integration tests with fixtures; constitution, ADRs, and security documentation. |

**Net crate count:** 2 binary apps + 11 focused library crates (dropping `common`, deferring `repositories` and `policies`, adding `ipc`). Every retained crate has a clear, non-overlapping responsibility and zero artificial boilerplate.

---

## 3. Workspace Dependency Diagram

```mermaid
flowchart TD
    subgraph L3["Layer 3 — Binary Composition Roots"]
        DESKTOP["apps/desktop (onlyfox-desktop) - Unprivileged"]
        DAEMON["apps/system-service (onlyfox-daemon) - Privileged"]
    end

    subgraph L2["Layer 2 — Composition & Presentation"]
        UI["crates/ui (onlyfox-ui) - GTK4 / libadwaita"]
        DETECT["crates/detection (onlyfox-detection)"]
    end

    subgraph L1["Layer 1 — Domain Features, Backends & Rendering"]
        RENDER["crates/renderer (onlyfox-renderer) - No GTK / No Core"]
        DIAG["crates/diagnostics (onlyfox-diagnostics)"]
        PROF["crates/profiles (onlyfox-profiles)"]
        APT["crates/package-managers/apt (onlyfox-pkg-apt)"]
        SNAP["crates/package-managers/snap (onlyfox-pkg-snap)"]
        FLAT["crates/package-managers/flatpak (onlyfox-pkg-flatpak)"]
    end

    subgraph L0["Layer 0 — Leaf Contracts & Pure Foundations"]
        CORE["crates/core (onlyfox-core)"]
        THEME["crates/theme-engine (onlyfox-theme-engine)"]
        IPC["crates/ipc (onlyfox-ipc) - D-Bus Wire Contract"]
    end

    DESKTOP --> UI
    DESKTOP --> DETECT
    DESKTOP --> PROF
    DESKTOP --> DIAG
    DESKTOP --> IPC
    DESKTOP --> THEME
    DESKTOP --> RENDER
    DESKTOP --> CORE

    DAEMON --> IPC
    DAEMON --> APT
    DAEMON --> CORE

    UI --> CORE
    UI --> THEME
    UI --> RENDER

    DETECT --> CORE
    DETECT --> APT
    DETECT --> SNAP
    DETECT --> FLAT

    RENDER --> THEME
    DIAG --> CORE
    PROF --> CORE
    APT --> CORE
    SNAP --> CORE
    FLAT --> CORE
```

### Circular Dependency Risk Analysis

| Potential Cycle | Why It Could Happen | How This Design Prevents It |
| :--- | :--- | :--- |
| `core` ↔ `pkg-*` | If `core` tries to construct or dispatch concrete APT/Snap/Flatpak backends. | `core` defines traits and models only. Only `detection` and binary composition roots import concrete `pkg-*` crates. |
| `common` ↔ domain crates | A generic utility crate slowly accumulates domain helpers. | `common` is eliminated. |
| `diagnostics` ↔ `detection` / `profiles` | Diagnostics importing detectors/profile readers directly. | Snapshot structs (`Installation`, `RepositoryStatus`, `ProfileSummary`) live in `core`. `detection`, `profiles`, and `diagnostics` are pure siblings. |
| `desktop` ↔ `system-service` | Sharing D-Bus types by depending on the daemon crate. | Both depend on `onlyfox-ipc` only; neither binary depends on the other. |
| `ui` ↔ `renderer` ↔ `theme-engine` | Renderer calling GTK widgets or theme engine referencing UI/Firefox concepts. | Strict one-way chain: `theme-engine` → `renderer` → `ui`. Neither `theme-engine` nor `renderer` may import `gtk4`, `libadwaita`, or `onlyfox-core`. |
| `ui` ↔ `ipc` / `pkg-*` | Widgets triggering D-Bus calls or APT parses directly. | `ui` defines/consumes an abstract `DesktopServices` trait injected by `apps/desktop`. |

---

## 4. Crate Responsibility Matrix

| Package Name | Path | Layer | Process | Internal Deps | Owns | Explicitly Excludes |
| :--- | :--- | :---: | :--- | :--- | :--- | :--- |
| `onlyfox-core` | `crates/core` | 0 | Both | *(none)* | Domain types (`FirefoxChannel`, `InstallSource`, `Installation`, `RepositorySpec`, `SigningKeySpec`, `ProfileSummary`, `DiagnosticFinding`, `SourcePolicy`), typed errors, `ProcessRunner`, `PackageBackend`, `RepositoryBackend`, `DistroInfo` | GTK, D-Bus, concrete APT/Snap/Flatpak logic, filesystem writes to `/etc` |
| `onlyfox-theme-engine` | `crates/theme-engine` | 0 | Desktop | *(none)* | Theme schema (TOML/JSON), token palette, light/dark/system resolution, WCAG contrast validation, `ResolvedTheme` IR | `onlyfox-core`, Firefox logic, GTK/libadwaita, rendering output |
| `onlyfox-ipc` | `crates/ipc` | 0 | Both | *(none)* | D-Bus bus/object/interface constants, versioned wire DTOs, structured D-Bus error enum, `zbus` proxy & server interface trait | Business logic, Polkit policy evaluation, `apt-get`, UI |
| `onlyfox-renderer` | `crates/renderer` | 1 | Desktop | `theme-engine` | Pure compilation of `ResolvedTheme` into GTK CSS text (string/IR), optional renderer-agnostic scene/SVG diagram builders (e.g., install topology, status badges) | `gtk4`, `libadwaita`, `cairo`, `onlyfox-core`, Firefox logic, custom GPU/widget engine |
| `onlyfox-pkg-apt` | `crates/package-managers/apt` | 1 | Both | `core` | APT/dpkg query parsing, deb822 `.sources`/`.list` read & atomic write, Mozilla APT repo & OpenPGP keyring management, `/etc/apt/preferences.d/` pinning, structured `apt-get` execution | Snap, Flatpak, Polkit, D-Bus, GUI, arbitrary shell commands |
| `onlyfox-pkg-snap` | `crates/package-managers/snap` | 1 | Desktop | `core` | `snap` CLI / installed-snap inspection, Ubuntu transitional `firefox` deb detection, channel mapping | Root daemon mutations (initially read-only), APT, Flatpak, GUI |
| `onlyfox-pkg-flatpak` | `crates/package-managers/flatpak` | 1 | Desktop | `core` | `flatpak` inspection for `org.mozilla.firefox` (system & user remotes, version, runtime) | Root daemon mutations (initially read-only), APT, Snap, GUI |
| `onlyfox-profiles` | `crates/profiles` | 1 | Desktop | `core` | `profiles.ini` / `installs.ini` parsing across native/Snap/Flatpak, lockfile & running-process detection, size/metadata inspection, checksummed archive backup, copy-first migration with verification | Running as root, automatic deletion/modification of source profiles, GUI |
| `onlyfox-diagnostics` | `crates/diagnostics` | 1 | Desktop | `core` | Pure diagnostic rules (conflicting installs, Snap shadowing, missing/expired/misplaced Mozilla key, broken `.sources`, APT pin priority mismatch, locked profiles) returning `Vec<DiagnosticFinding>` | Direct OS mutations, D-Bus, GTK, executing subprocesses |
| `onlyfox-detection` | `crates/detection` | 2 | Desktop | `core`, `pkg-apt`, `pkg-snap`, `pkg-flatpak` | Orchestrates read-only probes across package backends + manual tarball/desktop-entry scan; detects binary shadowing (e.g., `/usr/bin/firefox` resolution) | Mutations, profile parsing, diagnostics rules, GUI |
| `onlyfox-ui` | `crates/ui` | 2 | Desktop | `core`, `theme-engine`, `renderer` | GTK4 + libadwaita views (Installations, Sources & Policies, Profiles, Diagnostics), view state, GTK CSS/theme adapter applying `onlyfox-renderer` output | `zbus`, `apt-get`, `pkg-*`, direct profile backup I/O, root checks |
| `onlyfox-desktop` | `apps/desktop` | 3 | Desktop | `core`, `ipc`, `detection`, `profiles`, `diagnostics`, `theme-engine`, `renderer`, `ui` | Unprivileged binary entrypoint, tracing setup, `/etc/os-release` dispatch, `StdProcessRunner`, `DesktopServices` impl bridging local read-only crates + `onlyfox-ipc` proxy to `onlyfox-ui` | Privileged `/etc` writes, `apt-get` mutation, running as root |
| `onlyfox-daemon` | `apps/system-service` | 3 | Daemon | `core`, `ipc`, `pkg-apt` | Privileged systemd/D-Bus service, Polkit authorization gate on every mutating call, strict input allow-list validation, atomic writes with backup/rollback, structured audit logging | GTK, libadwaita, `theme-engine`, `renderer`, `ui`, `profiles`, arbitrary commands |

---

## 5. Process & Boundary Separation

### Desktop Process (`onlyfox-desktop`, unprivileged)
- Runs strictly as the logged-in user; displays an explicit error/refusal if mistakenly launched as `uid 0` unless an explicit diagnostic override is ever approved (none planned).
- Owns **all** presentation (`ui`, `theme-engine`, `renderer`), **all** read-only inspection (`detection`, `diagnostics`), and **all** user-profile operations (`profiles`).
- Keeping `profiles` inside the unprivileged desktop process avoids confused-deputy and symlink-traversal attacks from a root daemon touching `~/.mozilla/firefox`.
- Requests privileged system mutations solely through `onlyfox-ipc` D-Bus methods.

### System Daemon (`onlyfox-daemon`, privileged)
- Runs via systemd D-Bus activation with strict sandboxing directives (e.g., `NoNewPrivileges=true` where compatible with `apt`/`dpkg`, `PrivateTmp=true`, `ProtectHome=true`, `ProtectSystem=strict` with explicit `ReadWritePaths` for `/etc/apt`, `/etc/apt/keyrings`, `/var/lib/apt`, `/var/lib/dpkg`, `/var/cache/apt`, and `/var/lib/onlyfox`).
- **Every mutating D-Bus method** performs:
  1. Caller identification via D-Bus unique bus name (`sender`).
  2. Polkit authorization check (`org.freedesktop.PolicyKit1.Authority.CheckAuthorization`) for the specific action ID (e.g., `org.onlyfox.ManageRepository`, `org.onlyfox.ManagePackages`, `org.onlyfox.ManagePolicies`).
  3. Strict typed input validation against allow-lists (no caller-supplied paths, URLs, shell strings, or arbitrary package names—only `FirefoxChannel`, predefined Mozilla repo variants, and validated policy enums).
  4. Atomic file writes (temp file + `fsync` + backup copy + rename) and rollback on APT config validation failure.
  5. Audit logging via `tracing` (action ID, caller UID/bus name, outcome, never secrets).

### Layer Boundaries: UI vs. Business Logic vs. System Ops vs. Rendering
- **Theme Engine:** Pure data transformation (`manifest bytes` → `ResolvedTheme`). Zero I/O side effects, zero Firefox types.
- **Renderer:** Pure projection (`ResolvedTheme` / `SceneSpec` → `StylesheetBundle` / `SvgDocument` or abstract draw commands). Zero GTK types.
- **UI (`onlyfox-ui`):** Owns GTK4/libadwaita widget tree and thin adapters that load `StylesheetBundle` into `gtk4::CssProvider`. Never imports `zbus`, `std::process::Command`, or `onlyfox-pkg-*`.
- **Business Logic (`core`, `diagnostics`, `profiles`, `detection`):** Deterministic, unit-testable Rust with injected `ProcessRunner` and explicit filesystem roots for tests.
- **System Operations (`pkg-apt` inside `onlyfox-daemon`):** Isolated behind `onlyfox-ipc` + Polkit; never accepts arbitrary command lines.

---

## 6. Proposed Directory Structure

```text
OnlyFox/
├── Cargo.toml                          # Workspace manifest, shared deps & lints
├── Cargo.lock                          # Committed lockfile for reproducible builds
├── rustfmt.toml                        # Formatting configuration
├── apps/
│   ├── desktop/                        # onlyfox-desktop (unprivileged binary)
│   │   ├── Cargo.toml
│   │   └── src/
│   │       ├── main.rs
│   │       └── services.rs             # Implements UI service trait (local + D-Bus)
│   └── system-service/                 # onlyfox-daemon (privileged D-Bus binary)
│       ├── Cargo.toml
│       └── src/
│           ├── main.rs
│           ├── polkit.rs               # Polkit authorization gate
│           ├── service.rs              # zbus D-Bus interface impl + validation
│           └── audit.rs                # Structured audit logging helpers
├── crates/
│   ├── core/                           # onlyfox-core
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── error.rs
│   │       ├── exec.rs                 # ProcessRunner trait + structured CommandSpec
│   │       ├── distro.rs               # DistroInfo (/etc/os-release) + DistroFamily
│   │       ├── installation.rs         # Installation, InstallSource, FirefoxChannel
│   │       ├── repository.rs           # RepositorySpec, SigningKeySpec, RepositoryBackend
│   │       ├── package.rs              # PackageBackend trait, OperationResult
│   │       ├── policy.rs               # SourcePolicy, PreferenceRule
│   │       ├── profile.rs              # ProfileSummary, ProfileLockState (shared DTOs)
│   │       └── diagnostic.rs           # DiagnosticFinding, Severity, RemediationId
│   ├── ipc/                            # onlyfox-ipc (versioned D-Bus contract)
│   │   └── src/
│   │       ├── lib.rs
│   │       ├── constants.rs            # Bus name, object path, interface, Polkit action IDs
│   │       ├── types.rs                # Wire DTOs (zvariant-compatible, serde)
│   │       ├── error.rs                # IpcError mapped cleanly to D-Bus errors
│   │       └── contract.rs             # zbus interface & proxy definition
│   ├── detection/                      # onlyfox-detection
│   ├── profiles/                       # onlyfox-profiles
│   ├── diagnostics/                    # onlyfox-diagnostics
│   ├── package-managers/
│   │   ├── apt/                        # onlyfox-pkg-apt (APT + Mozilla repo/key/pinning)
│   │   ├── snap/                       # onlyfox-pkg-snap (read-only initially)
│   │   └── flatpak/                    # onlyfox-pkg-flatpak (read-only initially)
│   ├── theme-engine/                   # onlyfox-theme-engine (no core, no GTK)
│   ├── renderer/                       # onlyfox-renderer (theme-engine only, no GTK)
│   └── ui/                             # onlyfox-ui (GTK4 + libadwaita)
├── data/
│   ├── applications/                   # org.onlyfox.Desktop.desktop
│   ├── dbus/                           # org.onlyfox.Daemon1.conf & .service
│   ├── icons/                          # Scalable app/status icons
│   ├── polkit/                         # org.onlyfox.policy
│   ├── systemd/                        # onlyfox-daemon.service
│   ├── themes/                         # Built-in theme manifests (TOML)
│   └── ui/                             # GTK UI blueprint/XML definitions (if used)
├── packaging/
│   └── debian/                         # Added in Phase 6 (control, rules, postinst, etc.)
├── scripts/                            # Supporting dev/check/packaging scripts only
├── tests/
│   └── fixtures/                       # Sample .sources, apt-cache policy, profiles.ini
└── docs/
    ├── constitution.md                 # Project constitution
    ├── architecture.md                 # Approved architecture doc
    ├── security.md                     # Privileged operations & threat model
    └── adr/                            # Architecture Decision Records
```

---

## 7. Key Interface Definitions

> The snippets below are **illustrative architectural contracts** for review (not compiled code yet). Exact derives and feature flags will be verified during implementation.

### 7.1 `onlyfox-core`: Structured Execution & Multi-Distro Traits

```rust
/// Structured, shell-free subprocess specification.
/// Implementations MUST execute `program` directly with `args` (no `/bin/sh -c`).
pub struct CommandSpec {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub env: Vec<(OsString, OsString)>,
    pub timeout: Duration,
}

pub struct CommandOutput {
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

pub trait ProcessRunner: Send + Sync {
    fn run(&self, spec: &CommandSpec) -> Result<CommandOutput, ExecError>;
}

/// Implemented by each package manager backend (APT, Snap, Flatpak; future DNF/Pacman).
pub trait PackageBackend: Send + Sync {
    fn source_kind(&self) -> InstallSource;
    fn detect_installations(&self) -> Result<Vec<Installation>, BackendError>;
}

/// Implemented by native mutable package backends (APT first; future DNF/Zypper).
pub trait MutablePackageBackend: PackageBackend {
    fn install(&self, channel: FirefoxChannel) -> Result<OperationReport, BackendError>;
    fn update(&self, channel: FirefoxChannel) -> Result<OperationReport, BackendError>;
    fn remove(&self, channel: FirefoxChannel) -> Result<OperationReport, BackendError>;
}

/// Implemented by distro repository managers (Mozilla APT deb822 + keyring on Ubuntu).
pub trait RepositoryBackend: Send + Sync {
    fn status(&self) -> Result<RepositoryStatus, BackendError>;
    fn configure_mozilla_repo(&self, channel: FirefoxChannel) -> Result<OperationReport, BackendError>;
    fn verify_signing_key(&self) -> Result<KeyVerification, BackendError>;
    fn refresh_signing_key(&self) -> Result<OperationReport, BackendError>;
    fn apply_source_policy(&self, policy: &SourcePolicy) -> Result<OperationReport, BackendError>;
}
```

### 7.2 `onlyfox-ipc`: Narrow, Allow-Listed D-Bus Contract

No arbitrary command strings, no caller-chosen file paths, no generic package names:

```rust
// Bus name:  org.onlyfox.SystemService1
// Object:    /org/onlyfox/SystemService1
// Interfaces (split by capability for auditable Polkit mapping):
//   - org.onlyfox.ServiceInfo1       (read-only metadata)
//   - org.onlyfox.MozillaRepository1 (Mozilla APT repo & signing key)
//   - org.onlyfox.SourcePolicy1      (package-source preferences & pinning)
//   - org.onlyfox.PackageManager1    (Firefox APT install/update/remove)

pub enum ChannelDto { Release, Beta, Esr, Nightly }
pub enum SourcePreferenceDto { PreferMozillaApt, PreferDistroDefault, NoPreference }

// Conceptual methods exposed over D-Bus (each mutating call checks Polkit first):
// org.onlyfox.ServiceInfo1:
//   - GetServiceInfo() -> ServiceInfoDto                                (read-only)
// org.onlyfox.MozillaRepository1:
//   - GetRepositoryStatus() -> RepositoryStatusDto                      (read-only)
//   - ConfigureMozillaRepository(channel: ChannelDto) -> OpReportDto    (Polkit: org.onlyfox.system.manage-mozilla-repository)
//   - RefreshMozillaSigningKey() -> OpReportDto                         (Polkit: org.onlyfox.system.manage-mozilla-repository)
// org.onlyfox.SourcePolicy1:
//   - ApplySourcePolicy(pref: SourcePreferenceDto) -> OpReportDto       (Polkit: org.onlyfox.system.manage-source-policy)
// org.onlyfox.PackageManager1:
//   - InstallFirefox(channel: ChannelDto) -> OpReportDto                (Polkit: org.onlyfox.system.manage-firefox-packages)
//   - UpdateFirefox(channel: ChannelDto) -> OpReportDto                 (Polkit: org.onlyfox.system.manage-firefox-packages)
//   - RemoveFirefox(channel: ChannelDto) -> OpReportDto                 (Polkit: org.onlyfox.system.manage-firefox-packages)
```

*(API stability note: `onlyfox-ipc` owns independent wire DTOs mapped to/from `onlyfox-core` types at the app boundary, ensuring internal domain refactors never accidentally break the D-Bus ABI.)*

### 7.3 `onlyfox-theme-engine` & `onlyfox-renderer`: Decoupled Visual Pipeline

```rust
// In onlyfox-theme-engine (ZERO deps on onlyfox-core or gtk4):
pub struct ThemeManifest { /* parsed TOML/JSON theme definition */ }
pub struct ResolvedTheme {
    pub id: String,
    pub variant: ThemeVariant, // Light | Dark
    pub palette: ColorPalette, // strongly typed RGBA/sRGB tokens
    pub metrics: LayoutMetrics, // spacing, radii, border widths
    pub typography: TypographyTokens,
}
pub trait ThemeResolver: Send + Sync {
    fn resolve(&self, manifest: &ThemeManifest, scheme: ColorScheme) -> Result<ResolvedTheme, ThemeError>;
}

// In onlyfox-renderer (depends ONLY on onlyfox-theme-engine; ZERO deps on gtk4 or onlyfox-core):
pub struct StylesheetBundle {
    pub gtk_css: String,       // pure CSS text, no gtk4 crate linkage
}
pub trait ThemeRenderer: Send + Sync {
    fn render_stylesheet(&self, theme: &ResolvedTheme) -> Result<StylesheetBundle, RenderError>;
}
```

### 7.4 `onlyfox-ui`: Transport-Agnostic Service Port

```rust
/// Injected into `onlyfox-ui` by `apps/desktop`.
/// Keeps GTK views completely decoupled from `zbus`, `detection`, and `profiles` internals.
pub trait DesktopServices: Send + Sync {
    fn scan_installations(&self) -> Result<Vec<Installation>, AppError>;
    fn scan_profiles(&self) -> Result<Vec<ProfileSummary>, AppError>;
    fn run_diagnostics(&self) -> Result<Vec<DiagnosticFinding>, AppError>;
    fn backup_profile(&self, id: &ProfileId, dest: &Path) -> Result<BackupReport, AppError>;
    fn migrate_profile(&self, req: &MigrationRequest) -> Result<MigrationReport, AppError>;

    // Delegated over D-Bus to `onlyfox-daemon` (triggers Polkit prompt when needed):
    fn configure_mozilla_repo(&self, channel: FirefoxChannel) -> Result<OperationReport, AppError>;
    fn apply_source_policy(&self, policy: &SourcePolicy) -> Result<OperationReport, AppError>;
    fn install_firefox(&self, channel: FirefoxChannel) -> Result<OperationReport, AppError>;
    fn update_firefox(&self, channel: FirefoxChannel) -> Result<OperationReport, AppError>;
    fn remove_firefox(&self, channel: FirefoxChannel) -> Result<OperationReport, AppError>;
}
```

*(Note: Long-running and IPC operations in the GUI execute on a dedicated background worker thread using `zbus::blocking` behind bounded channels, marshalling results back onto GLib's main context—no Tokio runtime is linked into `onlyfox-desktop`.)*

---

## 8. Multi-Distro Extensibility Strategy

Adding a new Linux distribution (e.g., Fedora or Arch) later requires **zero changes** to `onlyfox-core`, `onlyfox-ipc`, `onlyfox-profiles`, `onlyfox-diagnostics`, `onlyfox-theme-engine`, `onlyfox-renderer`, or `onlyfox-ui`:

1. Read `/etc/os-release` in `onlyfox-core::distro::DistroInfo` (`id`, `id_like`, `version_id`).
2. Add a focused backend crate (e.g., `crates/package-managers/dnf` implementing `MutablePackageBackend` and `RepositoryBackend`).
3. Extend `onlyfox-detection` to probe the new backend when present on that distro.
4. Register the backend in the composition roots (`apps/desktop` and `apps/system-service`) via a static `match` on `DistroFamily`—no dynamic plugin loader needed.
5. Add distro-specific packaging metadata under `packaging/` (e.g., `packaging/rpm/`).

---

## 9. Initial Technical Dependency Recommendations

Versions below were verified against **crates.io** and the local **Ubuntu 26.10** APT cache on 2026-12-19. Exact feature flags (especially `gtk4`/`libadwaita` API version features matching GTK `4.24` / libadwaita `1.10`, and `zbus`/`zbus_polkit` compatibility) will be verified before writing `Cargo.toml`.

| Purpose | Recommended Crate | Verified Version | Used In | Notes |
| :--- | :--- | :--- | :--- | :--- |
| Typed library errors | `thiserror` | `2.0.21` | All library crates | Clean, zero-runtime-overhead error enums. |
| Serialization | `serde` | `1.0.230` | `core`, `ipc`, `theme-engine`, `profiles` | For wire types, theme manifests, backup manifests. |
| D-Bus IPC | `zbus` | `6.7.0` | `ipc`, `desktop`, `system-service` | Pure Rust (avoids `libdbus-1-dev` C linkage). |
| Polkit authorization | `zbus_polkit` | `7.1.0` | `system-service` | **Compat note:** `zbus_polkit 7.1.0` targets `zbus 5` while latest `zbus` is `6.7.0`. In Phase 4, either align on `zbus 5` or call `org.freedesktop.PolicyKit1.Authority` directly over `zbus 6` to avoid duplicate `zbus` majors. |
| Async runtime (daemon) | `tokio` | `1.54.2` | `system-service` only | Minimal feature set (`rt`, `macros`, `process`, `signal`, `fs`). Not linked into `onlyfox-desktop`. |
| Structured logging | `tracing` (+ `tracing-subscriber`) | `0.1.45` | `desktop`, `system-service` | Structured audit trails in daemon. |
| GTK4 bindings | `gtk4` | `0.11.5` | `ui`, `desktop` | Requires `libgtk-4-dev` (`4.24.1+ds-1` on Ubuntu 26.10). |
| libadwaita bindings | `libadwaita` | `0.9.2` | `ui`, `desktop` | Requires `libadwaita-1-dev` (`1.10.0-0ubuntu2` on Ubuntu 26.10). |
| Theme parsing | `toml` | `1.2.3+spec-1.1.0` | `theme-engine` | Human-editable theme definitions under `data/themes/`. |
| INI parsing (`profiles.ini`) | Custom strict parser in `profiles` (or verified crate) | *(decide in Phase 2)* | `profiles` | Firefox INI rules are small and specific; a strict parser avoids losing case/comments/encoding edge cases. |
| Backup integrity & archives | `sha2`, `tar`, `flate2`/`zstd` | *(verify in Phase 2)* | `profiles` | Checksummed, recoverable profile backups. |
| Testing | `tempfile` (dev-dep) | `3.27.0` | Tests across crates | Safe isolated temp dirs for file/backup/APT tests. |

**Host prerequisites (Phase 5 only):** `libgtk-4-dev` and `libadwaita-1-dev` are currently not installed on this Ubuntu 26.10 machine. Phases 0–4 require no GTK headers.

---

## 10. Architecture Decision Records (ADRs)

### ADR-001: Modular Monolith with Two Static Binaries (No Per-Component Shared Libraries)
- **Context:** Constitution requires modular separation, minimal dynamic linking, and separate unprivileged/privileged processes.
- **Decision:** Single Cargo workspace producing two binaries (`onlyfox-desktop`, `onlyfox-daemon`). All internal crates are Rust `rlib` dependencies statically linked into their respective binaries.
- **Consequences:** Simple deployment via one `.deb` package, zero internal ABI versioning churn, minimal daemon binary footprint.

### ADR-002: Eliminate `common`, Defer `repositories` and `policies`, Add `ipc`
- **Context:** The initial proposal included `common`, `repositories`, and `policies`, and omitted an IPC crate.
- **Decision:** Drop `common` (merge domain contracts into `onlyfox-core`), defer `repositories` and `policies` as standalone crates until a second native distro backend warrants extraction, and add `onlyfox-ipc` as the explicit D-Bus wire boundary.
- **Consequences:** Avoids empty/ambiguous crates and enforces a clean ABI boundary between desktop and daemon.

### ADR-003: Strict Separation of `theme-engine` and `renderer` from Core and GTK
- **Context:** Theme engine must not depend on Firefox business logic; renderer must not tightly couple to GTK.
- **Decision:** `onlyfox-theme-engine` has zero internal dependencies; `onlyfox-renderer` depends solely on `onlyfox-theme-engine` and emits pure target representations (CSS text, optional scene/SVG primitives). `onlyfox-ui` acts as the thin GTK4 adapter.
- **Consequences:** Themes and rendering logic can be unit-tested headlessly without GTK headers or domain fixtures, and future frontends could reuse both crates unchanged.

### ADR-004: Independent Wire DTOs in `onlyfox-ipc`
- **Context:** Privileged D-Bus APIs must stay narrow, allow-listed, and stable across internal refactors.
- **Decision:** Define versioned D-Bus DTOs inside `onlyfox-ipc` rather than deriving `zvariant` across all `onlyfox-core` models. Convert explicitly in `apps/desktop` and `apps/system-service`.
- **Consequences:** Minor mapping boilerplate in exchange for a rock-solid security and ABI boundary.

### ADR-005: Unprivileged Profile Management
- **Context:** Root daemons operating inside user home directories risk symlink/TOCTOU/confused-deputy vulnerabilities.
- **Decision:** All profile discovery, inspection, backup, and migration live exclusively in `onlyfox-profiles` and run inside the unprivileged `onlyfox-desktop` process, using copy-first non-destructive semantics and checksum verification.
- **Consequences:** Eliminates an entire class of privilege-escalation bugs and protects user profile data by construction.

### ADR-006: Shell-Free Structured Process Execution (`ProcessRunner`)
- **Context:** Constitution forbids shell command string interpolation and requires structured args with automated tests.
- **Decision:** Define `CommandSpec` + `ProcessRunner` in `onlyfox-core::exec`. Production passes `OsString` slices directly to `Command::new`; tests inject fake runners returning fixture outputs.
- **Consequences:** Prevents command injection by design and enables comprehensive unit tests without root or mutating the host.

### ADR-007: Pure-Rust D-Bus (`zbus`) and Allow-Listed Polkit Actions
- **Context:** Avoid unnecessary C linkage (`libdbus-1-dev`) and enforce least privilege on every daemon mutation.
- **Decision:** Use `zbus` over the system bus with per-operation Polkit actions (`ManageRepository`, `ManagePolicies`, `ManagePackages`). Verify `zbus_polkit` major-version alignment with `zbus` before pinning.
- **Consequences:** Self-contained Rust IPC stack with explicit, auditable authorization gates on every privileged method.

### ADR-008: Deferred Dynamic Plugin System
- **Context:** Constitution forbids implicit admin privileges for plugins and premature abstractions.
- **Decision:** Do not build a plugin loader or runtime extension API in the initial architecture. Multi-distro support uses compile-time traits selected via `/etc/os-release`.
- **Consequences:** Keeps the TCB small and avoids speculative complexity until concrete extensibility requirements exist.

### ADR-009: GLib Main Context + Dedicated Worker Thread (`zbus::blocking`) in Desktop
- **Context:** The desktop app must remain responsive and strictly preserve GTK4's single-threaded main loop invariant without introducing unnecessary runtime complexity.
- **Decision:** `onlyfox-desktop` uses a dedicated worker thread with `zbus::blocking` behind bounded channels and dispatches results back to GLib's main context. No Tokio runtime is linked into `onlyfox-desktop`.
- **Consequences:** Eliminates cross-executor hazards, shrinks the desktop dependency/attack surface, provides natural backpressure, and serializes privileged requests to prevent overlapping Polkit prompts.

---

## 11. Approved Decisions Log

1. **Crate trimming:** Approved — `common` dropped, `repositories` and `policies` deferred, `ipc` added.
2. **Scoped `onlyfox-renderer`:** Confirmed for initial revisions (pure stylesheet/token compilation + optional backend-agnostic SVG/scene descriptors). Will be revisited in future revisions if requirements expand.
3. **Read-only Snap/Flatpak initially:** Approved — privileged mutations are scoped strictly to Mozilla APT repo, keys, pinning, and APT Firefox packages.
4. **D-Bus & Polkit identifiers:** Refined for specificity — bus name `org.onlyfox.SystemService1`, object path `/org/onlyfox/SystemService1`, capability-scoped interfaces (`org.onlyfox.ServiceInfo1`, `org.onlyfox.MozillaRepository1`, `org.onlyfox.SourcePolicy1`, `org.onlyfox.PackageManager1`), desktop ID `org.onlyfox.Desktop`, and Polkit actions `org.onlyfox.system.manage-mozilla-repository`, `org.onlyfox.system.manage-source-policy`, and `org.onlyfox.system.manage-firefox-packages`.
5. **Desktop async bridge:** Decided in favor of security and stability — GLib main context + dedicated worker thread with `zbus::blocking` and bounded channels (no Tokio in `onlyfox-desktop`).
