# OnlyFox Rendering Backend Architecture

> **Target Platform Evaluated:** Ubuntu 26.10 (`libgtk-4-1 4.24.1+ds-1`, `gsk4 0.11.5`, `libadwaita-1-0 1.10.0-0ubuntu2`, Wayland session)  
> **Core Principle:** Least-complicated architecture that stays strictly decoupled from UI pages and `onlyfox-core`, honestly distinguishing what is natively supported from what is platform-dependent.

---

## 1. Technical Evaluation of Rendering Options

| Approach | Capabilities | Trade-offs & Verdict |
| :--- | :--- | :--- |
| **GTK CSS (`gtk4::CssProvider`)** | Palettes, semantic `@define-color`, linear/radial gradients, opacity, borders, box shadows, color tinting. | **Selected as primary baseline (`GtkCssRenderer`).** Zero extra GPU allocations, full accessibility/high-contrast compatibility, works across every GTK4 backend (`ngl`, `vulkan`, `cairo`). |
| **Native GSK4 Render Nodes (`gsk4::*Node` via `gtk4::Snapshot`)** | Application-local blur (`GskBlurNode`), color matrix (`GskColorMatrixNode`), blend modes (`GskBlendNode`), linear/radial/conic gradients, repeated cached `gdk::MemoryTexture` noise tiles, shadows. | **Selected as secondary optional planner (`GskSceneRenderer` + `onlyfox-ui::gsk_adapter`).** Fully compatible with GTK4's modern `ngl` and `vulkan` renderers without extra GPU context management. |
| **`GskGLShader` / `GskGLShaderNode`** | Custom GLSL fragment shaders directly inside the GTK snapshot tree. | **Rejected.** Officially **deprecated since GTK 4.16** (verified in `gsk4 0.11.5` bindings) and unsupported on GTK's unified `ngl`/`vulkan` renderers. |
| **Dedicated GPU Surface (`GtkGLArea` / `wgpu`)** | Custom GLSL/WGSL shaders for refraction, lens distortion, chromatic aberration, animated shaders. | **Deferred as optional future backend.** Adds shader compilation lifecycle, GPU context loss handling, and texture copy overhead; only justified for an explicit custom surface widget, never for normal libadwaita lists/settings pages. |
| **Wayland Compositor Backdrop Blur** | Live desktop blur *behind* a translucent window. | **Not implemented / not claimed.** Verified no compositor blur protocol XML exists under `/usr/share/wayland-protocols/` on this Ubuntu 26.10 host. Encapsulated behind `CompositorBackdropBackend` with `NullCompositorBackdrop` returning `is_available() == false`. |

---

## 2. What Is Genuinely Supported vs. Platform-Dependent

| Effect | `GtkCssRenderer` (Layer 1) | `GskSceneRenderer` + `gsk_adapter` (Layer 2, local only) | Dedicated GPU Backend (future) | Live Desktop Backdrop (Wayland) |
| :--- | :---: | :---: | :---: | :---: |
| Palettes, opacity, borders, shadows | **Yes** | **Yes** | Optional | N/A |
| Linear / radial gradients | **Yes** | **Yes** (+ conic) | Optional | N/A |
| Color tinting | **Yes** (alpha fill) | **Yes** (`GskBlendMode`) | Optional | N/A |
| Gaussian blur (window-local) | Degraded | **Yes** (`GskBlurNode`) | Optional | **No** (local only) |
| Box blur approximation | Degraded | Planned (`GskBlurNode` fallback) | Optional | **No** (local only) |
| Noise / film grain overlay | Degraded | **Yes** (cached `MemoryTexture` tile) | Optional | N/A |
| Lighting / specular highlight | Degraded | **Yes** (linear highlight gradient) | Optional | N/A |
| Color matrix (brightness/contrast/sat) | Degraded | **Yes** (`GskColorMatrixNode`) | Optional | N/A |
| Refraction | Degraded | Degraded | **Yes** (unimplemented) | **No** |
| Distortion (barrel/pincushion/wave) | Degraded | Degraded | **Yes** (unimplemented) | **No** |
| Chromatic aberration | Degraded | Degraded | **Yes** (unimplemented) | **No** |
| **Live blur behind window** | **No** (degraded) | **No** (degraded) | **No** | **Requires compositor protocol** |

> **Important:** Application-local rendering (GTK CSS, GSK nodes, `GtkGLArea`, or `wgpu`) **cannot** sample arbitrary desktop pixels behind a Wayland window. OnlyFox never claims live desktop background blur unless an actual compositor protocol is implemented and tested.

---

## 3. Composable Effect Pipeline & Module Layout

- `onlyfox-renderer` (`crates/renderer/`, depends **only** on `onlyfox-theme-engine` + `thiserror`, zero `gtk4`/`gsk4`):
  - `pipeline.rs`: `RenderEffect`, `PipelineStage`, `EffectPipeline`, `CompiledPipeline` — explicit ordering, enable/disable switches, parameter validation, hard anti-DoS limits (`MAX_PIPELINE_STAGES = 32`, `MAX_GRADIENT_STOPS = 16`), capability evaluation, and FNV-1a fingerprinting for caching.
  - `quality.rs`: `QualityProfile` (`Full`, `ReducedEffects`, `LowPerformance`).
  - `noise.rs`: Deterministic, bounded (`MAX_NOISE_TILE_SIZE = 256`) procedural RGBA noise tile generator.
  - `cache.rs`: Bounded `RenderCache` caching compiled `RenderOutput`s and `NoiseTile`s with `stats()` and `clear()`.
  - `css.rs`: `GtkCssRenderer` with `render_cached(...)`.
  - `gsk_plan.rs`: `GskSceneRenderer` emitting toolkit-agnostic `GskScenePlan` / `GskNodeOp` values.
  - `compositor.rs`: `CompositorBackdropBackend` trait + `NullCompositorBackdrop`.
- `onlyfox-ui` (`crates/ui/`):
  - `theme_adapter.rs`: Holds `RenderCache` + `QualityProfile`, reuses cached CSS outputs, applies via a single `gtk4::CssProvider`.
  - `gsk_adapter.rs`: Thin `gtk4::Snapshot` executor + `GskTextureCache` (uploads each `NoiseTile` once to `gdk::MemoryTexture` and exposes `clear()`).

## 4. Performance & Security Safeguards

- **No per-frame shader recompilation or texture uploads:** Outputs and noise tiles are cached by content/key fingerprint and freed via `clear()`.
- **Bounded untrusted inputs:** All floats must be finite and clamped within documented bounds; stage count (32), gradient stops (16), and noise tile dimensions (256×256) are strictly capped.
- **No executable code:** Theme definitions are pure declarative data; no scripts, dynamic libraries, or arbitrary GLSL/WGSL shader strings are executed.
- **Non-blocking main thread:** CSS generation and small bounded tile generation stay minimal and cached; future heavy asset decoding belongs on a background worker thread.
- **Reduced-effects / low-performance modes:** `QualityProfile::ReducedEffects` disables heavy GPU-class effects and caps blur radius at 16px; `QualityProfile::LowPerformance` keeps only zero-overhead CSS palettes/gradients/tints.
