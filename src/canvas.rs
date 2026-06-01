/// Image canvas with keypoint rendering and interaction.
///
/// Handles: image display, zoom/pan, keypoint drag, placement, Ctrl+click removal.
/// Uses on-demand repaint (only repaints when state changes).
use eframe::egui;
use egui::{Color32, CursorIcon, Pos2, Rect, Sense, Stroke, Vec2};

use crate::data::{EXTRA_KP_NAMES, FrameAnnotation, KP_NAMES};
use crate::undo::{MoveKeypointCommand, UndoStack};

// ── Constants ──

const KP_RADIUS: f32 = 5.0;
const EXTRA_KP_RADIUS: f32 = 3.0;
const KP_GRAB_RADIUS: f32 = 20.0;
const SKELETON: [(&str, &str); 2] = [("eye", "ear"), ("ear", "c7")];

/// Extra skeleton connections (ViTPose reference points).
const EXTRA_SKELETON: [(&str, &str); 11] = [
    ("L_Eye", "R_Eye"),
    ("L_Ear", "R_Ear"),
    ("L_Shoulder", "R_Shoulder"),
    ("L_Shoulder", "L_Hip"),
    ("R_Shoulder", "R_Hip"),
    ("L_Shoulder", "L_Ear"),
    ("R_Shoulder", "R_Ear"),
    ("L_Eye", "L_Ear"),
    ("R_Eye", "R_Ear"),
    ("ShoulderMid", "L_Shoulder"),
    ("ShoulderMid", "R_Shoulder"),
];

/// Color for extra keypoints (semi-transparent).
fn extra_kp_color(name: &str) -> Color32 {
    match name {
        "L_Eye" | "R_Eye" => Color32::from_rgba_unmultiplied(0, 200, 0, 100),
        "L_Ear" | "R_Ear" => Color32::from_rgba_unmultiplied(200, 130, 0, 100),
        "L_Shoulder" | "R_Shoulder" => Color32::from_rgba_unmultiplied(0, 100, 200, 100),
        "L_Hip" | "R_Hip" => Color32::from_rgba_unmultiplied(150, 0, 150, 100),
        "ShoulderMid" => Color32::from_rgba_unmultiplied(100, 100, 200, 100),
        _ => Color32::from_rgba_unmultiplied(128, 128, 128, 100),
    }
}

pub fn kp_color(name: &str) -> Color32 {
    match name {
        "eye" => Color32::from_rgb(0, 255, 0),
        "ear" => Color32::from_rgb(255, 165, 0),
        "c7" => Color32::from_rgb(255, 0, 0),
        _ => Color32::WHITE,
    }
}

// ── Canvas state ──

pub struct CanvasState {
    /// Current zoom scale
    pub scale: f32,
    /// Offset of image origin in widget space
    pub offset: Vec2,
    /// Whether view has been initialized (fit-to-widget on first load)
    pub view_initialized: bool,
    /// Whether the user has manually adjusted the view (zoom or pan).
    /// While `false`, every frame re-fits the image so the view tracks the
    /// final panel layout.  Set to `true` on the first scroll-zoom or pan;
    /// reset to `false` by `reset_view` (Home key).
    pub user_adjusted: bool,

    /// Currently selected keypoint name
    pub selected_kp: String,
    /// Keypoint being dragged (name), if any
    dragging_kp: Option<String>,
    /// Start position of drag (image coords)
    drag_start: Option<(f64, f64)>,

    /// Panning state
    panning: bool,
    pan_start: Pos2,
    pan_offset_start: Vec2,

    /// Place mode: next click places this keypoint
    pub placing_kp: Option<String>,
}

impl Default for CanvasState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            offset: Vec2::ZERO,
            view_initialized: false,
            user_adjusted: false,
            selected_kp: "eye".to_string(),
            dragging_kp: None,
            drag_start: None,
            panning: false,
            pan_start: Pos2::ZERO,
            pan_offset_start: Vec2::ZERO,
            placing_kp: None,
        }
    }
}

impl CanvasState {
    /// Convert image coordinates to widget coordinates.
    pub fn img_to_widget(&self, ix: f64, iy: f64) -> Pos2 {
        Pos2::new(
            ix as f32 * self.scale + self.offset.x,
            iy as f32 * self.scale + self.offset.y,
        )
    }

    /// Convert widget coordinates to image coordinates.
    pub fn widget_to_img(&self, wx: f32, wy: f32) -> (f64, f64) {
        (
            ((wx - self.offset.x) / self.scale) as f64,
            ((wy - self.offset.y) / self.scale) as f64,
        )
    }

    /// Fit image to available rect (95% scale).
    pub fn fit_to_rect(&mut self, img_w: f32, img_h: f32, rect: Rect) {
        let sx = rect.width() / img_w;
        let sy = rect.height() / img_h;
        self.scale = sx.min(sy) * 0.95;
        self.offset = Vec2::new(
            rect.min.x + (rect.width() - img_w * self.scale) / 2.0,
            rect.min.y + (rect.height() - img_h * self.scale) / 2.0,
        );
    }

    /// Reset view to fit-to-widget and clear the user-adjusted flag so
    /// subsequent frames continue auto-fitting until the user interacts again.
    pub fn reset_view(&mut self, img_w: f32, img_h: f32, rect: Rect) {
        self.fit_to_rect(img_w, img_h, rect);
        self.user_adjusted = false;
    }

    /// Cycle to next keypoint.
    pub fn select_next_kp(&mut self) {
        let idx = KP_NAMES
            .iter()
            .position(|&n| n == self.selected_kp)
            .unwrap_or(0);
        self.selected_kp = KP_NAMES[(idx + 1) % KP_NAMES.len()].to_string();
    }

    /// Start place mode for a keypoint.
    pub fn start_placing(&mut self, kp_name: &str) {
        self.placing_kp = Some(kp_name.to_string());
        self.selected_kp = kp_name.to_string();
    }

    /// Cancel place mode.
    pub fn cancel_placing(&mut self) {
        self.placing_kp = None;
    }
}

/// Result of canvas interaction for the frame.
pub struct CanvasAction {
    /// A keypoint was moved (triggers angle recompute + dirty flag)
    pub kp_moved: bool,
    /// An undo command was pushed
    pub command_pushed: bool,
}

/// Draw the canvas and handle interaction.
/// Returns actions that the caller (app) should handle.
pub fn draw_canvas(
    ui: &mut egui::Ui,
    state: &mut CanvasState,
    texture: Option<&egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    ann: Option<&mut FrameAnnotation>,
    frame_idx: usize,
    undo_stack: &mut UndoStack,
) -> CanvasAction {
    let mut action = CanvasAction {
        kp_moved: false,
        command_pushed: false,
    };

    let available = ui.available_rect_before_wrap();
    let (response, painter) = ui.allocate_painter(available.size(), Sense::click_and_drag());
    let rect = response.rect;

    // Background
    painter.rect_filled(rect, 0.0, Color32::from_rgb(30, 30, 30));

    let Some(tex) = texture else {
        painter.text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            "No image",
            egui::FontId::proportional(16.0),
            Color32::from_rgb(200, 200, 200),
        );
        return action;
    };

    let [img_w, img_h] = img_size.unwrap_or([tex.size()[0] as f32, tex.size()[1] as f32]);

    // Auto-fit every frame until the user manually adjusts the view (zoom or
    // pan).  This ensures the image is centred correctly even when HUD panels
    // are still settling on their first frames.  Once the user has interacted,
    // `user_adjusted` is `true` and we stop touching scale/offset.
    // The legacy `view_initialized` flag is kept for callers that still reference it.
    if !state.user_adjusted {
        state.fit_to_rect(img_w, img_h, rect);
        state.view_initialized = true;
    }

    // Draw image
    let img_rect = Rect::from_min_size(
        Pos2::new(state.offset.x, state.offset.y),
        Vec2::new(img_w * state.scale, img_h * state.scale),
    );
    painter.image(
        tex.id(),
        img_rect,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );

    // Handle scroll (zoom at cursor)
    let scroll = ui.input(|i| i.smooth_scroll_delta.y);
    if scroll != 0.0
        && response.hovered()
        && let Some(pointer) = ui.input(|i| i.pointer.hover_pos())
    {
        let (img_x, img_y) = state.widget_to_img(pointer.x, pointer.y);
        let factor = if scroll > 0.0 { 1.05 } else { 1.0 / 1.05 };
        state.scale = (state.scale * factor).clamp(0.1, 20.0);
        state.offset.x = pointer.x - img_x as f32 * state.scale;
        state.offset.y = pointer.y - img_y as f32 * state.scale;
        state.user_adjusted = true;
        ui.ctx().request_repaint();
    }

    let Some(ann) = ann else {
        return action;
    };

    // Draw skeleton
    for (kp1_name, kp2_name) in &SKELETON {
        let kp1 = ann.keypoint(kp1_name);
        let kp2 = ann.keypoint(kp2_name);
        if let (Some(k1), Some(k2)) = (kp1, kp2)
            && k1.visible
            && k2.visible
            && k1.x.is_some()
            && k2.x.is_some()
        {
            let p1 = state.img_to_widget(k1.x.unwrap(), k1.y.unwrap());
            let p2 = state.img_to_widget(k2.x.unwrap(), k2.y.unwrap());
            painter.line_segment([p1, p2], Stroke::new(2.0, Color32::YELLOW));
        }
    }

    // Draw keypoints
    for &name in &KP_NAMES {
        let kp = ann.keypoint(name);
        let Some(kp) = kp else { continue };
        if !kp.visible || kp.x.is_none() {
            continue;
        }
        let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
        let color = kp_color(name);

        if name == state.selected_kp {
            // Selected: white border + fill
            painter.circle(pt, KP_RADIUS + 2.0, color, Stroke::new(3.0, Color32::WHITE));
        } else {
            painter.circle_filled(pt, KP_RADIUS, color);
        }

        // Label
        let conf_str = kp.conf.map(|c| format!(" ({c:.2})")).unwrap_or_default();
        painter.text(
            pt + Vec2::new(KP_RADIUS + 4.0, -8.0),
            egui::Align2::LEFT_TOP,
            format!("{name}{conf_str}"),
            egui::FontId::proportional(12.0),
            color,
        );
    }

    // ── Extra keypoints (ViTPose reference points, display only) ──
    if !ann.extra_keypoints.is_empty() {
        // Draw extra skeleton lines first (behind circles)
        for (kp1_name, kp2_name) in &EXTRA_SKELETON {
            if let (Some(k1), Some(k2)) = (
                ann.extra_keypoints.get(*kp1_name),
                ann.extra_keypoints.get(*kp2_name),
            ) && k1.visible
                && k2.visible
                && k1.x.is_some()
                && k2.x.is_some()
            {
                let p1 = state.img_to_widget(k1.x.unwrap(), k1.y.unwrap());
                let p2 = state.img_to_widget(k2.x.unwrap(), k2.y.unwrap());
                let color = Color32::from_rgba_unmultiplied(180, 180, 180, 60);
                painter.line_segment([p1, p2], Stroke::new(1.0, color));
            }
        }

        // Draw extra keypoint circles
        for ekp_name in EXTRA_KP_NAMES {
            if let Some(kp) = ann.extra_keypoints.get(ekp_name)
                && kp.visible
                && kp.x.is_some()
            {
                let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
                let color = extra_kp_color(ekp_name);
                painter.circle_filled(pt, EXTRA_KP_RADIUS, color);
            }
        }
    }

    // ── Mouse interaction ──

    // Right-click / middle-click drag: pan
    if (response.drag_started_by(egui::PointerButton::Secondary)
        || response.drag_started_by(egui::PointerButton::Middle))
        && let Some(pos) = response.interact_pointer_pos()
    {
        state.panning = true;
        state.pan_start = pos;
        state.pan_offset_start = state.offset;
        state.user_adjusted = true;
    }

    if state.panning {
        if (response.dragged_by(egui::PointerButton::Secondary)
            || response.dragged_by(egui::PointerButton::Middle))
            && let Some(pos) = response.interact_pointer_pos()
        {
            state.offset = state.pan_offset_start + (pos - state.pan_start);
            ui.ctx().request_repaint();
        }
        if response.drag_stopped_by(egui::PointerButton::Secondary)
            || response.drag_stopped_by(egui::PointerButton::Middle)
            || !response.dragged()
        {
            state.panning = false;
        }
        return action;
    }

    // Left-click interactions
    if response.clicked()
        && let Some(pos) = response.interact_pointer_pos()
    {
        let ctrl = ui.input(|i| i.modifiers.ctrl);

        if ctrl {
            // Ctrl+click: remove nearest keypoint
            if let Some(nearest) = find_nearest_kp(ann, state, pos) {
                let kp = ann.keypoint(&nearest).unwrap();
                let old_x = kp.x;
                let old_y = kp.y;
                undo_stack.push(MoveKeypointCommand {
                    frame_idx,
                    kp_name: nearest.clone(),
                    old_x,
                    old_y,
                    new_x: None,
                    new_y: None,
                });
                apply_kp_position(ann, &nearest, None, None);
                ann.status = crate::data::Status::Corrected;
                action.kp_moved = true;
                action.command_pushed = true;
                ui.ctx().request_repaint();
            }
        } else if let Some(placing) = state.placing_kp.take() {
            // Place mode: place keypoint at click position
            let (ix, iy) = state.widget_to_img(pos.x, pos.y);
            let kp = ann.keypoint(&placing);
            let (old_x, old_y) = kp.map(|k| (k.x, k.y)).unwrap_or((None, None));
            undo_stack.push(MoveKeypointCommand {
                frame_idx,
                kp_name: placing.clone(),
                old_x,
                old_y,
                new_x: Some(ix),
                new_y: Some(iy),
            });
            apply_kp_position(ann, &placing, Some(ix), Some(iy));
            ann.status = crate::data::Status::Corrected;
            state.selected_kp = placing;
            action.kp_moved = true;
            action.command_pushed = true;
            ui.ctx().request_repaint();
        } else if find_nearest_kp(ann, state, pos).is_none() {
            // Click empty area: place first missing keypoint
            for &name in &KP_NAMES {
                let kp = ann.keypoint(name).unwrap();
                if !kp.visible || kp.x.is_none() {
                    let (ix, iy) = state.widget_to_img(pos.x, pos.y);
                    let old_x = kp.x;
                    let old_y = kp.y;
                    undo_stack.push(MoveKeypointCommand {
                        frame_idx,
                        kp_name: name.to_string(),
                        old_x,
                        old_y,
                        new_x: Some(ix),
                        new_y: Some(iy),
                    });
                    apply_kp_position(ann, name, Some(ix), Some(iy));
                    ann.status = crate::data::Status::Corrected;
                    state.selected_kp = name.to_string();
                    action.kp_moved = true;
                    action.command_pushed = true;
                    ui.ctx().request_repaint();
                    break;
                }
            }
        }
    }

    // Drag start: grab nearest keypoint
    if response.drag_started_by(egui::PointerButton::Primary)
        && state.dragging_kp.is_none()
        && let Some(pos) = response.interact_pointer_pos()
        && let Some(nearest) = find_nearest_kp(ann, state, pos)
    {
        let kp = ann.keypoint(&nearest).unwrap();
        state.dragging_kp = Some(nearest.clone());
        state.selected_kp = nearest;
        state.drag_start = Some((kp.x.unwrap(), kp.y.unwrap()));
        ui.ctx().request_repaint();
    }

    // Dragging: update keypoint position in real-time
    if let Some(ref dragging) = state.dragging_kp {
        if response.dragged_by(egui::PointerButton::Primary)
            && let Some(pos) = response.interact_pointer_pos()
        {
            let (ix, iy) = state.widget_to_img(pos.x, pos.y);
            apply_kp_position(ann, dragging, Some(ix), Some(iy));
            ann.recompute_angles();
            action.kp_moved = true;
            ui.ctx().request_repaint();
        }

        // Drag end: push undo command
        if response.drag_stopped_by(egui::PointerButton::Primary) {
            if let Some(pos) = response.interact_pointer_pos() {
                let (ix, iy) = state.widget_to_img(pos.x, pos.y);
                let (old_x, old_y) = state.drag_start.unwrap_or((ix, iy));
                undo_stack.push(MoveKeypointCommand {
                    frame_idx,
                    kp_name: dragging.clone(),
                    old_x: Some(old_x),
                    old_y: Some(old_y),
                    new_x: Some(ix),
                    new_y: Some(iy),
                });
                ann.status = crate::data::Status::Corrected;
                action.command_pushed = true;
            }
            state.dragging_kp = None;
            state.drag_start = None;
        }
    }

    // ── Cursor icon ──
    let cursor = if state.placing_kp.is_some() {
        CursorIcon::Crosshair
    } else if state.dragging_kp.is_some() {
        CursorIcon::Grabbing
    } else if state.panning {
        CursorIcon::Grabbing
    } else if response.hovered() {
        if let Some(hover_pos) = ui.input(|i| i.pointer.hover_pos()) {
            if find_nearest_kp(ann, state, hover_pos).is_some() {
                CursorIcon::PointingHand
            } else {
                CursorIcon::Default
            }
        } else {
            CursorIcon::Default
        }
    } else {
        CursorIcon::Default
    };
    ui.ctx().set_cursor_icon(cursor);

    action
}

/// Find the nearest visible keypoint within grab radius.
fn find_nearest_kp(ann: &FrameAnnotation, state: &CanvasState, pos: Pos2) -> Option<String> {
    let mut best: Option<(String, f32)> = None;

    for &name in &KP_NAMES {
        let Some(kp) = ann.keypoint(name) else {
            continue;
        };
        if !kp.visible || kp.x.is_none() {
            continue;
        }
        let pt = state.img_to_widget(kp.x.unwrap(), kp.y.unwrap());
        let dist = pos.distance(pt);
        if dist < KP_GRAB_RADIUS && best.as_ref().is_none_or(|(_, d)| dist < *d) {
            best = Some((name.to_string(), dist));
        }
    }

    best.map(|(name, _)| name)
}

/// Apply a keypoint position change (or removal if None).
pub fn apply_kp_position(ann: &mut FrameAnnotation, name: &str, x: Option<f64>, y: Option<f64>) {
    if let Some(kp) = ann.keypoint_mut(name) {
        kp.x = x;
        kp.y = y;
        kp.visible = x.is_some() && y.is_some();
    }
    ann.recompute_angles();
}
