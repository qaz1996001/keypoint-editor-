/// EditorCore — state+logic layer for the keypoint editor.
///
/// This module contains all editor business logic extracted from `EditorApp`,
/// with no egui panel or layout code. It is intended to be driven by any UI
/// layer (HUD, classic controls, tests).
///
/// The view-shared fields (`canvas_state`, `texture`, `img_size`,
/// `show_close_dialog`) live here so that toggling between Classic and HUD
/// views preserves zoom/pan/selected-keypoint/loaded-frame state without
/// reconstructing `EditorCore`.
///
/// # Design notes
/// - All methods that mutate state return `()` and set `self.dirty` as a side-effect.
/// - Status messages are stored as `Option<(String, std::time::Instant)>` and expire
///   after `STATUS_MESSAGE_TTL_SECS` seconds (queried via `active_status_message`).
/// - `load_current_image` owns the texture load; it requires an `egui::Context`
///   because texture upload is a GPU/egui operation.
use eframe::egui;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use crate::angles;
use crate::canvas::{CanvasState, apply_kp_position};
use crate::data::{Classification, FrameAnnotation, Status};
use crate::undo::{MoveKeypointCommand, UndoStack};
use crate::{csv_io, data};

// ── Constants ──────────────────────────────────────────────────────────────────

/// Delta-CVA magnitude above which a frame is auto-classified as Extension.
pub const AUTO_CLASSIFY_THRESHOLD: f64 = 5.0;

/// How long (seconds) a status message remains visible.
pub const STATUS_MESSAGE_TTL_SECS: u64 = 5;

// ── EditorCore ─────────────────────────────────────────────────────────────────

pub struct EditorCore {
    pub session_dir: PathBuf,
    pub annotations: Vec<FrameAnnotation>,
    pub current_idx: usize,
    pub dirty: bool,

    /// View-shared canvas state (zoom, pan, selected keypoint, placement mode).
    /// Owned here so Classic↔HUD toggle preserves the full view state.
    pub canvas_state: CanvasState,

    pub undo_stack: UndoStack,

    /// Current frame's GPU texture handle. `None` when not yet loaded or after
    /// a frame change (reload triggered by `load_current_image`).
    pub texture: Option<egui::TextureHandle>,

    /// Pixel dimensions `[width, height]` of the loaded image.
    pub img_size: Option<[f32; 2]>,

    /// Index of the frame whose texture is currently uploaded to the GPU.
    /// `None` means no frame has been loaded yet or the index was cleared after
    /// a navigation event (triggers a reload on the next `load_current_image` call).
    pub loaded_frame_idx: Option<usize>,

    // Baseline CVA / HTA — mean of frames classified as Natural.
    pub baseline_cva: Option<f64>,
    pub baseline_hta: Option<f64>,

    /// Temporary status message (text, creation time).
    pub status_message: Option<(String, Instant)>,

    /// Whether the "unsaved changes" close-confirmation dialog is visible.
    /// State lives here so the HUD and Classic views share the same flag.
    pub show_close_dialog: bool,

    /// Cached count of frames whose status is `Confirmed` or `Corrected`.
    /// Updated by `recompute_counts()` after every mutation that can change
    /// status or classification.  O(1) access via `progress_counts()` /
    /// `unchecked_count()`.
    cached_checked: usize,

    /// Cached count of frames whose classification is `Natural`.
    /// Updated by `recompute_counts()`.  O(1) access via `natural_count()`.
    cached_natural: usize,
}

impl EditorCore {
    /// Create a new `EditorCore` for the given session directory.
    ///
    /// Loads annotations from CSV (hybrid or legacy), computes the baseline from
    /// any existing Natural-classified frames, and recomputes all delta angles.
    pub fn new(session_dir: PathBuf) -> Self {
        let mut annotations = data::load_session(&session_dir).unwrap_or_default();
        let (baseline_cva, baseline_hta) = data::compute_baseline(&annotations);
        data::recompute_all_deltas(&mut annotations, baseline_cva, baseline_hta);
        let mut core = Self {
            session_dir,
            annotations,
            current_idx: 0,
            dirty: false,
            canvas_state: CanvasState::default(),
            undo_stack: UndoStack::new(),
            texture: None,
            img_size: None,
            loaded_frame_idx: None,
            baseline_cva,
            baseline_hta,
            status_message: None,
            show_close_dialog: false,
            cached_checked: 0,
            cached_natural: 0,
        };
        core.recompute_counts();
        core
    }

    // ── Navigation ────────────────────────────────────────────────────────────

    /// Navigate to an arbitrary frame index.
    ///
    /// Silently ignores out-of-range indices. Clears `loaded_frame_idx` to
    /// signal the UI that a new texture should be loaded.
    pub fn goto_frame(&mut self, idx: usize) {
        if idx < self.annotations.len() {
            self.current_idx = idx;
            self.loaded_frame_idx = None; // force reload
        }
    }

    /// Jump to the next frame whose status is not checked (Confirmed / Corrected),
    /// wrapping around from the end back to the beginning (but never returning to
    /// the current index if everything before it is checked).
    pub fn goto_next_unchecked(&mut self) {
        let start = self.current_idx + 1;
        for i in start..self.annotations.len() {
            if !self.annotations[i].status.is_checked() {
                self.goto_frame(i);
                return;
            }
        }
        // Wrap around
        for i in 0..self.current_idx {
            if !self.annotations[i].status.is_checked() {
                self.goto_frame(i);
                return;
            }
        }
    }

    /// Jump to the previous frame whose status is not checked (before the current
    /// index, scanning backwards). Does nothing if `current_idx == 0`.
    pub fn goto_prev_unchecked(&mut self) {
        if self.current_idx == 0 {
            return;
        }
        for i in (0..self.current_idx).rev() {
            if !self.annotations[i].status.is_checked() {
                self.goto_frame(i);
                return;
            }
        }
    }

    // ── Image loading ─────────────────────────────────────────────────────────

    /// Load (or reload) the texture for `current_idx` into `self.texture`.
    ///
    /// Early-returns if `loaded_frame_idx == Some(current_idx)` (already up to
    /// date) or if there are no annotations.  On success sets `self.texture`,
    /// `self.img_size`, and `self.loaded_frame_idx`.  On any I/O or decode
    /// failure the texture fields are left as `None`.
    ///
    /// Mirrors `EditorApp::load_current_image` from `app.rs` verbatim.
    pub fn load_current_image(&mut self, ctx: &egui::Context) {
        if self.annotations.is_empty() {
            return;
        }
        if self.loaded_frame_idx == Some(self.current_idx) {
            return; // Already loaded
        }

        let ann = &self.annotations[self.current_idx];
        let img_path = data::find_image_path(&self.session_dir, &ann.image_name);

        self.texture = None;
        self.img_size = None;

        if let Some(path) = img_path
            && let Ok(img_data) = std::fs::read(&path)
            && let Ok(img) = image::load_from_memory(&img_data)
        {
            let rgba = img.to_rgba8();
            let size = [rgba.width() as usize, rgba.height() as usize];
            let pixels = rgba.into_raw();
            let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
            let texture = ctx.load_texture(
                format!("frame_{}", self.current_idx),
                color_image,
                egui::TextureOptions::LINEAR,
            );
            self.img_size = Some([size[0] as f32, size[1] as f32]);
            self.texture = Some(texture);
        }

        self.loaded_frame_idx = Some(self.current_idx);
    }

    /// Mark the image for `current_idx` as loaded (used by tests to drive
    /// load-state without an egui context).
    #[allow(dead_code)]
    pub fn mark_image_loaded(&mut self) {
        self.loaded_frame_idx = Some(self.current_idx);
    }

    /// Return `true` if the UI should (re)load the image for `current_idx`.
    #[allow(dead_code)]
    pub fn needs_image_load(&self) -> bool {
        if self.annotations.is_empty() {
            return false;
        }
        self.loaded_frame_idx != Some(self.current_idx)
    }

    // ── Editing actions ───────────────────────────────────────────────────────

    /// Confirm the current frame (Unchecked → Confirmed) and advance to the next frame.
    ///
    /// Only Unchecked frames have their status promoted; Confirmed / Corrected frames
    /// are left unchanged. In both cases the editor advances to the next frame.
    pub fn confirm_current(&mut self) {
        if let Some(ann) = self.annotations.get_mut(self.current_idx)
            && ann.status == Status::Unchecked
        {
            ann.status = Status::Confirmed;
            self.dirty = true;
        }
        // Advance to next frame
        if self.current_idx + 1 < self.annotations.len() {
            self.goto_frame(self.current_idx + 1);
        }
        self.recompute_counts();
    }

    /// Save the session to disk (CSV). Sets `dirty = false` on success and posts a
    /// "Saved!" status message. On failure, logs to stderr and leaves `dirty` unchanged.
    pub fn save(&mut self) {
        if let Err(e) = csv_io::save_session(&self.session_dir, &self.annotations) {
            eprintln!("Save error: {e}");
        } else {
            self.dirty = false;
            self.status_message = Some(("Saved!".to_string(), Instant::now()));
        }
    }

    /// Apply the last undo command (restore old keypoint position).
    pub fn do_undo(&mut self) {
        if let Some(cmd) = self.undo_stack.undo() {
            let cmd = cmd.clone();
            if cmd.frame_idx < self.annotations.len() {
                let ann = &mut self.annotations[cmd.frame_idx];
                apply_kp_position(ann, &cmd.kp_name, cmd.old_x, cmd.old_y);
                self.dirty = true;
            }
        }
        self.recompute_counts();
    }

    /// Apply the next redo command (restore new keypoint position).
    pub fn do_redo(&mut self) {
        if let Some(cmd) = self.undo_stack.redo() {
            let cmd = cmd.clone();
            if cmd.frame_idx < self.annotations.len() {
                let ann = &mut self.annotations[cmd.frame_idx];
                apply_kp_position(ann, &cmd.kp_name, cmd.new_x, cmd.new_y);
                self.dirty = true;
            }
        }
        self.recompute_counts();
    }

    /// Delete (set to None) the currently selected keypoint in the current frame.
    ///
    /// Reads `self.canvas_state.selected_kp` to determine which keypoint to
    /// delete.  The deletion is recorded on the undo stack. The frame status is
    /// set to Corrected.  Does nothing if the keypoint is already invisible /
    /// missing.
    ///
    /// Mirrors `EditorApp::delete_selected_kp` from `app.rs` verbatim.
    pub fn delete_selected_kp(&mut self) {
        let kp_name = self.canvas_state.selected_kp.clone();
        if let Some(ann) = self.annotations.get(self.current_idx)
            && let Some(kp) = ann.keypoint(&kp_name)
            && kp.visible
            && kp.x.is_some()
        {
            let old_x = kp.x;
            let old_y = kp.y;
            self.undo_stack.push(MoveKeypointCommand {
                frame_idx: self.current_idx,
                kp_name: kp_name.clone(),
                old_x,
                old_y,
                new_x: None,
                new_y: None,
            });
            let ann = &mut self.annotations[self.current_idx];
            apply_kp_position(ann, &kp_name, None, None);
            ann.status = Status::Corrected;
            self.dirty = true;
        }
        self.recompute_counts();
    }

    /// Recompute the baseline CVA / HTA from all Natural-classified frames and
    /// refresh all delta angles. Called automatically after any classification change.
    pub fn update_baseline(&mut self) {
        let (b_cva, b_hta) = data::compute_baseline(&self.annotations);
        self.baseline_cva = b_cva;
        self.baseline_hta = b_hta;
        data::recompute_all_deltas(&mut self.annotations, b_cva, b_hta);
    }

    /// Set the classification of the current frame.
    ///
    /// Guard: `Classification::Natural` is rejected when the current frame has no
    /// valid CVA (ear or C7 invisible / missing). In that case a status message is
    /// set and the method returns without modifying the annotation.
    ///
    /// On success the baseline is recomputed and a descriptive status message is set.
    pub fn set_classification(&mut self, cls: Classification) {
        let Some(ann) = self.annotations.get(self.current_idx) else {
            return;
        };

        // Guard: cannot mark Natural if CVA is None
        if cls == Classification::Natural && ann.cva.is_none() {
            self.status_message = Some((
                "Cannot mark as natural: no valid CVA!".to_string(),
                Instant::now(),
            ));
            return;
        }

        let ann = &mut self.annotations[self.current_idx];
        ann.classification = cls.clone();
        self.dirty = true;
        self.update_baseline();

        // Build status message
        let n_natural = self
            .annotations
            .iter()
            .filter(|a| a.classification == Classification::Natural)
            .count();
        let msg = match &cls {
            Classification::Natural => {
                if let Some(bc) = self.baseline_cva {
                    format!("Marked natural ({n_natural} total, mean CVA={bc:.1})")
                } else {
                    format!("Marked natural ({n_natural} total)")
                }
            }
            Classification::None => "Classification cleared".to_string(),
            _ => format!("Classified as [{}]", cls.as_str()),
        };
        self.status_message = Some((msg, Instant::now()));
        self.recompute_counts();
    }

    /// Auto-classify all non-Natural frames based on their delta-CVA relative to
    /// the current baseline.
    ///
    /// Requires at least one Natural frame to have been marked first; if
    /// `baseline_cva` is `None` a status message is set and the method returns
    /// without changes.
    ///
    /// Classification rules (delta_cva = current CVA − baseline CVA):
    ///
    /// Facing direction is auto-detected from ear_x vs c7_x majority:
    /// - **Right-facing** (ear_x > c7_x): `delta_cva < -5` → Flexion, `> +5` → Extension
    /// - **Left-facing** (ear_x < c7_x): `delta_cva > +5` → Flexion, `< -5` → Extension
    /// - `|delta_cva| <= 5` → Natural
    /// - `delta_cva == None` → Classification::None
    pub fn auto_classify(&mut self) {
        if self.baseline_cva.is_none() {
            self.status_message = Some((
                "Set at least one natural frame first! (press 1)".to_string(),
                Instant::now(),
            ));
            return;
        }

        // Detect facing direction from majority of frames' ear_x vs c7_x
        let facing_right = self.detect_facing_right();
        let facing_str = if facing_right { "right" } else { "left" };

        let mut classified = 0;
        for ann in &mut self.annotations {
            if ann.classification == Classification::Natural {
                continue;
            }
            match ann.delta_cva {
                None => {
                    ann.classification = Classification::None;
                }
                Some(d) => {
                    // Right-facing: negative delta = flexion (head forward, CVA decreased)
                    // Left-facing: positive delta = flexion (sign is inverted)
                    let is_flexion = if facing_right {
                        d < -AUTO_CLASSIFY_THRESHOLD
                    } else {
                        d > AUTO_CLASSIFY_THRESHOLD
                    };
                    let is_extension = if facing_right {
                        d > AUTO_CLASSIFY_THRESHOLD
                    } else {
                        d < -AUTO_CLASSIFY_THRESHOLD
                    };

                    if is_flexion {
                        ann.classification = Classification::Flexion;
                    } else if is_extension {
                        ann.classification = Classification::Extension;
                    } else {
                        ann.classification = Classification::Natural;
                    }
                    classified += 1;
                }
            }
        }

        self.update_baseline();
        self.dirty = true;
        self.status_message = Some((
            format!("Auto-classified {classified} frames (threshold: 5 deg, facing: {facing_str})"),
            Instant::now(),
        ));
        self.recompute_counts();
    }

    /// Detect facing direction from the majority of frames.
    /// Returns `true` if facing right (ear_x > c7_x for most frames).
    fn detect_facing_right(&self) -> bool {
        let mut right_count = 0i32;
        let mut left_count = 0i32;
        for ann in &self.annotations {
            if ann.ear.visible
                && ann.c7.visible
                && let Some(ear_x) = ann.ear.x
                && let Some(c7_x) = ann.c7.x
            {
                if ear_x > c7_x {
                    right_count += 1;
                } else {
                    left_count += 1;
                }
            }
        }
        right_count >= left_count
    }

    // ── Accessor helpers (used by the HUD info bar / controls) ────────────────

    /// Return the FHD string for the current frame's info bar.
    ///
    /// FHD = horizontal pixel distance between ear and C7.
    /// Returns `"--"` when either keypoint is invisible or has no coordinates.
    pub fn current_fhd_str(&self) -> String {
        let Some(ann) = self.annotations.get(self.current_idx) else {
            return "--".to_string();
        };
        if ann.ear.visible && ann.c7.visible && ann.ear.x.is_some() && ann.c7.x.is_some() {
            let fhd = angles::compute_fhd(
                ann.ear.x.unwrap(),
                ann.ear.y.unwrap(),
                ann.c7.x.unwrap(),
                ann.c7.y.unwrap(),
            );
            format!("{fhd:.1}")
        } else {
            "--".to_string()
        }
    }

    /// Scan all annotations once and update `cached_checked` and
    /// `cached_natural`.  Must be called at the end of every `EditorCore`
    /// method — and at every external mutation point in the UI views — that
    /// can change a frame's `status` or `classification`.
    pub fn recompute_counts(&mut self) {
        let mut checked = 0usize;
        let mut natural = 0usize;
        for ann in &self.annotations {
            if ann.status.is_checked() {
                checked += 1;
            }
            if ann.classification == Classification::Natural {
                natural += 1;
            }
        }
        self.cached_checked = checked;
        self.cached_natural = natural;
    }

    /// Return the number of frames classified as `Classification::Natural`.
    ///
    /// O(1) — reads the cached counter kept current by `recompute_counts()`.
    pub fn natural_count(&self) -> usize {
        self.cached_natural
    }

    /// Return `(checked_count, total_count)` for the progress bar.
    ///
    /// A frame is "checked" if its status is `Confirmed` or `Corrected`.
    /// O(1) — `checked_count` reads the cached counter; `total_count` is
    /// `annotations.len()`.
    pub fn progress_counts(&self) -> (usize, usize) {
        (self.cached_checked, self.annotations.len())
    }

    /// Return the number of frames that are still unchecked.
    ///
    /// O(1) — derived from the cached counter.
    pub fn unchecked_count(&self) -> usize {
        self.annotations.len() - self.cached_checked
    }

    /// Return the active status message text if it is still within the TTL window,
    /// or `None` if there is no message or it has expired.
    pub fn active_status_message(&self) -> Option<&str> {
        if let Some((ref msg, created)) = self.status_message
            && created.elapsed() < Duration::from_secs(STATUS_MESSAGE_TTL_SECS)
        {
            return Some(msg.as_str());
        }
        None
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;
    use crate::data::{Classification, FrameAnnotation, KeypointData, Status};
    use std::collections::HashMap;

    // ── Fixture helpers ────────────────────────────────────────────────────────

    /// Build a minimal `FrameAnnotation` with both ear and C7 visible so that CVA
    /// can be computed.
    fn make_ann_with_cva(
        name: &str,
        ear: (f64, f64),
        c7: (f64, f64),
        status: Status,
        cls: Classification,
    ) -> FrameAnnotation {
        let mut ann = FrameAnnotation {
            image_name: name.to_string(),
            eye: KeypointData {
                x: Some(ear.0 + 30.0),
                y: Some(ear.1 - 20.0),
                visible: true,
                conf: None,
            },
            ear: KeypointData {
                x: Some(ear.0),
                y: Some(ear.1),
                visible: true,
                conf: None,
            },
            c7: KeypointData {
                x: Some(c7.0),
                y: Some(c7.1),
                visible: true,
                conf: None,
            },
            cva: None,
            hta: None,
            delta_cva: None,
            delta_hta: None,
            status,
            classification: cls,
            extra_keypoints: HashMap::new(),
            raw_extra_fields: HashMap::new(),
        };
        ann.recompute_angles();
        ann
    }

    /// Build an annotation with no C7 (CVA will be None).
    fn make_ann_no_cva(name: &str, status: Status) -> FrameAnnotation {
        FrameAnnotation {
            image_name: name.to_string(),
            eye: KeypointData {
                x: Some(100.0),
                y: Some(80.0),
                visible: true,
                conf: None,
            },
            ear: KeypointData {
                x: Some(100.0),
                y: Some(100.0),
                visible: true,
                conf: None,
            },
            c7: KeypointData {
                x: None,
                y: None,
                visible: false,
                conf: None,
            },
            cva: None,
            hta: None,
            delta_cva: None,
            delta_hta: None,
            status,
            classification: Classification::None,
            extra_keypoints: HashMap::new(),
            raw_extra_fields: HashMap::new(),
        }
    }

    /// Build an `EditorCore` directly from a list of annotations (bypasses disk I/O).
    fn make_core(anns: Vec<FrameAnnotation>) -> EditorCore {
        let (b_cva, b_hta) = data::compute_baseline(&anns);
        let mut core = EditorCore {
            session_dir: PathBuf::from("/tmp/test_session"),
            annotations: anns,
            current_idx: 0,
            dirty: false,
            canvas_state: crate::canvas::CanvasState::default(),
            undo_stack: UndoStack::new(),
            texture: None,
            img_size: None,
            loaded_frame_idx: None,
            baseline_cva: b_cva,
            baseline_hta: b_hta,
            status_message: None,
            show_close_dialog: false,
            cached_checked: 0,
            cached_natural: 0,
        };
        data::recompute_all_deltas(&mut core.annotations, b_cva, b_hta);
        core.recompute_counts();
        core
    }

    // ── confirm_current ────────────────────────────────────────────────────────

    #[test]
    fn confirm_current_advances_to_next_frame() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (105.0, 100.0),
                (82.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        assert_eq!(core.current_idx, 0);

        core.confirm_current();

        assert_eq!(core.current_idx, 1, "should have advanced to frame 1");
    }

    #[test]
    fn confirm_current_only_sets_confirmed_when_unchecked() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (105.0, 100.0),
                (82.0, 200.0),
                Status::Corrected,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);

        // Confirm frame 0 (Unchecked → Confirmed)
        core.confirm_current();
        assert_eq!(core.annotations[0].status, Status::Confirmed);
        assert!(core.dirty);

        // Now at frame 1 (Corrected); confirm should NOT change it to Confirmed
        core.dirty = false;
        core.confirm_current();
        assert_eq!(
            core.annotations[1].status,
            Status::Corrected,
            "Corrected frame must NOT be demoted to Confirmed"
        );
        // dirty should not be set since status was not changed
        assert!(!core.dirty);
    }

    #[test]
    fn confirm_current_does_not_advance_past_last_frame() {
        let anns = vec![make_ann_with_cva(
            "f1.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::None,
        )];
        let mut core = make_core(anns);
        core.confirm_current();
        // Should still be at index 0 (only one frame)
        assert_eq!(core.current_idx, 0);
        assert_eq!(core.annotations[0].status, Status::Confirmed);
    }

    // ── set_classification ─────────────────────────────────────────────────────

    #[test]
    fn set_classification_natural_rejected_when_cva_none() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);

        core.set_classification(Classification::Natural);

        // Classification must remain None (the guard fired)
        assert_eq!(core.annotations[0].classification, Classification::None);
        // Status message should be set
        assert!(core.status_message.is_some());
        let msg = core.status_message.as_ref().unwrap().0.as_str();
        assert!(
            msg.contains("Cannot mark as natural"),
            "expected guard message, got: {msg}"
        );
        // dirty must NOT be set
        assert!(!core.dirty);
    }

    #[test]
    fn set_classification_natural_accepted_when_cva_present() {
        let anns = vec![make_ann_with_cva(
            "f1.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::None,
        )];
        let mut core = make_core(anns);

        core.set_classification(Classification::Natural);

        assert_eq!(core.annotations[0].classification, Classification::Natural);
        assert!(core.dirty);
    }

    #[test]
    fn set_classification_flexion_and_extension_accepted_without_cva() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);

        core.set_classification(Classification::Flexion);
        assert_eq!(core.annotations[0].classification, Classification::Flexion);

        core.set_classification(Classification::Extension);
        assert_eq!(
            core.annotations[0].classification,
            Classification::Extension
        );
    }

    // ── undo / redo ────────────────────────────────────────────────────────────

    #[test]
    fn undo_redo_restore_exact_coords() {
        let ann = make_ann_with_cva(
            "f1.jpg",
            (100.0, 200.0), // ear
            (80.0, 350.0),  // c7
            Status::Unchecked,
            Classification::None,
        );
        let mut core = make_core(vec![ann]);

        // Simulate a keypoint move via undo stack
        let old_x = core.annotations[0].ear.x;
        let old_y = core.annotations[0].ear.y;
        let new_x = Some(110.0_f64);
        let new_y = Some(210.0_f64);

        // Apply the move
        apply_kp_position(&mut core.annotations[0], "ear", new_x, new_y);
        core.undo_stack.push(MoveKeypointCommand {
            frame_idx: 0,
            kp_name: "ear".to_string(),
            old_x,
            old_y,
            new_x,
            new_y,
        });
        core.dirty = true;

        // Verify move applied
        assert_eq!(core.annotations[0].ear.x, new_x);

        // Undo: should restore old position
        core.do_undo();
        assert_eq!(core.annotations[0].ear.x, old_x, "undo must restore old x");
        assert_eq!(core.annotations[0].ear.y, old_y, "undo must restore old y");

        // Redo: should reapply new position
        core.do_redo();
        assert_eq!(core.annotations[0].ear.x, new_x, "redo must restore new x");
        assert_eq!(core.annotations[0].ear.y, new_y, "redo must restore new y");
    }

    #[test]
    fn undo_empty_stack_is_noop() {
        let anns = vec![make_ann_with_cva(
            "f1.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::None,
        )];
        let mut core = make_core(anns);
        let original_x = core.annotations[0].ear.x;

        core.do_undo(); // should not panic or change state
        assert_eq!(core.annotations[0].ear.x, original_x);
    }

    #[test]
    fn redo_empty_stack_is_noop() {
        let anns = vec![make_ann_with_cva(
            "f1.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::None,
        )];
        let mut core = make_core(anns);
        let original_x = core.annotations[0].ear.x;

        core.do_redo(); // should not panic or change state
        assert_eq!(core.annotations[0].ear.x, original_x);
    }

    // ── auto_classify ──────────────────────────────────────────────────────────

    /// Build a 5-frame fixture for auto_classify tests.
    ///
    /// The frames have delta_cva values: 0 (natural), -8 (flexion), +8 (extension),
    /// -3 (natural by threshold), +3 (natural by threshold).
    fn make_auto_classify_fixture() -> EditorCore {
        // Frame 0: natural baseline (delta = 0)
        let f0 = make_ann_with_cva(
            "f0.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::Natural,
        );
        // Build remaining frames with crafted CVA values.
        // CVA for f0: computed by angles::compute_cva(100,100, 80,200)
        //   dx=20, dy=100 → atan2(100,20) ≈ 78.69°
        // We set ear/c7 to produce specific delta_cva when we set baseline = 78.69.
        // Easiest: just set cva directly and delta_cva manually since make_core sets them via recompute.
        // Instead, let's build annotations with hand-crafted CVA and let recompute_all_deltas handle deltas.

        // baseline CVA ≈ 78.69
        // We want frames with CVA = 78.69-8, 78.69+8, 78.69-3, 78.69+3
        // Use fake coordinates that produce close-enough values, but it's simpler
        // to set cva directly and skip coordinate-based recompute for the test frames.

        // Actually, we can't set cva directly without valid keypoints because
        // recompute_all_deltas reads ann.cva. We CAN pre-set cva in the struct and
        // call recompute_all_deltas; it won't re-derive cva from keypoints.

        let make_frame = |name: &str, cva: f64, cls: Classification| -> FrameAnnotation {
            FrameAnnotation {
                image_name: name.to_string(),
                eye: KeypointData::default(),
                ear: KeypointData::default(),
                c7: KeypointData::default(),
                cva: Some(cva),
                hta: None,
                delta_cva: None,
                delta_hta: None,
                status: Status::Unchecked,
                classification: cls,
                extra_keypoints: HashMap::new(),
                raw_extra_fields: HashMap::new(),
            }
        };

        let baseline_cva = 78.69_f64;
        // delta_cva = current - baseline
        // flexion  (delta = -8): cva = 70.69
        // extension (delta = +8): cva = 86.69
        // natural_low (delta = -3): cva = 75.69
        // natural_high (delta = +3): cva = 81.69
        let anns = vec![
            // Frame 0: Natural with hand-set CVA matching baseline
            {
                let a = FrameAnnotation {
                    image_name: "f0.jpg".to_string(),
                    eye: KeypointData::default(),
                    ear: KeypointData::default(),
                    c7: KeypointData::default(),
                    cva: Some(baseline_cva),
                    hta: None,
                    delta_cva: None,
                    delta_hta: None,
                    status: Status::Unchecked,
                    classification: Classification::Natural,
                    extra_keypoints: HashMap::new(),
                    raw_extra_fields: HashMap::new(),
                };
                let _ = f0; // silence unused
                a
            },
            make_frame("f1.jpg", baseline_cva - 8.0, Classification::None), // flexion
            make_frame("f2.jpg", baseline_cva + 8.0, Classification::None), // extension
            make_frame("f3.jpg", baseline_cva - 3.0, Classification::None), // natural (below threshold)
            make_frame("f4.jpg", baseline_cva + 3.0, Classification::None), // natural (below threshold)
        ];

        let (b_cva, b_hta) = data::compute_baseline(&anns); // only Natural frames → frame 0
        let mut core = EditorCore {
            session_dir: PathBuf::from("/tmp/auto_classify_test"),
            annotations: anns,
            current_idx: 0,
            dirty: false,
            canvas_state: crate::canvas::CanvasState::default(),
            undo_stack: UndoStack::new(),
            texture: None,
            img_size: None,
            loaded_frame_idx: None,
            baseline_cva: b_cva,
            baseline_hta: b_hta,
            status_message: None,
            show_close_dialog: false,
            cached_checked: 0,
            cached_natural: 0,
        };
        data::recompute_all_deltas(&mut core.annotations, b_cva, b_hta);
        core.recompute_counts();
        core
    }

    #[test]
    fn auto_classify_threshold_flexion_less_than_minus_5() {
        let mut core = make_auto_classify_fixture();
        core.auto_classify();
        // Frame 1: delta ≈ -8 < -5 → Flexion
        assert_eq!(
            core.annotations[1].classification,
            Classification::Flexion,
            "delta=-8 must be Flexion"
        );
    }

    #[test]
    fn auto_classify_threshold_extension_greater_than_plus_5() {
        let mut core = make_auto_classify_fixture();
        core.auto_classify();
        // Frame 2: delta ≈ +8 > +5 → Extension
        assert_eq!(
            core.annotations[2].classification,
            Classification::Extension,
            "delta=+8 must be Extension"
        );
    }

    #[test]
    fn auto_classify_threshold_natural_within_plus_minus_5() {
        let mut core = make_auto_classify_fixture();
        core.auto_classify();
        // Frames 3 and 4: |delta| = 3 ≤ 5 → Natural
        assert_eq!(
            core.annotations[3].classification,
            Classification::Natural,
            "delta=-3 (within ±5) must be Natural"
        );
        assert_eq!(
            core.annotations[4].classification,
            Classification::Natural,
            "delta=+3 (within ±5) must be Natural"
        );
    }

    #[test]
    fn auto_classify_no_baseline_sets_status_message() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);
        // No Natural frames → baseline_cva is None
        assert!(core.baseline_cva.is_none());

        core.auto_classify();

        // No classifications changed
        assert_eq!(core.annotations[0].classification, Classification::None);
        assert!(!core.dirty);
        // Status message should be set
        assert!(core.status_message.is_some());
    }

    #[test]
    fn auto_classify_natural_frames_are_skipped() {
        let mut core = make_auto_classify_fixture();
        core.auto_classify();
        // Frame 0 was Natural and should remain Natural
        assert_eq!(
            core.annotations[0].classification,
            Classification::Natural,
            "Natural frames must not be reclassified"
        );
    }

    // ── Accessor helpers ───────────────────────────────────────────────────────

    #[test]
    fn current_fhd_str_returns_value_when_ear_and_c7_visible() {
        // ear=(150,250), c7=(120,350) → fhd = |150-120| = 30.0
        let ann = make_ann_with_cva(
            "f.jpg",
            (150.0, 250.0),
            (120.0, 350.0),
            Status::Unchecked,
            Classification::None,
        );
        let core = make_core(vec![ann]);
        let fhd = core.current_fhd_str();
        assert_eq!(fhd, "30.0", "expected FHD=30.0, got: {fhd}");
    }

    #[test]
    fn current_fhd_str_returns_dashes_when_c7_missing() {
        let anns = vec![make_ann_no_cva("f.jpg", Status::Unchecked)];
        let core = make_core(anns);
        assert_eq!(core.current_fhd_str(), "--");
    }

    #[test]
    fn natural_count_counts_only_natural_frames() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::Natural,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::Flexion,
            ),
            make_ann_with_cva(
                "f3.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::Natural,
            ),
        ];
        let core = make_core(anns);
        assert_eq!(core.natural_count(), 2);
    }

    #[test]
    fn progress_counts_correct() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
            make_ann_with_cva(
                "f3.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Corrected,
                Classification::None,
            ),
        ];
        let core = make_core(anns);
        let (checked, total) = core.progress_counts();
        assert_eq!(checked, 2);
        assert_eq!(total, 3);
    }

    #[test]
    fn unchecked_count_is_total_minus_checked() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
        ];
        let core = make_core(anns);
        assert_eq!(core.unchecked_count(), 1);
    }

    #[test]
    fn active_status_message_returns_some_when_fresh() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);
        core.status_message = Some(("hello".to_string(), Instant::now()));
        assert_eq!(core.active_status_message(), Some("hello"));
    }

    #[test]
    fn active_status_message_returns_none_when_expired() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);
        // Simulate an expired message by using an instant in the past.
        let past = Instant::now()
            .checked_sub(Duration::from_secs(STATUS_MESSAGE_TTL_SECS + 1))
            .unwrap();
        core.status_message = Some(("old message".to_string(), past));
        assert_eq!(core.active_status_message(), None);
    }

    #[test]
    fn active_status_message_returns_none_when_no_message() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let core = make_core(anns);
        assert_eq!(core.active_status_message(), None);
    }

    // ── goto_next_unchecked / goto_prev_unchecked ─────────────────────────────

    #[test]
    fn goto_next_unchecked_skips_checked_frames() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
            make_ann_with_cva(
                "f3.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        // Start at 0, next unchecked after 0 is frame 2
        core.goto_next_unchecked();
        assert_eq!(core.current_idx, 2);
    }

    #[test]
    fn goto_next_unchecked_wraps_around() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
            make_ann_with_cva(
                "f3.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        core.current_idx = 2;
        // All after 2 are checked; wrap-around finds frame 0
        core.goto_next_unchecked();
        assert_eq!(core.current_idx, 0);
    }

    #[test]
    fn goto_prev_unchecked_goes_backwards() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Confirmed,
                Classification::None,
            ),
            make_ann_with_cva(
                "f3.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        core.current_idx = 2;
        // Prev unchecked before 2 is frame 0 (frame 1 is checked)
        core.goto_prev_unchecked();
        assert_eq!(core.current_idx, 0);
    }

    #[test]
    fn goto_prev_unchecked_does_nothing_at_zero() {
        let anns = vec![make_ann_with_cva(
            "f1.jpg",
            (100.0, 100.0),
            (80.0, 200.0),
            Status::Unchecked,
            Classification::None,
        )];
        let mut core = make_core(anns);
        core.goto_prev_unchecked();
        assert_eq!(core.current_idx, 0);
    }

    // ── delete_selected_kp ─────────────────────────────────────────────────────

    #[test]
    fn delete_selected_kp_removes_visible_keypoint() {
        let ann = make_ann_with_cva(
            "f1.jpg",
            (100.0, 200.0),
            (80.0, 350.0),
            Status::Unchecked,
            Classification::None,
        );
        let mut core = make_core(vec![ann]);

        assert!(core.annotations[0].ear.visible);
        // Set selected_kp before calling the parameterless version
        core.canvas_state.selected_kp = "ear".to_string();
        core.delete_selected_kp();

        assert!(
            !core.annotations[0].ear.visible,
            "ear should be invisible after delete"
        );
        assert!(
            core.annotations[0].ear.x.is_none(),
            "ear.x should be None after delete"
        );
        assert_eq!(core.annotations[0].status, Status::Corrected);
        assert!(core.dirty);
    }

    #[test]
    fn delete_selected_kp_noop_when_already_missing() {
        let anns = vec![make_ann_no_cva("f1.jpg", Status::Unchecked)];
        let mut core = make_core(anns);

        // Set selected_kp before calling the parameterless version
        core.canvas_state.selected_kp = "c7".to_string();
        core.delete_selected_kp(); // c7 already missing
        assert!(!core.dirty, "delete of missing kp must not mark dirty");
    }

    // ── needs_image_load / mark_image_loaded ──────────────────────────────────

    #[test]
    fn needs_image_load_true_after_goto_frame() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        core.mark_image_loaded();
        assert!(!core.needs_image_load());

        core.goto_frame(1);
        assert!(
            core.needs_image_load(),
            "after goto_frame, image needs reloading"
        );
    }

    // ── recompute_counts cache correctness ────────────────────────────────────

    /// Directly toggle a frame's status via raw field access (simulating a
    /// canvas mutation that bypasses EditorCore methods) and verify that
    /// `recompute_counts()` brings the cache back in sync.
    #[test]
    fn recompute_counts_reflects_external_status_change() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);

        // Baseline: both unchecked
        let (checked, total) = core.progress_counts();
        assert_eq!(checked, 0);
        assert_eq!(total, 2);
        assert_eq!(core.unchecked_count(), 2);

        // Simulate a canvas mutation: directly set status to Corrected
        core.annotations[0].status = Status::Corrected;

        // Cache is stale — call recompute_counts to refresh
        core.recompute_counts();

        let (checked, total) = core.progress_counts();
        assert_eq!(checked, 1, "one frame is now Corrected (checked)");
        assert_eq!(total, 2);
        assert_eq!(core.unchecked_count(), 1);
    }

    /// Verify natural_count cache is updated by recompute_counts.
    #[test]
    fn recompute_counts_reflects_classification_change() {
        let anns = vec![
            make_ann_with_cva(
                "f1.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
            make_ann_with_cva(
                "f2.jpg",
                (100.0, 100.0),
                (80.0, 200.0),
                Status::Unchecked,
                Classification::None,
            ),
        ];
        let mut core = make_core(anns);
        assert_eq!(core.natural_count(), 0);

        // Simulate external classification change
        core.annotations[0].classification = Classification::Natural;
        core.annotations[1].classification = Classification::Natural;

        core.recompute_counts();
        assert_eq!(core.natural_count(), 2, "both frames are now Natural");
    }
}
