//! Integration tests for the composable effect pipeline, caching, noise tiles,
//! quality profiles, parameter validation, and GSK4 scene planner.

use std::path::Path;

use onlyfox_renderer::{
    BlurTarget, BlurTechnique, DistortionKind, EffectPipeline, GradientGeometry, GskNodeOp,
    GskSceneRenderer, GtkCssRenderer, MAX_NOISE_TILE_SIZE, MAX_PIPELINE_STAGES, NoiseAlgorithm,
    NoiseTileKey, PipelineGradientStop, PipelineStage, QualityProfile, RenderCache, RenderEffect,
    RenderError, RenderingBackend, TintBlendMode, generate_noise_tile,
};
use onlyfox_theme_engine::{
    Capability, Color, ColorSchemePreference, EffectFallback, parse_manifest_file, resolve_theme,
};

fn load_reference_resolved(
    caps: &onlyfox_theme_engine::BackendCapabilities,
) -> Result<onlyfox_theme_engine::ResolvedTheme, Box<dyn std::error::Error>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../data/themes/onlyfox-reference/theme.toml");
    let manifest = parse_manifest_file(&path)?;
    Ok(resolve_theme(
        &manifest,
        ColorSchemePreference::Dark,
        true,
        caps,
    )?)
}

fn full_sample_pipeline() -> Result<EffectPipeline, RenderError> {
    EffectPipeline::from_stages(vec![
        PipelineStage {
            id: "local-blur".to_owned(),
            enabled: true,
            effect: RenderEffect::Blur {
                technique: BlurTechnique::Gaussian,
                target: BlurTarget::LocalSurface,
                radius_px: 32.0,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "tint".to_owned(),
            enabled: true,
            effect: RenderEffect::ColorTint {
                color: Color::rgb(40, 100, 200),
                strength: 0.25,
                blend_mode: TintBlendMode::Multiply,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "grad".to_owned(),
            enabled: true,
            effect: RenderEffect::Gradient {
                geometry: GradientGeometry::Conic,
                angle_deg: 45.0,
                stops: vec![
                    PipelineGradientStop {
                        position: 0.0,
                        color: Color::rgb(255, 0, 0),
                    },
                    PipelineGradientStop {
                        position: 1.0,
                        color: Color::rgb(0, 0, 255),
                    },
                ],
                opacity: 0.5,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "grain".to_owned(),
            enabled: true,
            effect: RenderEffect::Noise {
                algorithm: NoiseAlgorithm::BlueNoiseApprox,
                intensity: 0.08,
                grain_size_px: 1.0,
                seed: 42,
                monochrome: true,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "lighting".to_owned(),
            enabled: true,
            effect: RenderEffect::Lighting {
                light_angle_deg: 120.0,
                highlight_intensity: 0.15,
                specular_sharpness: 16.0,
                highlight_color: Color::rgb(255, 255, 255),
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "refract".to_owned(),
            enabled: true,
            effect: RenderEffect::Refraction {
                strength: 0.2,
                ior: 1.5,
            },
            fallback: EffectFallback::SolidSurface,
        },
        PipelineStage {
            id: "distort".to_owned(),
            enabled: true,
            effect: RenderEffect::Distortion {
                kind: DistortionKind::Wave,
                strength: 0.1,
                frequency: 4.0,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "aberration".to_owned(),
            enabled: true,
            effect: RenderEffect::ChromaticAberration {
                offset_px: 1.5,
                radial_falloff: 0.5,
            },
            fallback: EffectFallback::Disable,
        },
    ])
}

#[test]
fn pipeline_validates_bounds_duplicates_and_stage_ceiling() {
    let bad_nan = RenderEffect::Blur {
        technique: BlurTechnique::Gaussian,
        target: BlurTarget::LocalSurface,
        radius_px: f32::NAN,
    };
    assert!(matches!(
        bad_nan.validate(),
        Err(RenderError::InvalidParameter { .. })
    ));

    let bad_ior = RenderEffect::Refraction {
        strength: 0.5,
        ior: 9.0,
    };
    assert!(bad_ior.validate().is_err());

    let unsorted_stops = RenderEffect::Gradient {
        geometry: GradientGeometry::Linear,
        angle_deg: 0.0,
        stops: vec![
            PipelineGradientStop {
                position: 0.8,
                color: Color::rgb(0, 0, 0),
            },
            PipelineGradientStop {
                position: 0.2,
                color: Color::rgb(255, 255, 255),
            },
        ],
        opacity: 1.0,
    };
    assert!(unsorted_stops.validate().is_err());

    let mut pipeline = EffectPipeline::new();
    for i in 0..MAX_PIPELINE_STAGES {
        let res = pipeline.push_stage(PipelineStage {
            id: format!("s{i}"),
            enabled: true,
            effect: RenderEffect::ColorTint {
                color: Color::rgb(0, 0, 0),
                strength: 0.1,
                blend_mode: TintBlendMode::Normal,
            },
            fallback: EffectFallback::Disable,
        });
        assert!(res.is_ok());
    }
    // Exceeding stage ceiling rejected (DoS guard).
    assert!(
        pipeline
            .push_stage(PipelineStage {
                id: "overflow".to_owned(),
                enabled: true,
                effect: RenderEffect::ColorTint {
                    color: Color::rgb(0, 0, 0),
                    strength: 0.1,
                    blend_mode: TintBlendMode::Normal,
                },
                fallback: EffectFallback::Disable,
            })
            .is_err()
    );
    // Duplicate ID rejected.
    let dup = EffectPipeline::from_stages(vec![
        PipelineStage {
            id: "dup".to_owned(),
            enabled: true,
            effect: RenderEffect::ColorTint {
                color: Color::rgb(0, 0, 0),
                strength: 0.1,
                blend_mode: TintBlendMode::Normal,
            },
            fallback: EffectFallback::Disable,
        },
        PipelineStage {
            id: "dup".to_owned(),
            enabled: true,
            effect: RenderEffect::ColorTint {
                color: Color::rgb(255, 255, 255),
                strength: 0.2,
                blend_mode: TintBlendMode::Screen,
            },
            fallback: EffectFallback::Disable,
        },
    ]);
    assert!(dup.is_err());
}

#[test]
fn pipeline_supports_ordering_toggle_and_quality_profiles() -> Result<(), Box<dyn std::error::Error>>
{
    let mut pipeline = full_sample_pipeline()?;
    assert!(pipeline.move_stage("tint", 0));
    assert_eq!(pipeline.stages()[0].id, "tint");
    assert!(pipeline.set_enabled("grad", false));

    let gsk = GskSceneRenderer::new();
    let caps = gsk.capabilities();

    // Full mode: native GSK stages run; refraction/distortion/aberration degrade honestly.
    let full = pipeline.compile(&caps, QualityProfile::Full)?;
    assert_eq!(full.active_stages.len(), 4); // tint, local-blur, grain, lighting
    assert_eq!(full.skipped_stage_ids, vec!["grad"]);
    assert_eq!(full.degraded.len(), 3);
    assert!(full.force_solid_surfaces);
    assert!(
        full.degraded
            .iter()
            .any(|d| d.capability == Capability::ChromaticAberration)
    );

    // ReducedEffects mode: skips heavy GPU effects and clamps blur radius from 32px -> 16px.
    let reduced = pipeline.compile(&caps, QualityProfile::ReducedEffects)?;
    assert!(reduced.degraded.is_empty());
    assert!(
        reduced
            .active_stages
            .iter()
            .any(|s| matches!(s.effect, RenderEffect::Blur { radius_px, .. } if (radius_px - 16.0).abs() < 0.01))
    );

    // LowPerformance mode: keeps only zero-cost CSS tint; skips blur, grain, lighting, heavy.
    let low = pipeline.compile(&caps, QualityProfile::LowPerformance)?;
    assert_eq!(low.active_stages.len(), 1);
    assert_eq!(low.active_stages[0].id, "tint");
    Ok(())
}

#[test]
fn gsk_scene_planner_emits_native_ops_without_gtk() -> Result<(), Box<dyn std::error::Error>> {
    let gsk = GskSceneRenderer::new();
    let caps = gsk.capabilities();
    let theme = load_reference_resolved(&caps)?;
    let pipeline = full_sample_pipeline()?;

    let plan = gsk.plan(&theme, &pipeline, QualityProfile::Full)?;
    assert_eq!(plan.backend_id, "gsk-scene");
    assert!(
        plan.ops
            .iter()
            .any(|op| matches!(op, GskNodeOp::LocalBlur { .. }))
    );
    assert!(
        plan.ops
            .iter()
            .any(|op| matches!(op, GskNodeOp::NoiseOverlay { .. }))
    );
    assert!(
        plan.ops
            .iter()
            .any(|op| matches!(op, GskNodeOp::SpecularHighlight { .. }))
    );
    assert!(!caps.supports(Capability::CustomGpuShaders));
    assert!(!caps.supports(Capability::CompositorBackgroundBlur));
    assert_eq!(plan.degraded.len(), 3);
    Ok(())
}

#[test]
fn render_cache_hits_and_cleans_up_resources() -> Result<(), Box<dyn std::error::Error>> {
    let css_renderer = GtkCssRenderer::new();
    let caps = css_renderer.capabilities();
    let theme = load_reference_resolved(&caps)?;
    let pipeline = EffectPipeline::from_stages(vec![PipelineStage {
        id: "accent-tint".to_owned(),
        enabled: true,
        effect: RenderEffect::ColorTint {
            color: Color::rgb(53, 132, 228),
            strength: 0.12,
            blend_mode: TintBlendMode::Normal,
        },
        fallback: EffectFallback::Disable,
    }])?;

    let mut cache = RenderCache::new(4, 2);
    let first = css_renderer.render_cached(&theme, &pipeline, QualityProfile::Full, &mut cache)?;
    assert!(first.gtk_css.contains(".onlyfox-tint-accent-tint"));
    assert_eq!(cache.stats().misses, 1);
    assert_eq!(cache.stats().hits, 0);

    let second = css_renderer.render_cached(&theme, &pipeline, QualityProfile::Full, &mut cache)?;
    assert_eq!(first, second);
    assert_eq!(cache.stats().hits, 1);

    let noise_key = NoiseTileKey {
        size: 32,
        algorithm: NoiseAlgorithm::Value,
        grain_size: 1,
        seed: 7,
        monochrome: true,
        alpha: 20,
    };
    let tile_a = cache.get_or_generate_noise(noise_key)?.clone();
    assert_eq!(tile_a.rgba.len(), 32 * 32 * 4);
    let tile_b = cache.get_or_generate_noise(noise_key)?.clone();
    assert_eq!(tile_a, tile_b);
    assert_eq!(cache.stats().noise_entries, 1);

    cache.clear();
    assert_eq!(cache.stats().output_entries, 0);
    assert_eq!(cache.stats().noise_entries, 0);
    assert_eq!(cache.stats().noise_bytes, 0);

    // Oversized tile request rejected.
    let bad_tile = generate_noise_tile(NoiseTileKey {
        size: MAX_NOISE_TILE_SIZE + 1,
        ..noise_key
    });
    assert!(bad_tile.is_err());
    Ok(())
}
