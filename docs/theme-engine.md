# OnlyFox Scalable Theme Engine

> **Status:** Implemented (schema v1) with one minimal reference theme (`onlyfox-reference`).  
> This subsystem is completely independent of Firefox business logic.

## Architectural Separation

```text
theme.toml + static assets
        │
        ▼
onlyfox-theme-engine   (zero deps on onlyfox-core or GTK4)
  ├── schema.rs        — versioned declarative manifest types
  ├── parser.rs        — strict TOML parser (`deny_unknown_fields`)
  ├── validation.rs    — schema/API compatibility, color/contrast, bounds, safe paths
  ├── color.rs         — strongly typed sRGB RGBA & WCAG 2.1 contrast calculation
  ├── capability.rs    — 3-layer capability model (CSS / local / compositor)
  ├── discovery.rs     — multi-root discovery with precedence & diagnostics
  ├── resources.rs     — read-only asset loading, symlink-escape defense, unloading
  ├── persistence.rs   — atomic TOML persistence interface
  ├── resolved.rs      — immutable ResolvedTheme IR (light/dark/system resolution)
  └── manager.rs       — lifecycle manager with automatic graceful fallback
        │
        ▼
onlyfox-renderer       (depends ONLY on onlyfox-theme-engine; zero GTK4)
  ├── backend.rs       — RenderingBackend trait
  ├── effects.rs       — effect planning & graceful degradation
  ├── output.rs        — toolkit-agnostic RenderOutput
  ├── css.rs           — pure GTK4/libadwaita CSS compiler (`GtkCssRenderer`)
  └── compositor.rs    — optional CompositorBackdropBackend contract + NullCompositorBackdrop
        │
        ▼
onlyfox-ui::theme_adapter   (thin GTK4/libadwaita adapter)
  └── owns a single replaceable `gtk4::CssProvider` + updates `adw::StyleManager`
```

Individual UI pages (`overview`, `installations`, `profiles`, etc.) never parse
theme files, read CSS, or inspect theme internals.

## Critical Distinction: CSS vs. Local Rendering vs. Compositor Blur

| Layer | Capabilities | Scope & Wayland Constraint |
| :--- | :--- | :--- |
| **1. GTK CSS styling** | `gtk_css`, `palettes`, `gradients`, `surface_opacity`, `borders`, `shadows` | Portable across GTK4/libadwaita backends. |
| **2. Application-local rendering** | `local_blur`, `noise`, `refraction_distortion`, `color_adjustments`, `custom_gpu_shaders` | Operates **only** on pixels/textures owned by this application window. Cannot sample arbitrary desktop content behind a Wayland window. |
| **3. Compositor-provided effects** | `compositor_background_blur` | Requires explicit compositor protocol support via `CompositorBackdropBackend`. Never mandatory. |

When a theme requests an unsupported effect, `evaluate_effects` / `plan_effects`
emits an explicit `DegradedEffect` record and applies the theme's declared fallback
(`disable`, `solid_surface`, or `translucent_tint`).

## Schema v1 (`theme.toml`)

See [`data/themes/onlyfox-reference/theme.toml`](../data/themes/onlyfox-reference/theme.toml)
for a complete working example. Key sections:

- `[metadata]` — `id` (`[a-z0-9][a-z0-9._-]{0,63}`), `name`, `version`, optional `description`/`author`/`license`.
- `[compatibility]` — `schema_version = 1`, `min_engine_api = 1`, optional `max_engine_api`.
- `[metrics]` — `card_radius_px`, `badge_radius_px`, `spacing_px`.
- `[variants]` — `default_variant` (`"light"` | `"dark"`), `[variants.light]`, `[variants.dark]` (at least one required).
  - `.palette` — semantic hex colors (`#RGB`, `#RGBA`, `#RRGGBB`, `#RRGGBBAA`).
  - `.surfaces` — `window_opacity`, `card_opacity`, optional `.accent_gradient` (`linear`/`radial`, ascending stops).
  - `.borders` — `width_px`, optional `color`.
  - `.shadows` — `enabled`, `offset_y_px`, `blur_px`, optional `color`.
- `[effects]` — optional `blur` (`local_surface` | `compositor_background`), `noise`, `refraction`, `color_adjustments`, `custom_shader` (declarative allow-listed shader metadata only).
- `[resources]` — static asset entries (`image`, `font`, `stylesheet`) referenced by relative POSIX paths.

## Discovery & Precedence

Search roots (lowest → highest precedence; later overrides earlier for matching IDs):

1. `Embedded` — compiled-in `onlyfox-reference` fallback guaranteeing startup even if disk themes are absent or corrupt.
2. `BuiltIn` — packaged themes directory (`data/themes` in dev builds).
3. `System` — `/usr/share/onlyfox/themes`.
4. `User` — `$XDG_DATA_HOME/onlyfox/themes`.

Selection state persists atomically to `$XDG_CONFIG_HOME/onlyfox/theme.toml`
(temp file → `sync_all` → `rename`).

## Security Invariants

- **Pure data only:** no executable scripts, plugins, or dynamic shared libraries in theme packages.
- **Strict deserialization:** `#[serde(deny_unknown_fields)]` rejects unexpected keys.
- **Path traversal & symlink-escape defense:** relative POSIX paths only, canonical containment verified inside the theme directory.
- **Resource size ceiling:** `DEFAULT_MAX_RESOURCE_BYTES` (4 MiB per resource).
- **Graceful fallback:** missing, corrupt, incompatible, or failed themes never prevent the application from starting.

## Error-Handling Strategy

- `onlyfox-theme-engine` returns strongly typed `ThemeError` variants (`Io`, `Parse`, `Validation`, `Incompatible`, `NotFound`, `UnsafeResourcePath`, `ResourceMissing`, `ResourceTooLarge`, `Persistence`, `FallbackFailed`).
- `onlyfox-renderer` returns strongly typed `RenderError` variants (`InvalidParameter`, `UnsupportedCapability`).
- Discovery records skipped themes in `DiscoveryDiagnostic` rather than failing the scan.
- Activation records fallback and capability degradation messages inside `ActivationOutcome` / `RenderOutput`.
