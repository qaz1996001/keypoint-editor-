#![allow(dead_code)]

/// HUD viewport drawing: base canvas + sci-fi chrome overlays.
///
/// `draw_hud_viewport` calls `canvas::draw_canvas` for the base image, keypoints,
/// and interaction, then layers HUD decorations (scanline, vignette, corner
/// brackets, reticle) on top.
///
/// Phase-0 stubs — M6 implements the full overlay rendering.

use eframe::egui;
use crate::canvas::CanvasState;
use crate::data::FrameAnnotation;
use crate::undo::UndoStack;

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
}

/// Draw the HUD viewport.
///
/// Internally calls `canvas::draw_canvas` for base interaction, then overlays
/// HUD chrome. Returns a `CanvasAction` identical to `canvas::draw_canvas` so
/// the caller can handle dirty / undo-push state identically.
pub fn draw_hud_viewport(
    ui: &mut egui::Ui,
    state: &mut CanvasState,
    ann: Option<&mut FrameAnnotation>,
    undo_stack: &mut UndoStack,
    params: &HudViewportParams<'_>,
) -> crate::canvas::CanvasAction {
    todo!()
}

/// Draw a zoomed magnifier widget near the cursor showing the area around the
/// selected keypoint at approximately 3× zoom.
///
/// Uses `Mesh::with_texture` + `add_rect_with_uv` for the sub-rect zoom.
/// Adds a small crosshair at the centre.
pub fn draw_magnifier(
    ui: &mut egui::Ui,
    state: &CanvasState,
    texture: Option<&egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    ann: Option<&FrameAnnotation>,
    selected_kp: &str,
) {
    todo!()
}

/// Draw four corner-bracket decorations around `rect` in `color`.
pub fn draw_corner_brackets(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) {
    todo!()
}

/// Draw an animated scanline overlay across `rect` driven by `time`.
///
/// Delegates to `hud_anim::scanline_offset` / `hud_anim::scanline_alpha` for
/// position and opacity.
pub fn draw_scanline(painter: &egui::Painter, rect: egui::Rect, time: f64) { todo!() }

/// Draw a radial vignette overlay that darkens the edges of `rect`.
pub fn draw_vignette(painter: &egui::Painter, rect: egui::Rect) { todo!() }
