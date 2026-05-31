#![allow(dead_code)]

/// `EditorCore` — extracted state and logic from `EditorApp`.
///
/// All UI-independent operations live here; view modules (`ui_classic`, `hud_editor`)
/// call these methods and render the results.

use eframe::egui;
use std::path::PathBuf;
use crate::canvas::CanvasState;
use crate::data::{Classification, FrameAnnotation};
use crate::undo::UndoStack;

pub const AUTO_CLASSIFY_THRESHOLD: f64 = 5.0;
pub const UI_SCALE: f32 = 1.35;
pub const WINDOW_SIZE: [f32; 2] = [1100.0, 750.0];
pub const CONTROLS_MIN_HEIGHT: f32 = 175.0;
pub const BTN_H: f32 = 28.0;
pub const BIG_BTN_H: f32 = 34.0;

pub struct EditorCore {
    pub session_dir: PathBuf,
    pub annotations: Vec<FrameAnnotation>,
    pub current_idx: usize,
    pub dirty: bool,
    pub canvas_state: CanvasState,
    pub undo_stack: UndoStack,
    pub texture: Option<egui::TextureHandle>,
    pub img_size: Option<[f32; 2]>,
    pub loaded_frame_idx: Option<usize>,
    pub baseline_cva: Option<f64>,
    pub baseline_hta: Option<f64>,
    pub status_message: Option<(String, std::time::Instant)>,
    pub show_close_dialog: bool,
}

impl EditorCore {
    pub fn new(session_dir: PathBuf) -> Self { todo!() }
    pub fn load_current_image(&mut self, ctx: &egui::Context) { todo!() }
    pub fn goto_frame(&mut self, idx: usize) { todo!() }
    pub fn goto_next_unchecked(&mut self) { todo!() }
    pub fn goto_prev_unchecked(&mut self) { todo!() }
    pub fn confirm_current(&mut self) { todo!() }
    pub fn save(&mut self) { todo!() }
    pub fn do_undo(&mut self) { todo!() }
    pub fn do_redo(&mut self) { todo!() }
    pub fn delete_selected_kp(&mut self) { todo!() }
    pub fn update_baseline(&mut self) { todo!() }
    pub fn set_classification(&mut self, cls: Classification) { todo!() }
    pub fn auto_classify(&mut self) { todo!() }
    pub fn current_fhd_str(&self) -> String { todo!() }
    pub fn natural_count(&self) -> usize { todo!() }
    pub fn progress_counts(&self) -> (usize, usize) { todo!() }
    pub fn unchecked_count(&self) -> usize { todo!() }
    pub fn active_status_message(&self) -> Option<&str> { todo!() }
}
