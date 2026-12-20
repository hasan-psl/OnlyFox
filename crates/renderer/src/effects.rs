//! Effect planning and graceful degradation helpers.

use onlyfox_theme_engine::{
    BackendCapabilities, Capability, EffectFallback, EffectSpec, EffectSupportStatus,
    evaluate_effects,
};

use crate::output::DegradedEffect;

/// Planned execution outcome for optional visual effects on a specific backend.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct EffectPlan {
    /// Native effects the backend will execute.
    pub active: Vec<Capability>,
    /// Unsupported effects with explicit fallback behavior.
    pub degraded: Vec<DegradedEffect>,
    /// Effective opacity adjustment when a blur fallback requests solid backing.
    pub force_solid_surfaces: bool,
    /// Human-readable warnings summarizing degraded effects.
    pub warnings: Vec<String>,
}

/// Compute an [`EffectPlan`] from a theme's effect requests and backend capabilities.
pub fn plan_effects(effects: &EffectSpec, caps: &BackendCapabilities) -> EffectPlan {
    let report = evaluate_effects(effects, caps);
    let mut plan = EffectPlan {
        active: report.supported_effects,
        ..Default::default()
    };

    for status in report.degraded_effects {
        if let EffectSupportStatus::Degraded {
            missing,
            fallback,
            reason,
        } = status
        {
            if fallback == EffectFallback::SolidSurface {
                plan.force_solid_surfaces = true;
            }
            plan.warnings.push(format!(
                "Effect '{}' unavailable on '{}' ({reason}); fallback: {:?}",
                missing.label(),
                caps.backend_name(),
                fallback
            ));
            plan.degraded.push(DegradedEffect {
                capability: missing,
                fallback,
                reason,
            });
        }
    }

    plan
}
