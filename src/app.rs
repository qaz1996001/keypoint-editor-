/// Main editor window: image canvas + info bar + controls.
///
/// Layout: top info bar → canvas (center) → bottom controls (slider + buttons)

use eframe::egui;
use egui::Color32;
use std::path::PathBuf;

use crate::angles;
use crate::canvas::{self, CanvasState, apply_kp_position};
use crate::data::{self, Classification, FrameAnnotation, KP_NAMES, Status};
use crate::undo::{MoveKeypointCommand, UndoStack};

// ── UI Constants ──
const AUTO_CLASSIFY_THRESHOLD: f64 = 5.0;
pub const UI_SCALE: f32 = 1.35;
const WINDOW_SIZE: [f32; 2] = [1100.0, 750.0];
const CONTROLS_MIN_HEIGHT: f32 = 175.0;
const BTN_H: f32 = 28.0;
const BIG_BTN_H: f32 = 34.0;

pub struct EditorApp {
    session_dir: PathBuf,
    annotations: Vec<FrameAnnotation>,
    current_idx: usize,
    dirty: bool,

    canvas_state: CanvasState,
    undo_stack: UndoStack,

    // Image texture (current frame)
    texture: Option<egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    loaded_frame_idx: Option<usize>,

    // Baseline & classification
    baseline_cva: Option<f64>,
    baseline_hta: Option<f64>,

    // Temporary status message (text, created_at)
    status_message: Option<(String, std::time::Instant)>,

    // Close confirmation dialog
    show_close_dialog: bool,
}

impl EditorApp {
    pub fn new(session_dir: PathBuf) -> Self {
        let mut annotations = data::load_session(&session_dir).unwrap_or_default();
        let (baseline_cva, baseline_hta) = data::compute_baseline(&annotations);
        data::recompute_all_deltas(&mut annotations, baseline_cva, baseline_hta);
        Self {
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
        }
    }

    fn load_current_image(&mut self, ctx: &egui::Context) {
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

        if let Some(path) = img_path {
            if let Ok(img_data) = std::fs::read(&path) {
                if let Ok(img) = image::load_from_memory(&img_data) {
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
            }
        }

        self.loaded_frame_idx = Some(self.current_idx);
    }

    fn goto_frame(&mut self, idx: usize) {
        if idx < self.annotations.len() {
            self.current_idx = idx;
            self.loaded_frame_idx = None; // Force reload
        }
    }

    fn confirm_current(&mut self) {
        if let Some(ann) = self.annotations.get_mut(self.current_idx) {
            if ann.status == Status::Unchecked {
                ann.status = Status::Confirmed;
                self.dirty = true;
            }
        }
        // Advance to next frame
        if self.current_idx + 1 < self.annotations.len() {
            self.goto_frame(self.current_idx + 1);
        }
    }

    fn goto_next_unchecked(&mut self) {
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

    fn goto_prev_unchecked(&mut self) {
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

    fn save(&mut self) {
        if let Err(e) = data::save_session(&self.session_dir, &self.annotations) {
            eprintln!("Save error: {e}");
        } else {
            self.dirty = false;
            self.status_message = Some(("Saved!".to_string(), std::time::Instant::now()));
        }
    }

    fn do_undo(&mut self) {
        if let Some(cmd) = self.undo_stack.undo() {
            let cmd = cmd.clone();
            if cmd.frame_idx < self.annotations.len() {
                let ann = &mut self.annotations[cmd.frame_idx];
                apply_kp_position(ann, &cmd.kp_name, cmd.old_x, cmd.old_y);
                self.dirty = true;
            }
        }
    }

    fn do_redo(&mut self) {
        if let Some(cmd) = self.undo_stack.redo() {
            let cmd = cmd.clone();
            if cmd.frame_idx < self.annotations.len() {
                let ann = &mut self.annotations[cmd.frame_idx];
                apply_kp_position(ann, &cmd.kp_name, cmd.new_x, cmd.new_y);
                self.dirty = true;
            }
        }
    }

    fn delete_selected_kp(&mut self) {
        let kp_name = self.canvas_state.selected_kp.clone();
        if let Some(ann) = self.annotations.get(self.current_idx) {
            if let Some(kp) = ann.keypoint(&kp_name) {
                if kp.visible && kp.x.is_some() {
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
            }
        }
    }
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

    fn update_baseline(&mut self) {
        let (b_cva, b_hta) = data::compute_baseline(&self.annotations);
        self.baseline_cva = b_cva;
        self.baseline_hta = b_hta;
        data::recompute_all_deltas(&mut self.annotations, b_cva, b_hta);
    }

    fn set_classification(&mut self, cls: Classification) {
        let Some(ann) = self.annotations.get(self.current_idx) else { return };

        // Guard: cannot mark Natural if CVA is None
        if cls == Classification::Natural && ann.cva.is_none() {
            self.status_message = Some((
                "Cannot mark as natural: no valid CVA!".to_string(),
                std::time::Instant::now(),
            ));
            return;
        }

        let ann = &mut self.annotations[self.current_idx];
        ann.classification = cls.clone();
        self.dirty = true;
        self.update_baseline();

        // Status message
        let n_natural = self.annotations.iter()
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
        self.status_message = Some((msg, std::time::Instant::now()));
    }

    fn auto_classify(&mut self) {
        if self.baseline_cva.is_none() {
            self.status_message = Some((
                "Set at least one natural frame first! (press 1)".to_string(),
                std::time::Instant::now(),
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
                None => { ann.classification = Classification::None; }
                Some(d) => {
                    // Right-facing: negative delta = flexion (head forward)
                    // Left-facing: positive delta = flexion (sign inverted)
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
            std::time::Instant::now(),
        ));
    }

}

impl eframe::App for EditorApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // ── Close interception: warn if unsaved ──
        if ctx.input(|i| i.viewport().close_requested()) && self.dirty {
            ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            self.show_close_dialog = true;
        }

        if self.show_close_dialog {
            egui::Window::new("Unsaved Changes")
                .collapsible(false)
                .resizable(false)
                .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.label("You have unsaved changes. What do you want to do?");
                    ui.add_space(8.0);
                    ui.horizontal(|ui| {
                        if ui.button(egui::RichText::new("Save & Close").strong()).clicked() {
                            self.save();
                            self.show_close_dialog = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button("Discard & Close").clicked() {
                            self.show_close_dialog = false;
                            self.dirty = false;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }
                        if ui.button("Cancel").clicked() {
                            self.show_close_dialog = false;
                        }
                    });
                });
        }

        self.load_current_image(ctx);

        // Keyboard shortcuts
        ctx.input(|i| {
            if i.key_pressed(egui::Key::Space) {
                // Will handle after input block
            }
        });

        let space = ctx.input(|i| i.key_pressed(egui::Key::Space));
        let left = ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft));
        let right = ctx.input(|i| i.key_pressed(egui::Key::ArrowRight));
        let tab = ctx.input(|i| i.key_pressed(egui::Key::Tab));
        let delete = ctx.input(|i| i.key_pressed(egui::Key::Delete));
        let home = ctx.input(|i| i.key_pressed(egui::Key::Home));
        let ctrl_z = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Z));
        let ctrl_y = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::Y));
        let ctrl_s = ctx.input(|i| i.modifiers.ctrl && i.key_pressed(egui::Key::S));
        let key_1 = ctx.input(|i| i.key_pressed(egui::Key::Num1));
        let key_2 = ctx.input(|i| i.key_pressed(egui::Key::Num2));
        let key_3 = ctx.input(|i| i.key_pressed(egui::Key::Num3));
        let key_0 = ctx.input(|i| i.key_pressed(egui::Key::Num0));

        if space { self.confirm_current(); ctx.request_repaint(); }
        if left && self.current_idx > 0 { self.goto_frame(self.current_idx - 1); ctx.request_repaint(); }
        if right { self.goto_frame(self.current_idx + 1); ctx.request_repaint(); }
        if tab {
            self.canvas_state.select_next_kp();
            self.canvas_state.start_placing(&self.canvas_state.selected_kp.clone());
            self.status_message = Some((
                format!("Click on image to reposition [{}]...", self.canvas_state.selected_kp),
                std::time::Instant::now(),
            ));
            ctx.request_repaint();
        }
        if delete { self.delete_selected_kp(); ctx.request_repaint(); }
        if ctrl_z { self.do_undo(); ctx.request_repaint(); }
        if ctrl_y { self.do_redo(); ctx.request_repaint(); }
        if ctrl_s { self.save(); }
        if key_1 { self.set_classification(Classification::Natural); ctx.request_repaint(); }
        if key_2 { self.set_classification(Classification::Flexion); ctx.request_repaint(); }
        if key_3 { self.set_classification(Classification::Extension); ctx.request_repaint(); }
        if key_0 { self.set_classification(Classification::None); ctx.request_repaint(); }
        if home {
            if self.img_size.is_some() {
                // Reset view: clear user_adjusted so auto-fit resumes every frame
                self.canvas_state.user_adjusted = false;
            }
            ctx.request_repaint();
        }

        // ── Top panel: info bar ──
        egui::TopBottomPanel::top("info_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(ann) = self.annotations.get(self.current_idx) {
                    let cva_str = ann.cva.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                    let hta_str = ann.hta.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                    // FHD: horizontal pixel distance between ear and C7
                    let fhd_str = if ann.ear.visible && ann.c7.visible
                        && ann.ear.x.is_some() && ann.c7.x.is_some()
                    {
                        let fhd = angles::compute_fhd(
                            ann.ear.x.unwrap(), ann.ear.y.unwrap(),
                            ann.c7.x.unwrap(), ann.c7.y.unwrap(),
                        );
                        format!("{fhd:.1}")
                    } else {
                        "--".into()
                    };
                    ui.strong(format!("CVA: {cva_str}  HTA: {hta_str}  FHD: {fhd_str}"));

                    // Delta values
                    let dcva_str = ann.delta_cva.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                    let dhta_str = ann.delta_hta.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                    ui.label(format!("dCVA: {dcva_str}  dHTA: {dhta_str}"));
                    ui.separator();

                    // Confidence
                    for &name in &KP_NAMES {
                        if let Some(kp) = ann.keypoint(name) {
                            let conf = kp.conf.map(|c| format!("{c:.2}")).unwrap_or("--".into());
                            ui.colored_label(canvas::kp_color(name), format!("{name}:{conf}"));
                        }
                    }
                    ui.separator();

                    ui.label(format!(
                        "{} / {}",
                        self.current_idx + 1,
                        self.annotations.len()
                    ));
                    ui.separator();

                    let status_color = match ann.status {
                        Status::Unchecked => Color32::from_rgb(150, 150, 150),
                        Status::Confirmed => Color32::from_rgb(0, 180, 0),
                        Status::Corrected => Color32::from_rgb(255, 165, 0),
                    };
                    ui.colored_label(status_color, format!("[{}]", ann.status.as_str()));

                    // Classification label
                    if ann.classification.is_some() {
                        if let Some((r, g, b)) = ann.classification.color() {
                            ui.colored_label(
                                Color32::from_rgb(r, g, b),
                                format!("[{}]", ann.classification.as_str()),
                            );
                        }
                    }

                    // Baseline info
                    let n_natural = self.annotations.iter()
                        .filter(|a| a.classification == Classification::Natural)
                        .count();
                    if n_natural > 0 {
                        if let Some(bc) = self.baseline_cva {
                            ui.colored_label(
                                Color32::from_rgb(102, 153, 204),
                                format!("Baseline: {n_natural}f, CVA={bc:.1}"),
                            );
                        } else {
                            ui.label(format!("Baseline: {n_natural} frames"));
                        }
                    } else {
                        ui.label("Baseline: auto (1st frame)");
                    }

                    if self.dirty {
                        ui.colored_label(Color32::from_rgb(255, 100, 100), " [unsaved]");
                    }
                }
            });
        });

        // ── Collect data for bottom panel (before closures to avoid borrow conflicts) ──
        let kp_data: Vec<(String, bool, String, String)> = if let Some(ann) = self.annotations.get(self.current_idx) {
            KP_NAMES.iter().map(|&name| {
                let kp = ann.keypoint(name).unwrap();
                let coords = if kp.x.is_some() {
                    format!("{:.0},{:.0}", kp.x.unwrap(), kp.y.unwrap())
                } else {
                    "--".to_string()
                };
                let conf = kp.conf.map(|c| format!("{c:.2}")).unwrap_or("--".into());
                (name.to_string(), kp.visible, coords, conf)
            }).collect()
        } else {
            Vec::new()
        };
        let current_cls = self.annotations.get(self.current_idx)
            .map(|a| a.classification.clone())
            .unwrap_or_default();
        let selected_kp = self.canvas_state.selected_kp.clone();
        let checked_count = self.annotations.iter().filter(|a| a.status.is_checked()).count();
        let total_count = self.annotations.len();

        let mut new_selected_kp: Option<String> = None;
        let mut visibility_change: Option<(String, bool)> = None;
        let mut cls_action: Option<Classification> = None;
        let mut do_auto_classify = false;
        let mut nav_action: Option<&str> = None;
        let mut slider_goto: Option<usize> = None;

        // ── Bottom panel: two-column layout ──
        egui::TopBottomPanel::bottom("controls").min_height(CONTROLS_MIN_HEIGHT).show(ctx, |ui| {
            ui.columns(2, |cols| {
                // ═══ LEFT COLUMN: slider + progress + unchecked ═══
                let ui = &mut cols[0];

                // Row 1: slider
                let mut slider_val = self.current_idx as f64;
                let max = (self.annotations.len().max(1) - 1) as f64;
                if ui.add(egui::Slider::new(&mut slider_val, 0.0..=max).show_value(false)).changed() {
                    slider_goto = Some(slider_val as usize);
                }

                // Row 2: progress bar
                let pct = if total_count > 0 { checked_count as f32 / total_count as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(pct).text(format!("{checked_count}/{total_count}")));

                // Row 3: unchecked nav
                ui.horizontal(|ui| {
                    if ui.add_sized([120.0, BTN_H], egui::Button::new("<< Unchecked")).clicked() {
                        nav_action = Some("prev_unc");
                    }
                    if ui.add_sized([120.0, BTN_H], egui::Button::new("Unchecked >>")).clicked() {
                        nav_action = Some("next_unc");
                    }
                    let unchecked_count = total_count - checked_count;
                    ui.colored_label(Color32::from_rgb(192, 112, 0), format!("{unchecked_count} unchecked"));
                });

                // Row 4: shortcuts hint
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Space=Confirm  Tab=KP  1/2/3=Classify  0=Clear")
                        .color(Color32::from_rgb(100, 100, 100))
                );

                // Status message (5s timeout)
                if let Some((ref msg, created)) = self.status_message {
                    if created.elapsed().as_secs() < 5 {
                        ui.colored_label(Color32::from_rgb(220, 200, 80), msg);
                    }
                }

                // ═══ RIGHT COLUMN: nav + actions + classification + kp table ═══
                let ui = &mut cols[1];

                // Row 1: Prev / Next | Confirm (big green) / Save (blue)
                ui.horizontal(|ui| {
                    if ui.add_sized([70.0, BTN_H], egui::Button::new("< Prev")).clicked() {
                        nav_action = Some("prev");
                    }
                    if ui.add_sized([70.0, BTN_H], egui::Button::new("Next >")).clicked() {
                        nav_action = Some("next");
                    }
                    ui.add_space(8.0);
                    // ★ Primary: Confirm — large green filled button
                    let confirm_btn = egui::Button::new(
                        egui::RichText::new("Confirm").color(Color32::WHITE).strong()
                    ).fill(Color32::from_rgb(45, 125, 70));
                    if ui.add_sized([90.0, BIG_BTN_H], confirm_btn).clicked() {
                        nav_action = Some("confirm");
                    }
                    // ★ Primary: Save — blue filled button
                    let save_btn = egui::Button::new(
                        egui::RichText::new("Save").color(Color32::WHITE)
                    ).fill(Color32::from_rgb(50, 90, 160));
                    if ui.add_sized([70.0, BIG_BTN_H], save_btn).clicked() {
                        nav_action = Some("save");
                    }
                    if ui.add_sized([55.0, BTN_H], egui::Button::new("Undo")).clicked() {
                        nav_action = Some("undo");
                    }
                    if ui.add_sized([55.0, BTN_H], egui::Button::new("Redo")).clicked() {
                        nav_action = Some("redo");
                    }
                    if ui.add_sized([55.0, BTN_H], egui::Button::new("Reset")).clicked() {
                        nav_action = Some("reset_view");
                    }
                });

                // Row 2: Classification buttons — filled with distinct colors
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let cls_buttons: &[(&str, Classification, Color32)] = &[
                        ("1: Natural",   Classification::Natural,   Color32::from_rgb(51, 102, 153)),
                        ("2: Flexion",   Classification::Flexion,   Color32::from_rgb(153, 102, 51)),
                        ("3: Extension", Classification::Extension, Color32::from_rgb(102, 153, 51)),
                    ];
                    for (label, cls, fill) in cls_buttons {
                        let is_current = current_cls == *cls;
                        let btn = egui::Button::new(
                            egui::RichText::new(*label).color(Color32::WHITE).strong()
                        ).fill(if is_current { *fill } else {
                            Color32::from_rgb(fill.r() / 2, fill.g() / 2, fill.b() / 2)
                        });
                        if ui.add_sized([95.0, BTN_H], btn).clicked() {
                            cls_action = Some(cls.clone());
                        }
                    }
                    let clear_btn = egui::Button::new("0: Clear");
                    if ui.add_sized([65.0, BTN_H], clear_btn).clicked() {
                        cls_action = Some(Classification::None);
                    }
                    let auto_btn = egui::Button::new(
                        egui::RichText::new("Auto").color(Color32::from_rgb(200, 200, 200))
                    ).fill(Color32::from_rgb(70, 70, 70));
                    if ui.add_sized([55.0, BTN_H], auto_btn).clicked() {
                        do_auto_classify = true;
                    }
                });

                // Row 3: Keypoint table
                ui.add_space(2.0);
                use egui_extras::{Column, TableBuilder};
                let table = TableBuilder::new(ui)
                    .striped(true)
                    .sense(egui::Sense::click())
                    .column(Column::auto().at_least(30.0))   // checkbox
                    .column(Column::auto().at_least(50.0))   // name
                    .column(Column::auto().at_least(100.0))  // coords
                    .column(Column::auto().at_least(60.0));   // conf

                table
                    .header(22.0, |mut header| {
                        header.col(|ui| { ui.strong(""); });
                        header.col(|ui| { ui.strong("KP"); });
                        header.col(|ui| { ui.strong("X, Y"); });
                        header.col(|ui| { ui.strong("Conf"); });
                    })
                    .body(|mut body| {
                        for (name, visible, coords, conf) in &kp_data {
                            let is_selected = *name == selected_kp;
                            body.row(24.0, |mut row| {
                                row.set_selected(is_selected);
                                row.col(|ui| {
                                    let mut vis = *visible;
                                    if ui.checkbox(&mut vis, "").changed() {
                                        visibility_change = Some((name.clone(), vis));
                                    }
                                });
                                row.col(|ui| {
                                    let color = canvas::kp_color(name);
                                    ui.colored_label(color, egui::RichText::new(name).strong());
                                });
                                row.col(|ui| { ui.label(coords); });
                                row.col(|ui| {
                                    ui.colored_label(Color32::from_rgb(180, 180, 180), conf);
                                });

                                let row_resp = row.response();
                                if row_resp.clicked() {
                                    new_selected_kp = Some(name.clone());
                                }
                            });
                        }
                    });
            });
        });

        // ── Apply deferred actions ──
        if let Some(goto) = slider_goto {
            self.goto_frame(goto);
            ctx.request_repaint();
        }
        match nav_action {
            Some("prev") => { if self.current_idx > 0 { self.goto_frame(self.current_idx - 1); ctx.request_repaint(); } }
            Some("next") => { self.goto_frame(self.current_idx + 1); ctx.request_repaint(); }
            Some("prev_unc") => { self.goto_prev_unchecked(); ctx.request_repaint(); }
            Some("next_unc") => { self.goto_next_unchecked(); ctx.request_repaint(); }
            Some("confirm") => { self.confirm_current(); ctx.request_repaint(); }
            Some("save") => { self.save(); }
            Some("undo") => { self.do_undo(); ctx.request_repaint(); }
            Some("redo") => { self.do_redo(); ctx.request_repaint(); }
            Some("reset_view") => { self.canvas_state.user_adjusted = false; ctx.request_repaint(); }
            _ => {}
        }
        if let Some(cls) = cls_action {
            self.set_classification(cls);
            ctx.request_repaint();
        }
        if do_auto_classify {
            self.auto_classify();
            ctx.request_repaint();
        }
        if let Some(name) = new_selected_kp {
            self.canvas_state.selected_kp = name.clone();
            self.canvas_state.start_placing(&name);
            self.status_message = Some((
                format!("Click on image to reposition [{}]...", name),
                std::time::Instant::now(),
            ));
            ctx.request_repaint();
        }
        if let Some((name, vis)) = visibility_change {
            if let Some(ann) = self.annotations.get_mut(self.current_idx) {
                if let Some(kp) = ann.keypoint_mut(&name) {
                    kp.visible = vis;
                    // Keep x/y intact so re-enabling shows the original position
                }
                if !vis {
                    ann.status = Status::Corrected;
                }
                ann.recompute_angles();
                self.dirty = true;
            }
            ctx.request_repaint();
        }

        // ── Central panel: canvas ──
        egui::CentralPanel::default().show(ctx, |ui| {
            let ann = self.annotations.get_mut(self.current_idx);
            let action = canvas::draw_canvas(
                ui,
                &mut self.canvas_state,
                self.texture.as_ref(),
                self.img_size,
                ann,
                self.current_idx,
                &mut self.undo_stack,
            );

            if action.kp_moved || action.command_pushed {
                self.dirty = true;
            }
        });

        // Update baseline if a Natural frame's keypoints were moved
        // (checked after CentralPanel to avoid borrow issues)
        if let Some(ann) = self.annotations.get(self.current_idx) {
            if ann.classification == Classification::Natural && self.dirty {
                self.update_baseline();
            }
        }
    }
}

pub fn run_editor(session_dir: PathBuf) -> eframe::Result<()> {
    let dir_name = session_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(WINDOW_SIZE)
            .with_title(format!("Keypoint Editor - {dir_name}")),
        ..Default::default()
    };

    eframe::run_native(
        &format!("Keypoint Editor - {dir_name}"),
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(egui::Visuals::dark());
            cc.egui_ctx.set_pixels_per_point(UI_SCALE);
            crate::ui_util::setup_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(EditorApp::new(session_dir)))
        }),
    )
}
