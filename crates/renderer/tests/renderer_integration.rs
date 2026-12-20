//! Integration tests for `onlyfox-renderer` using the minimal reference theme.

use std::path::Path;

use onlyfox_renderer::{
    CompositorBackdropBackend, GtkCssRenderer, NullCompositorBackdrop, RenderingBackend,
};
use onlyfox_theme_engine::{
    Capability, ColorSchemePreference, EffectFallback, ResolvedVariant, parse_manifest_file,
    resolve_theme,
};

#[test]
fn gtk_css_renderer_compiles_reference_theme_and_degrades_compositor_blur()
-> Result<(), Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/themes/onlyfox-reference/theme.toml");
    let manifest = parse_manifest_file(&path)?;

    let renderer = GtkCssRenderer::new();
    let caps = renderer.capabilities();
    assert!(caps.supports(Capability::GtkCss));
    assert!(caps.supports(Capability::Gradients));
    assert!(!caps.supports(Capability::CompositorBackgroundBlur));
    assert!(!caps.supports(Capability::CustomGpuShaders));
    assert!(!caps.supports(Capability::LocalBlur));

    let resolved = resolve_theme(&manifest, ColorSchemePreference::Dark, true, &caps)?;
    assert_eq!(resolved.variant, ResolvedVariant::Dark);

    let output = renderer.render(&resolved)?;
    assert_eq!(output.backend_id, "gtk-css");
    assert_eq!(output.theme_id, "onlyfox-reference");
    assert!(output.gtk_css.contains("@define-color accent_bg_color"));
    assert!(output.gtk_css.contains(".onlyfox-badge"));
    assert!(output.gtk_css.contains(".onlyfox-card"));
    assert!(output.gtk_css.contains("linear-gradient("));
    assert!(output.gtk_css.contains("box-shadow:"));

    assert_eq!(output.degraded_effects.len(), 1);
    assert_eq!(
        output.degraded_effects[0].capability,
        Capability::CompositorBackgroundBlur
    );
    assert_eq!(
        output.degraded_effects[0].fallback,
        EffectFallback::SolidSurface
    );
    assert!(!output.warnings.is_empty());

    let null_compositor = NullCompositorBackdrop;
    assert!(!null_compositor.is_available());
    assert_eq!(null_compositor.protocol_name(), "none");
    Ok(())
}

#[test]
fn glass_themes_validate_cleanly_and_emit_css_rim_highlights()
-> Result<(), Box<dyn std::error::Error>> {
    use onlyfox_theme_engine::validate_manifest;

    let renderer = GtkCssRenderer::new();
    let caps = renderer.capabilities();

    for (dir_name, expected_id) in [("glacier", "glacier"), ("aurora", "aurora")] {
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(format!("../../data/themes/{dir_name}/theme.toml"));
        let manifest = parse_manifest_file(&path)?;
        assert_eq!(manifest.metadata.id, expected_id);

        let report = validate_manifest(&manifest, path.parent());
        assert!(report.is_valid(), "{dir_name} errors: {:?}", report.errors);
        assert!(
            report.warnings.is_empty(),
            "{dir_name} contrast/validation warnings: {:?}",
            report.warnings
        );

        for (pref, sys_dark, expected_variant) in [
            (ColorSchemePreference::Light, false, ResolvedVariant::Light),
            (ColorSchemePreference::Dark, true, ResolvedVariant::Dark),
        ] {
            let resolved = resolve_theme(&manifest, pref, sys_dark, &caps)?;
            assert_eq!(resolved.variant, expected_variant);

            let output = renderer.render(&resolved)?;
            assert!(output.gtk_css.contains("inset 0 1px 0 rgba(255, 255, 255,"));
            assert!(
                output
                    .gtk_css
                    .contains("inset 0 -1px 0 rgba(255, 255, 255,")
            );
            assert!(output.gtk_css.contains("window.background"));
            assert!(output.gtk_css.contains("list.boxed-list"));
            assert!(
                output
                    .degraded_effects
                    .iter()
                    .any(|d| d.capability == Capability::CompositorBackgroundBlur)
            );
            assert!(
                output
                    .degraded_effects
                    .iter()
                    .any(|d| d.capability == Capability::RefractionDistortion)
            );
            assert!(
                output
                    .degraded_effects
                    .iter()
                    .any(|d| d.capability == Capability::Noise)
            );
        }
    }
    Ok(())
}
