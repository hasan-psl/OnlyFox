//! Toolkit-agnostic rendering layer translating resolved theme tokens and
//! composable effect pipelines into CSS bundles, native GSK4 scene plans,
//! cached procedural noise textures, and optional compositor contracts.
//!
//! Depends only on `onlyfox-theme-engine` and `thiserror`—zero dependencies on
//! `gtk4`, `gsk4`, `libadwaita`, or Firefox business logic (`onlyfox-core`).

pub mod backend;
pub mod cache;
pub mod compositor;
pub mod css;
pub mod effects;
pub mod error;
pub mod gsk_plan;
pub mod noise;
pub mod output;
pub mod pipeline;
pub mod quality;

pub use backend::RenderingBackend;
pub use cache::{CacheStats, RenderCache, RenderCacheKey};
pub use compositor::{BlurRegion, CompositorBackdropBackend, NullCompositorBackdrop};
pub use css::GtkCssRenderer;
pub use effects::{EffectPlan, plan_effects};
pub use error::{RenderError, Result};
pub use gsk_plan::{GskNodeOp, GskScenePlan, GskSceneRenderer};
pub use noise::{MAX_NOISE_TILE_SIZE, NoiseTile, NoiseTileKey, generate_noise_tile};
pub use output::{DegradedEffect, RenderOutput};
pub use pipeline::{
    BlurTarget, BlurTechnique, CompiledPipeline, DistortionKind, EffectPipeline, GradientGeometry,
    MAX_GRADIENT_STOPS, MAX_PIPELINE_STAGES, NoiseAlgorithm, PipelineGradientStop, PipelineStage,
    RenderEffect, TintBlendMode,
};
pub use quality::QualityProfile;
