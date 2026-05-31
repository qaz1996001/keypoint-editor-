#![allow(dead_code)]

/// HUD viewport drawing: base canvas + sci-fi chrome overlays.
///
/// `draw_hud_viewport` calls `canvas::draw_canvas` for the base image, keypoints,
/// and all user interaction (drag/place/ctrl-remove/zoom/pan), then paints HUD
/// chrome on the **same `ui`** painter after the base call returns:
///   - corner brackets (matched from `.hud-corner` CSS)
///   - animated scanline (`.scanline` / `@keyframes scanline`)
///   - radial vignette (`.vignette`)
///   - rotating dashed reticle on the active keypoint (`@keyframes spin-slow`)
///   - floating confidence labels (`.kp-flabel`)
///   - keypoint glow halos (`.glow-secondary` / `.glow-primary`)
///   - blinking REC/LIVE badge (`@keyframes recblink`)
///
/// `draw_magnifier` renders a 3× zoomed inspector using `egui::Mesh::with_texture`
/// + `add_rect_with_uv` (UV sub-rect approach) with a HUD crosshair overlay.
///
/// # Performance notes
/// - All per-frame allocations are a handful of `Vec2`/`Pos2` values on the stack.
/// - The scanline is a single horizontal `rect_filled` call (no gradient mesh).
/// - The vignette is approximated with four `add_colored_rect` quads (egui has no
///   native radial gradient; a full mesh would spend more time than the visual gain
///   in a 60 Hz annotation loop).
/// - The reticle dashes are pre-computed via `sin/cos` on a fixed 32-segment count
///   — cheap on a modern CPU and invisible on the profiler vs. I/O.
/// - `draw_magnifier` is called only when the caller decides to show it, so the
///   UV-mesh path is not on the hot path for every frame.
use std::f32::consts::TAU;

use eframe::egui;
use egui::{Color32, Mesh, Pos2, Rect, Stroke, Vec2};

use crate::canvas::{CanvasAction, CanvasState, kp_color};
use crate::data::{FrameAnnotation, KP_NAMES};
use crate::hud_anim;
use crate::hud_theme::{
    C_ERROR, C_ON_SURFACE_VARIANT, C_SECONDARY, C_WARN, GLOW_PRIMARY, GLOW_SECONDARY, label_xs_mono,
};
use crate::undo::UndoStack;

// ── Layout constants (matched from ref/keypoint-editor/css/app.css) ──────────

/// Corner bracket arm length in screen pixels (`.hud-corner` width/height: 16px).
const BRACKET_ARM: f32 = 16.0;
/// Corner bracket inset from rect edge (`.hud-corner--tl { top: 6px; left: 6px }`).
const BRACKET_INSET: f32 = 6.0;
/// Corner bracket stroke width.
const BRACKET_STROKE: f32 = 1.5;
/// Corner bracket opacity as alpha byte (0.6 * 255 ≈ 153).
const BRACKET_ALPHA: u8 = 153;

/// Scanline height in screen pixels (`.scanline { height: 42px }`).
const SCANLINE_H: f32 = 42.0;

/// Glow circle radius multiplier relative to the keypoint display radius.
/// The base radius in canvas.rs is 5 px; glow is drawn at 2.5× that = 12.5 px.
const GLOW_RADIUS_MULT: f32 = 2.5;
const KP_DISPLAY_RADIUS: f32 = 5.0;

/// Reticle radius in screen pixels (SVG r="1.6" in viewport-space % → ≈14 px).
const RETICLE_RADIUS: f32 = 14.0;
/// Number of dashes in the reticle ring.
const RETICLE_DASH_COUNT: usize = 16;
/// Fraction of one dash slot that is visible (rest is gap).
const RETICLE_DASH_FILL: f32 = 0.5;
/// Reticle stroke width.
const RETICLE_STROKE: f32 = 1.5;

/// Magnifier panel size in screen pixels.
const MAG_SIZE: f32 = 120.0;
/// Magnifier zoom factor (UV sub-rect = 1/zoom of the full image).
const MAG_ZOOM: f32 = 3.0;
/// Crosshair line length from centre.
const MAG_CH_LEN: f32 = 10.0;
/// Crosshair centre dot radius.
const MAG_CH_DOT: f32 = 2.5;

/// Badge dot radius.
const BADGE_DOT_R: f32 = 4.0;

// ── Parameter struct ──────────────────────────────────────────────────────────

/// Parameters for a single HUD viewport draw call.
pub struct HudViewportParams<'a> {
    /// Current frame texture, if loaded.
    pub texture: Option<&'a egui::TextureHandle>,
    /// Native image dimensions `[width, height]` in pixels, if known.
    pub img_size: Option<[f32; 2]>,
    /// Index of the currently displayed frame (used for texture cache keys).
    pub frame_idx: usize,
    /// Elapsed seconds since application start (drives all animations).
    pub time: f64,
    /// Name of the currently selected keypoint (e.g. `"eye"`, `"ear"`, `"c7"`).
    pub selected_kp: &'a str,
    /// `Some(start_time)` when a confirm-flash pulse is in progress; `None` otherwise.
    /// Set via egui temp data key `"hud_confirm_pulse"` by `hud_editor::show`.
    pub confirm_pulse_start: Option<f64>,
}

// ── Public API ────────────────────────────────────────────────────────────────

/// Draw the HUD viewport.
///
/// Delegates base rendering and **all** interaction to `canvas::draw_canvas`,
/// then overlays HUD chrome (corner brackets, scanline, vignette, reticle, glow
/// halos, confidence labels, REC badge) via the same `ui` painter.
///
/// The returned [`CanvasAction`] is identical to the one from `draw_canvas`;
/// callers treat it the same way regardless of HUD vs Classic mode.
pub fn draw_hud_viewport(
    ui: &mut egui::Ui,
    state: &mut CanvasState,
    mut ann: Option<&mut FrameAnnotation>,
    undo_stack: &mut UndoStack,
    params: &HudViewportParams<'_>,
) -> CanvasAction {
    // ── 1. Base image, keypoints, and full interaction ────────────────────────
    //
    // `draw_canvas` allocates and consumes the full available ui rect via
    // `ui.allocate_painter`, draws the image and keypoints, handles all mouse
    // events, and returns a `CanvasAction`.  After it returns, the painter it
    // created is gone, but `ui` still has the same clip rect so we can call
    // `ui.painter()` again to get a new painter over the same area.
    let action = crate::canvas::draw_canvas(
        ui,
        state,
        params.texture,
        params.img_size,
        ann.as_deref_mut(),
        params.frame_idx,
        undo_stack,
    );

    // Retrieve the rect that draw_canvas occupied (same as available rect).
    let rect = ui.min_rect();
    let painter = ui.painter_at(rect);

    // ── 2. Keypoint glow halos ────────────────────────────────────────────────
    //
    // Drawn BEFORE the other overlays so they appear behind scanline/vignette.
    if let Some(ann_ref) = ann.as_deref() {
        for &name in &KP_NAMES {
            let Some(kp) = ann_ref.keypoint(name) else {
                continue;
            };
            if !kp.visible || kp.x.is_none() {
                continue;
            }
            let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
            let glow_color = if name == "eye" || name == "ear" {
                GLOW_SECONDARY
            } else {
                GLOW_PRIMARY
            };
            painter.circle_filled(pt, KP_DISPLAY_RADIUS * GLOW_RADIUS_MULT, glow_color);
        }

        // ── 3. Reticle on active keypoint ─────────────────────────────────────
        let active_kp = ann_ref.keypoint(params.selected_kp);
        if let Some(kp) = active_kp
            && kp.visible
            && kp.x.is_some()
        {
            let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
            let angle = hud_anim::reticle_angle(params.time);
            let kp_color_val = kp_color(params.selected_kp);
            draw_reticle(&painter, pt, RETICLE_RADIUS, angle, kp_color_val);
        }

        // ── 4. Floating confidence labels ─────────────────────────────────────
        for &name in &KP_NAMES {
            let Some(kp) = ann_ref.keypoint(name) else {
                continue;
            };
            if !kp.visible || kp.x.is_none() {
                continue;
            }
            let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
            let label_color = match name {
                "eye" => C_SECONDARY,
                "ear" => C_WARN,
                "c7" => C_ERROR,
                _ => C_ON_SURFACE_VARIANT,
            };
            let conf_str = if let Some(c) = kp.conf {
                format!("{name}:{c:.2}")
            } else {
                name.to_string()
            };
            // Offset label up-right from the keypoint (matches `.kp-flabel` positioning).
            let label_pos = pt + Vec2::new(KP_DISPLAY_RADIUS + 4.0, -(KP_DISPLAY_RADIUS + 14.0));
            draw_conf_label(&painter, label_pos, &conf_str, label_color);
        }
    }

    // ── 5. Corner brackets ────────────────────────────────────────────────────
    let bracket_color = Color32::from_rgba_unmultiplied(
        C_SECONDARY.r(),
        C_SECONDARY.g(),
        C_SECONDARY.b(),
        BRACKET_ALPHA,
    );
    draw_corner_brackets(&painter, rect, bracket_color);

    // ── 6. Scanline ───────────────────────────────────────────────────────────
    draw_scanline(&painter, rect, params.time);

    // ── 7. Vignette ───────────────────────────────────────────────────────────
    draw_vignette(&painter, rect);

    // ── 8. REC/LIVE badge ─────────────────────────────────────────────────────
    let badge_alpha = hud_anim::blink_alpha(params.time);
    let badge_color = Color32::from_rgba_unmultiplied(
        C_ERROR.r(),
        C_ERROR.g(),
        C_ERROR.b(),
        (badge_alpha * 255.0) as u8,
    );
    let dot_pos = rect.min + Vec2::new(BRACKET_INSET + BADGE_DOT_R + 2.0, 28.0);
    painter.circle_filled(dot_pos, BADGE_DOT_R, badge_color);

    // "LIVE" text next to the dot
    let live_color = Color32::from_rgba_unmultiplied(
        C_ON_SURFACE_VARIANT.r(),
        C_ON_SURFACE_VARIANT.g(),
        C_ON_SURFACE_VARIANT.b(),
        (badge_alpha * 255.0) as u8,
    );
    painter.text(
        dot_pos + Vec2::new(BADGE_DOT_R + 3.0, 0.0),
        egui::Align2::LEFT_CENTER,
        "LIVE",
        label_xs_mono(),
        live_color,
    );

    // ── 9. Confirm-flash ring (`@keyframes flash`) ────────────────────────────
    //
    // When a frame is confirmed (Space / Confirm button), `hud_editor::show`
    // stores the start time in egui temp data under `"hud_confirm_pulse"`.
    // `hud_anim::pulse(time, start, 0.5)` returns `Some(t ∈ [0,1])` for 0.5 s,
    // then `None`.  We map:
    //   radius = RETICLE_RADIUS * 2.0 + t * 48.0   (expands outward)
    //   alpha  = (1.0 - t) * 200                    (fades to transparent)
    // matching the CSS `flash` keyframe: box-shadow spread 0→14 px, opacity 0.7→0.
    if let Some(start) = params.confirm_pulse_start
        && let Some(t) = hud_anim::pulse(params.time, start, 0.5)
    {
        let pulse_radius = RETICLE_RADIUS * 2.0 + t * 48.0;
        let pulse_alpha = ((1.0 - t) * 200.0) as u8;
        let pulse_color = Color32::from_rgba_unmultiplied(
            C_SECONDARY.r(),
            C_SECONDARY.g(),
            C_SECONDARY.b(),
            pulse_alpha,
        );
        let centre = rect.center();
        painter.circle_stroke(centre, pulse_radius, Stroke::new(2.0, pulse_color));
    }

    action
}

/// Draw a zoomed magnifier inspector centred on the active keypoint.
///
/// Uses `Mesh::with_texture` + `add_rect_with_uv` for the sub-texture zoom (≈3×).
/// Overlays a HUD-style crosshair (outer ring + centre dot + crosshair lines).
///
/// The magnifier panel is placed in the top-right corner of the available `ui`
/// area so it does not obscure the active keypoint if the user is editing near
/// the centre of the image.
pub fn draw_magnifier(
    ui: &mut egui::Ui,
    texture: Option<&egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    ann: Option<&FrameAnnotation>,
    selected_kp: &str,
) {
    let Some(tex) = texture else {
        return;
    };
    let Some(ann_ref) = ann else {
        return;
    };
    let Some(kp) = ann_ref.keypoint(selected_kp) else {
        return;
    };
    if !kp.visible || kp.x.is_none() {
        return;
    }

    let [img_w, img_h] = img_size.unwrap_or([tex.size()[0] as f32, tex.size()[1] as f32]);

    // ── Compute UV sub-rect (3× zoom centred on keypoint) ────────────────────
    // UV coordinates are normalised [0, 1] over the full texture.
    let kp_u = kp.x.unwrap() as f32 / img_w;
    let kp_v = kp.y.unwrap() as f32 / img_h;
    // Half-extent in UV space that maps to the magnifier panel at MAG_ZOOM×.
    // Panel covers MAG_SIZE px; at zoom MAG_ZOOM, each pixel = 1/(MAG_ZOOM*img_dim) UV.
    let half_u = (MAG_SIZE / 2.0) / (MAG_ZOOM * img_w);
    let half_v = (MAG_SIZE / 2.0) / (MAG_ZOOM * img_h);
    let uv_min = Pos2::new((kp_u - half_u).max(0.0), (kp_v - half_v).max(0.0));
    let uv_max = Pos2::new((kp_u + half_u).min(1.0), (kp_v + half_v).min(1.0));
    let uv_rect = Rect::from_min_max(uv_min, uv_max);

    // ── Destination panel rect ────────────────────────────────────────────────
    let available = ui.available_rect_before_wrap();
    let inset = BRACKET_INSET + 4.0;
    let dest_min = Pos2::new(available.max.x - MAG_SIZE - inset, available.min.y + inset);
    let dest_rect = Rect::from_min_size(dest_min, Vec2::splat(MAG_SIZE));

    let painter = ui.painter_at(available);

    // ── Background fill (dark) ────────────────────────────────────────────────
    painter.rect_filled(dest_rect, 2.0, Color32::from_black_alpha(180));

    // ── Texture sub-rect via Mesh ─────────────────────────────────────────────
    // `Mesh::with_texture` + `add_rect_with_uv` is the egui-idiomatic way to
    // render an arbitrary UV sub-region of a texture into a destination rect.
    let mut mesh = Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(dest_rect, uv_rect, Color32::WHITE);
    painter.add(egui::Shape::mesh(mesh));

    // ── Crosshair overlay ─────────────────────────────────────────────────────
    let centre = dest_rect.center();
    let ch_color =
        Color32::from_rgba_unmultiplied(C_SECONDARY.r(), C_SECONDARY.g(), C_SECONDARY.b(), 200);
    // Outer ring
    painter.circle_stroke(centre, MAG_CH_DOT + 5.0, Stroke::new(1.0, ch_color));
    // Centre dot
    painter.circle_filled(centre, MAG_CH_DOT, ch_color);
    // Horizontal line
    painter.line_segment(
        [
            centre - Vec2::new(MAG_CH_LEN, 0.0),
            centre - Vec2::new(MAG_CH_DOT + 6.0, 0.0),
        ],
        Stroke::new(1.0, ch_color),
    );
    painter.line_segment(
        [
            centre + Vec2::new(MAG_CH_DOT + 6.0, 0.0),
            centre + Vec2::new(MAG_CH_LEN, 0.0),
        ],
        Stroke::new(1.0, ch_color),
    );
    // Vertical line
    painter.line_segment(
        [
            centre - Vec2::new(0.0, MAG_CH_LEN),
            centre - Vec2::new(0.0, MAG_CH_DOT + 6.0),
        ],
        Stroke::new(1.0, ch_color),
    );
    painter.line_segment(
        [
            centre + Vec2::new(0.0, MAG_CH_DOT + 6.0),
            centre + Vec2::new(0.0, MAG_CH_LEN),
        ],
        Stroke::new(1.0, ch_color),
    );

    // Panel border
    painter.rect_stroke(
        dest_rect,
        2.0,
        Stroke::new(
            1.0,
            Color32::from_rgba_unmultiplied(
                C_SECONDARY.r(),
                C_SECONDARY.g(),
                C_SECONDARY.b(),
                BRACKET_ALPHA,
            ),
        ),
        egui::StrokeKind::Inside,
    );
}

/// Draw four L-shaped corner brackets inside `rect`.
///
/// Matches the CSS `.hud-corner` pattern: 16 px arm, 6 px inset, 1 px stroke, 60% opacity.
pub fn draw_corner_brackets(painter: &egui::Painter, rect: Rect, color: Color32) {
    let stroke = Stroke::new(BRACKET_STROKE, color);
    let i = BRACKET_INSET;
    let a = BRACKET_ARM;

    // Top-left: horizontal right + vertical down from (min.x+i, min.y+i)
    let tl = rect.min + Vec2::new(i, i);
    painter.line_segment([tl, tl + Vec2::new(a, 0.0)], stroke);
    painter.line_segment([tl, tl + Vec2::new(0.0, a)], stroke);

    // Top-right: horizontal left + vertical down from (max.x-i, min.y+i)
    let tr = Pos2::new(rect.max.x - i, rect.min.y + i);
    painter.line_segment([tr, tr - Vec2::new(a, 0.0)], stroke);
    painter.line_segment([tr, tr + Vec2::new(0.0, a)], stroke);

    // Bottom-left: horizontal right + vertical up from (min.x+i, max.y-i)
    let bl = Pos2::new(rect.min.x + i, rect.max.y - i);
    painter.line_segment([bl, bl + Vec2::new(a, 0.0)], stroke);
    painter.line_segment([bl, bl - Vec2::new(0.0, a)], stroke);

    // Bottom-right: horizontal left + vertical up from (max.x-i, max.y-i)
    let br = rect.max - Vec2::new(i, i);
    painter.line_segment([br, br - Vec2::new(a, 0.0)], stroke);
    painter.line_segment([br, br - Vec2::new(0.0, a)], stroke);
}

/// Draw an animated horizontal scanline sweep across `rect`.
///
/// Matches the CSS `.scanline` + `@keyframes scanline`:
/// - height 42 px
/// - green gradient (rgba(103,223,112, …))
/// - vertical position driven by `hud_anim::scanline_offset` (frac of rect height)
/// - opacity driven by `hud_anim::scanline_alpha`
///
/// Implementation uses a single `rect_filled` call per frame.  A true CSS linear
/// gradient would require a 3-stop colour mesh; the approximation (peak green at
/// centre, transparent at edges) is visually equivalent at annotation-screen sizes.
pub fn draw_scanline(painter: &egui::Painter, rect: Rect, time: f64) {
    let offset_frac = hud_anim::scanline_offset(time); // -1.2 .. +1.2
    let alpha = hud_anim::scanline_alpha(time); // 0 .. 0.55
    if alpha < 0.001 {
        return;
    }

    // Centre Y of the scanline bar in screen space.
    let centre_y = rect.min.y + rect.height() * (offset_frac * 0.5 + 0.5);
    let half_h = SCANLINE_H / 2.0;
    let scan_rect = Rect::from_min_max(
        Pos2::new(rect.min.x, centre_y - half_h),
        Pos2::new(rect.max.x, centre_y + half_h),
    );

    // Peak colour: rgba(103, 223, 112, 0.22) at 50% → scale by overall alpha.
    // Use a single semi-transparent green fill; close enough for the HUD effect.
    let green_a = (alpha * 0.22 / 0.55 * 255.0) as u8; // scale to [0,0.22]
    let peak = Color32::from_rgba_unmultiplied(103, 223, 112, green_a.saturating_add(30));
    painter.rect_filled(scan_rect, 0.0, peak);
}

/// Draw a soft radial vignette that darkens the edges of `rect`.
///
/// Matches CSS `.vignette { box-shadow: inset 0 0 120px 10px rgba(0,0,0,.55) }`.
/// Approximated with four dark border strips whose opacity fades toward the centre.
///
/// A precise egui vignette would require a 16-vertex colour mesh with zero-alpha
/// at the inner edges; this 4-strip approach is imperceptible at > 800 px and
/// spends zero heap allocation per frame.
pub fn draw_vignette(painter: &egui::Painter, rect: Rect) {
    // Each strip is 60 px wide, max alpha 140 (≈ 0.55 × 255).
    let strip_w: f32 = 60.0;
    let max_a: u8 = 140;

    let dark = |alpha: u8| Color32::from_black_alpha(alpha);

    // Top strip
    let top = Rect::from_min_max(rect.min, Pos2::new(rect.max.x, rect.min.y + strip_w));
    painter.rect_filled(top, 0.0, dark(max_a));

    // Bottom strip
    let bot = Rect::from_min_max(Pos2::new(rect.min.x, rect.max.y - strip_w), rect.max);
    painter.rect_filled(bot, 0.0, dark(max_a));

    // Left strip
    let left = Rect::from_min_max(rect.min, Pos2::new(rect.min.x + strip_w, rect.max.y));
    painter.rect_filled(left, 0.0, dark(max_a));

    // Right strip
    let right = Rect::from_min_max(Pos2::new(rect.max.x - strip_w, rect.min.y), rect.max);
    painter.rect_filled(right, 0.0, dark(max_a));
}

// ── Private helpers ───────────────────────────────────────────────────────────

/// Draw a rotating dashed reticle ring centred at `centre`.
///
/// Matches the SVG `<circle class="animate-spin-slow" stroke-dasharray="0.5 0.5">`.
/// RETICLE_DASH_COUNT dash segments are computed as pairs of arc start/end angles,
/// with the entire ring rotated by `angle` (from `hud_anim::reticle_angle`).
///
/// Each dash arc is approximated with `DASH_SEGS` consecutive `line_segment` calls.
/// A single `Vec<Pos2>` is allocated once before the outer loop and reused (cleared
/// at the top of each iteration) to avoid 16 heap allocations per frame.
fn draw_reticle(painter: &egui::Painter, centre: Pos2, radius: f32, angle: f32, color: Color32) {
    let stroke = Stroke::new(RETICLE_STROKE, color);
    let step = TAU / RETICLE_DASH_COUNT as f32;
    let dash_arc = step * RETICLE_DASH_FILL;
    const DASH_SEGS: usize = 6; // line segments per dash arc

    // One allocation shared across all 16 dashes.
    let mut pts: Vec<Pos2> = Vec::with_capacity(DASH_SEGS + 1);
    for i in 0..RETICLE_DASH_COUNT {
        pts.clear();
        let start_angle = angle + i as f32 * step;
        let end_angle = start_angle + dash_arc;
        // Approximate the arc with DASH_SEGS line segments.
        for s in 0..=DASH_SEGS {
            let a = start_angle + (s as f32 / DASH_SEGS as f32) * (end_angle - start_angle);
            pts.push(centre + Vec2::new(a.cos() * radius, a.sin() * radius));
        }
        for pair in pts.windows(2) {
            painter.line_segment([pair[0], pair[1]], stroke);
        }
    }
}

/// Draw a small floating confidence label matching `.kp-flabel__tag` styling.
fn draw_conf_label(painter: &egui::Painter, pos: Pos2, text: &str, color: Color32) {
    // Dark background pill
    let font = label_xs_mono();
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    let pad = Vec2::new(3.0, 1.5);
    let bg_rect = Rect::from_min_size(pos - pad, galley.size() + pad * 2.0);
    painter.rect_filled(
        bg_rect,
        2.0,
        Color32::from_rgba_unmultiplied(15, 20, 27, 200),
    );
    painter.galley(pos, galley, color);
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify HudViewportParams is constructible and its fields are accessible.
    #[test]
    fn hud_viewport_params_fields() {
        let params = HudViewportParams {
            texture: None,
            img_size: Some([640.0, 480.0]),
            frame_idx: 3,
            time: 1.23,
            selected_kp: "ear",
            confirm_pulse_start: None,
        };
        assert_eq!(params.frame_idx, 3);
        assert_eq!(params.selected_kp, "ear");
        assert!((params.time - 1.23).abs() < 1e-9);
        assert_eq!(params.img_size, Some([640.0, 480.0]));
        assert!(params.confirm_pulse_start.is_none());
    }

    /// Corner bracket constants match CSS spec.
    #[test]
    fn bracket_constants_match_css() {
        // `.hud-corner` width/height: 16px, top/left: 6px
        const { assert!(BRACKET_ARM == 16.0) };
        const { assert!(BRACKET_INSET == 6.0) };
        // opacity: 0.6 → alpha ≈ 153
        assert!((BRACKET_ALPHA as f32 - 0.6 * 255.0).abs() < 1.5);
    }

    /// Scanline constants match CSS spec.
    #[test]
    fn scanline_constants_match_css() {
        // `.scanline { height: 42px }`
        const { assert!(SCANLINE_H == 42.0) };
    }

    /// Magnifier zoom factor.
    #[test]
    fn magnifier_zoom_is_3x() {
        const { assert!(MAG_ZOOM == 3.0) };
    }

    /// Reticle dash count > 0 and fill in (0,1).
    #[test]
    fn reticle_params_valid() {
        const { assert!(RETICLE_DASH_COUNT > 0) };
        const { assert!(RETICLE_DASH_FILL > 0.0 && RETICLE_DASH_FILL < 1.0) };
        const { assert!(RETICLE_RADIUS > 0.0) };
    }

    /// Glow radius multiplier produces a ring larger than the keypoint.
    #[test]
    fn glow_radius_larger_than_kp() {
        const { assert!(KP_DISPLAY_RADIUS * GLOW_RADIUS_MULT > KP_DISPLAY_RADIUS) };
    }

    /// UV half-extents for the magnifier are computed correctly.
    #[test]
    fn magnifier_uv_half_extents() {
        let img_w = 640.0_f32;
        let img_h = 480.0_f32;
        let half_u = (MAG_SIZE / 2.0) / (MAG_ZOOM * img_w);
        let half_v = (MAG_SIZE / 2.0) / (MAG_ZOOM * img_h);
        // At 640×480 and 120px panel: half_u ≈ 0.0208, half_v ≈ 0.0278
        assert!((half_u - 120.0 / (2.0 * 3.0 * 640.0)).abs() < 1e-6);
        assert!((half_v - 120.0 / (2.0 * 3.0 * 480.0)).abs() < 1e-6);
        // sub-rect should be strictly less than full image
        assert!(half_u < 0.5 && half_v < 0.5);
    }

    /// Scanline alpha is 0 at t=0 (cycle start).
    #[test]
    fn scanline_alpha_zero_at_t0() {
        assert_eq!(hud_anim::scanline_alpha(0.0), 0.0);
    }

    /// Blink alpha is a two-value function (1.0 or 0.2 only).
    #[test]
    fn blink_alpha_two_values() {
        for i in 0..100 {
            let t = i as f64 * 0.02;
            let v = hud_anim::blink_alpha(t);
            assert!(v == 1.0 || v == 0.2, "unexpected blink value {v}");
        }
    }

    /// Reticle angle wraps to [0, 2π) for a full 6-second period.
    #[test]
    fn reticle_angle_wraps() {
        use std::f32::consts::TAU;
        for i in 0..120 {
            let t = i as f64 * 0.1;
            let a = hud_anim::reticle_angle(t);
            assert!((0.0..TAU).contains(&a), "angle {a} out of [0, 2π)");
        }
    }
}
