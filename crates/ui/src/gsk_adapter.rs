//! Thin GTK4/GSK4 adapter executing a toolkit-agnostic [`GskScenePlan`].
//!
//! Keeps all `gtk4::Snapshot`, `gtk4::gsk`, `gtk4::gdk`, and `gtk4::graphene`
//! details isolated from UI pages and from `onlyfox-renderer`.
//!
//! Note: this adapter only uses **native** `ngl`/`vulkan`-compatible GSK4 nodes
//! (`push_blur`, `push_color_matrix`, `push_blend`, gradient nodes, and cached
//! `gdk::MemoryTexture` tiles). It intentionally avoids deprecated `GskGLShader`
//! (deprecated since GTK 4.16) and never claims live Wayland backdrop blur.

use std::collections::BTreeMap;

use gtk4::gdk;
use gtk4::glib;
use gtk4::graphene;
use gtk4::gsk;
use gtk4::prelude::*;
use onlyfox_renderer::{GskNodeOp, GskScenePlan, NoiseTileKey, RenderCache, TintBlendMode};
use onlyfox_theme_engine::Color;

/// Caches uploaded GPU/GDK textures corresponding to CPU [`onlyfox_renderer::NoiseTile`]s
/// so noise overlays are never re-uploaded on every frame.
#[derive(Default)]
pub(crate) struct GskTextureCache {
    textures: BTreeMap<NoiseTileKey, gdk::MemoryTexture>,
}

#[allow(dead_code)] // Exercised when custom-drawn effect surfaces are attached.
impl GskTextureCache {
    /// Get or upload a [`gdk::MemoryTexture`] for `key`.
    pub(crate) fn get_or_upload(
        &mut self,
        key: NoiseTileKey,
        render_cache: &mut RenderCache,
    ) -> Option<&gdk::MemoryTexture> {
        if let std::collections::btree_map::Entry::Vacant(entry) = self.textures.entry(key) {
            let tile = render_cache.get_or_generate_noise(key).ok()?;
            let bytes = glib::Bytes::from(&tile.rgba);
            let texture = gdk::MemoryTexture::new(
                tile.width as i32,
                tile.height as i32,
                gdk::MemoryFormat::R8g8b8a8,
                &bytes,
                tile.stride,
            );
            entry.insert(texture);
        }
        self.textures.get(&key)
    }

    /// Release all cached GDK texture handles immediately.
    pub(crate) fn clear(&mut self) {
        self.textures.clear();
    }
}

/// Apply the supported native GSK operations from `plan` onto `snapshot`.
///
/// Operations are wrapped cleanly inside `bounds` (application-local coordinates).
#[allow(dead_code)] // Exercised when custom-drawn effect surfaces are attached.
pub(crate) fn apply_scene_plan(
    snapshot: &gtk4::Snapshot,
    bounds: &graphene::Rect,
    plan: &GskScenePlan,
    render_cache: &mut RenderCache,
    texture_cache: &mut GskTextureCache,
) {
    let mut pushed_layers = 0usize;

    for op in &plan.ops {
        match op {
            GskNodeOp::LocalBlur { radius_px } => {
                snapshot.push_blur(f64::from(*radius_px));
                pushed_layers += 1;
            }
            GskNodeOp::ColorMatrix {
                brightness,
                contrast,
                saturation,
            } => {
                let (matrix, offset) = build_color_matrix(*brightness, *contrast, *saturation);
                snapshot.push_color_matrix(&matrix, &offset);
                pushed_layers += 1;
            }
            GskNodeOp::ColorTint {
                color,
                strength,
                blend_mode,
            } => {
                let rgba = to_gdk_rgba(color.with_opacity(*strength));
                snapshot.push_blend(to_gsk_blend(*blend_mode));
                snapshot.append_color(&rgba, bounds);
                snapshot.pop();
                snapshot.pop();
            }
            GskNodeOp::SpecularHighlight {
                angle_deg, color, ..
            } => {
                let rad = angle_deg.to_radians();
                let cx = bounds.x() + bounds.width() * 0.5;
                let cy = bounds.y() + bounds.height() * 0.5;
                let half = bounds.width().hypot(bounds.height()) * 0.5;
                let start = graphene::Point::new(cx - rad.cos() * half, cy - rad.sin() * half);
                let end = graphene::Point::new(cx + rad.cos() * half, cy + rad.sin() * half);
                let stops = [
                    gsk::ColorStop::new(0.0, to_gdk_rgba(*color)),
                    gsk::ColorStop::new(1.0, gdk::RGBA::new(0.0, 0.0, 0.0, 0.0)),
                ];
                snapshot.append_linear_gradient(bounds, &start, &end, &stops);
            }
            GskNodeOp::NoiseOverlay { tile_key, .. } => {
                if let Some(texture) = texture_cache.get_or_upload(*tile_key, render_cache) {
                    let tile_bounds =
                        graphene::Rect::new(0.0, 0.0, tile_key.size as f32, tile_key.size as f32);
                    snapshot.push_repeat(bounds, Some(&tile_bounds));
                    snapshot.append_texture(texture, &tile_bounds);
                    snapshot.pop();
                }
            }
            GskNodeOp::Gradient {
                geometry,
                angle_deg,
                stops,
                opacity,
            } => {
                let gsk_stops: Vec<gsk::ColorStop> = stops
                    .iter()
                    .map(|s| {
                        gsk::ColorStop::new(s.position, to_gdk_rgba(s.color.with_opacity(*opacity)))
                    })
                    .collect();
                let cx = bounds.x() + bounds.width() * 0.5;
                let cy = bounds.y() + bounds.height() * 0.5;
                match geometry {
                    onlyfox_renderer::GradientGeometry::Linear => {
                        let rad = angle_deg.to_radians();
                        let half = bounds.width().hypot(bounds.height()) * 0.5;
                        let start =
                            graphene::Point::new(cx - rad.cos() * half, cy - rad.sin() * half);
                        let end =
                            graphene::Point::new(cx + rad.cos() * half, cy + rad.sin() * half);
                        snapshot.append_linear_gradient(bounds, &start, &end, &gsk_stops);
                    }
                    onlyfox_renderer::GradientGeometry::Radial => {
                        let center = graphene::Point::new(cx, cy);
                        let rx = bounds.width() * 0.5;
                        let ry = bounds.height() * 0.5;
                        snapshot
                            .append_radial_gradient(bounds, &center, rx, ry, 0.0, 1.0, &gsk_stops);
                    }
                    onlyfox_renderer::GradientGeometry::Conic => {
                        let center = graphene::Point::new(cx, cy);
                        snapshot.append_conic_gradient(bounds, &center, *angle_deg, &gsk_stops);
                    }
                }
            }
        }
    }

    for _ in 0..pushed_layers {
        snapshot.pop();
    }
}

fn to_gdk_rgba(color: Color) -> gdk::RGBA {
    gdk::RGBA::new(
        f32::from(color.r) / 255.0,
        f32::from(color.g) / 255.0,
        f32::from(color.b) / 255.0,
        f32::from(color.a) / 255.0,
    )
}

fn to_gsk_blend(mode: TintBlendMode) -> gsk::BlendMode {
    match mode {
        TintBlendMode::Normal => gsk::BlendMode::Default,
        TintBlendMode::Multiply => gsk::BlendMode::Multiply,
        TintBlendMode::Screen => gsk::BlendMode::Screen,
        TintBlendMode::Overlay => gsk::BlendMode::Overlay,
        TintBlendMode::SoftLight => gsk::BlendMode::SoftLight,
    }
}

fn build_color_matrix(
    brightness: f32,
    contrast: f32,
    saturation: f32,
) -> (graphene::Matrix, graphene::Vec4) {
    let inv_sat = 1.0 - saturation;
    let r = 0.2126 * inv_sat;
    let g = 0.7152 * inv_sat;
    let b = 0.0722 * inv_sat;
    let s = brightness * contrast;
    let offset = 0.5 * (1.0 - contrast);

    let values = [
        (r + saturation) * s,
        r * s,
        r * s,
        0.0,
        g * s,
        (g + saturation) * s,
        g * s,
        0.0,
        b * s,
        b * s,
        (b + saturation) * s,
        0.0,
        0.0,
        0.0,
        0.0,
        1.0,
    ];
    let matrix = graphene::Matrix::from_float(values);
    let vec = graphene::Vec4::new(offset, offset, offset, 0.0);
    (matrix, vec)
}
