/// Classic (today's) UI layout.
///
/// `editor` = verbatim relocation of `app.rs update()` logic onto `EditorCore`.
/// `browser` = verbatim relocation of `session_browser.rs update()` logic onto `BrowserCore`.
///
/// View-local state (canvas, texture, close-dialog flag) is stored in a
/// `thread_local!` `RefCell` so it persists across frames without requiring extra
/// fields on the Shell structs or additional trait impls on `CanvasState`.
/// egui's event loop is single-threaded, so `RefCell` is safe here.
use eframe::egui;
use egui::Color32;

use crate::browser_core::BrowserCore;
use crate::canvas::{self, CanvasState};
use crate::data::{Classification, KP_NAMES, Status};
use crate::editor_core::EditorCore;
use crate::shell::ViewOutput;

// ── UI constants (mirrored from app.rs) ──────────────────────────────────────

const CONTROLS_MIN_HEIGHT: f32 = 175.0;
const BTN_H: f32 = 28.0;
const BIG_BTN_H: f32 = 34.0;

// ── Per-frame view-local state ────────────────────────────────────────────────

/// Persistent view-local state for the classic editor view.
///
/// Lives in a `thread_local!` `RefCell`; never crosses thread boundaries.
struct EditorViewState {
    canvas_state: CanvasState,
    texture: Option<egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    show_close_dialog: bool,
}

impl Default for EditorViewState {
    fn default() -> Self {
        Self {
            canvas_state: CanvasState::default(),
            texture: None,
            img_size: None,
            show_close_dialog: false,
        }
    }
}

thread_local! {
    static EDITOR_STATE: std::cell::RefCell<EditorViewState> =
        std::cell::RefCell::new(EditorViewState::default());
}

// ── editor ────────────────────────────────────────────────────────────────────

/// Render the classic editor layout.
///
/// Relocates `app.rs update()` (lines ~296–723) verbatim, operating on `core`
/// instead of `self`.  Canvas state, texture handle, image size, and the
/// close-dialog flag are stored in a `thread_local!` `RefCell`
/// (`EDITOR_STATE`) so they persist across frames without extra Shell fields.
///
/// Returns a `ViewOutput` with `toggle_requested = true` when the user
/// presses the "HUD" toggle button in the top info bar.
pub fn editor(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput {
    let mut output = ViewOutput::default();

    // ── Close interception: warn if unsaved ──
    if ctx.input(|i| i.viewport().close_requested()) && core.dirty {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        EDITOR_STATE.with(|s| s.borrow_mut().show_close_dialog = true);
    }

    let show_close = EDITOR_STATE.with(|s| s.borrow().show_close_dialog);
    if show_close {
        let mut close_action: Option<&str> = None;
        egui::Window::new("Unsaved Changes")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("You have unsaved changes. What do you want to do?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(egui::RichText::new("Save & Close").strong())
                        .clicked()
                    {
                        close_action = Some("save_close");
                    }
                    if ui.button("Discard & Close").clicked() {
                        close_action = Some("discard_close");
                    }
                    if ui.button("Cancel").clicked() {
                        close_action = Some("cancel");
                    }
                });
            });
        match close_action {
            Some("save_close") => {
                core.save();
                EDITOR_STATE.with(|s| s.borrow_mut().show_close_dialog = false);
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some("discard_close") => {
                EDITOR_STATE.with(|s| s.borrow_mut().show_close_dialog = false);
                core.dirty = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some("cancel") => {
                EDITOR_STATE.with(|s| s.borrow_mut().show_close_dialog = false);
            }
            _ => {}
        }
    }

    // ── Image loading (view responsibility) ──
    // `EditorCore` tracks whether the image needs (re)loading via
    // `needs_image_load()` / `mark_image_loaded()`.  Actual texture creation
    // lives here because it requires an `egui::Context`.
    if core.needs_image_load() {
        // Clear stale texture/size first
        EDITOR_STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.texture = None;
            st.img_size = None;
        });

        if !core.annotations.is_empty() {
            let ann = &core.annotations[core.current_idx];
            let img_path = crate::data::find_image_path(&core.session_dir, &ann.image_name);

            let mut new_texture: Option<egui::TextureHandle> = None;
            let mut new_img_size: Option<[f32; 2]> = None;

            if let Some(path) = img_path {
                if let Ok(img_data) = std::fs::read(&path) {
                    if let Ok(img) = image::load_from_memory(&img_data) {
                        let rgba = img.to_rgba8();
                        let size = [rgba.width() as usize, rgba.height() as usize];
                        let pixels = rgba.into_raw();
                        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, &pixels);
                        let texture = ctx.load_texture(
                            format!("frame_{}", core.current_idx),
                            color_image,
                            egui::TextureOptions::LINEAR,
                        );
                        new_img_size = Some([size[0] as f32, size[1] as f32]);
                        new_texture = Some(texture);
                    }
                }
            }

            EDITOR_STATE.with(|s| {
                let mut st = s.borrow_mut();
                st.texture = new_texture;
                st.img_size = new_img_size;
            });
        }

        core.mark_image_loaded();
    }

    // ── Keyboard shortcuts ──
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

    if space {
        core.confirm_current();
        ctx.request_repaint();
    }
    if left && core.current_idx > 0 {
        core.goto_frame(core.current_idx - 1);
        ctx.request_repaint();
    }
    if right {
        core.goto_frame(core.current_idx + 1);
        ctx.request_repaint();
    }
    if tab {
        EDITOR_STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.canvas_state.select_next_kp();
            let kp = st.canvas_state.selected_kp.clone();
            st.canvas_state.start_placing(&kp);
        });
        let next_kp = EDITOR_STATE.with(|s| s.borrow().canvas_state.selected_kp.clone());
        core.status_message = Some((
            format!("Click on image to reposition [{next_kp}]..."),
            std::time::Instant::now(),
        ));
        ctx.request_repaint();
    }
    if delete {
        let kp_name = EDITOR_STATE.with(|s| s.borrow().canvas_state.selected_kp.clone());
        core.delete_selected_kp(&kp_name);
        ctx.request_repaint();
    }
    if ctrl_z {
        core.do_undo();
        ctx.request_repaint();
    }
    if ctrl_y {
        core.do_redo();
        ctx.request_repaint();
    }
    if ctrl_s {
        core.save();
    }
    if key_1 {
        core.set_classification(Classification::Natural);
        ctx.request_repaint();
    }
    if key_2 {
        core.set_classification(Classification::Flexion);
        ctx.request_repaint();
    }
    if key_3 {
        core.set_classification(Classification::Extension);
        ctx.request_repaint();
    }
    if key_0 {
        core.set_classification(Classification::None);
        ctx.request_repaint();
    }
    if home {
        EDITOR_STATE.with(|s| s.borrow_mut().canvas_state.view_initialized = false);
        ctx.request_repaint();
    }

    // ── Top panel: info bar ──
    egui::TopBottomPanel::top("info_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            if let Some(ann) = core.annotations.get(core.current_idx) {
                let cva_str = ann.cva.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                let hta_str = ann.hta.map(|v| format!("{v:.1}")).unwrap_or("--".into());
                // Use core accessor for FHD (factors out inline expression from update())
                let fhd_str = core.current_fhd_str();
                ui.strong(format!("CVA: {cva_str}  HTA: {hta_str}  FHD: {fhd_str}"));

                // Delta values
                let dcva_str = ann
                    .delta_cva
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or("--".into());
                let dhta_str = ann
                    .delta_hta
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or("--".into());
                ui.label(format!("dCVA: {dcva_str}  dHTA: {dhta_str}"));
                ui.separator();

                // Confidence per keypoint
                for &name in &KP_NAMES {
                    if let Some(kp) = ann.keypoint(name) {
                        let conf = kp.conf.map(|c| format!("{c:.2}")).unwrap_or("--".into());
                        ui.colored_label(canvas::kp_color(name), format!("{name}:{conf}"));
                    }
                }
                ui.separator();

                ui.label(format!(
                    "{} / {}",
                    core.current_idx + 1,
                    core.annotations.len()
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

                // Baseline info — use core accessor for natural_count
                let n_natural = core.natural_count();
                if n_natural > 0 {
                    if let Some(bc) = core.baseline_cva {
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

                if core.dirty {
                    ui.colored_label(Color32::from_rgb(255, 100, 100), " [unsaved]");
                }

                // HUD toggle button (right-aligned)
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui
                        .button(egui::RichText::new("HUD").color(Color32::from_rgb(160, 200, 255)))
                        .clicked()
                    {
                        output.toggle_requested = true;
                    }
                });
            }
        });
    });

    // ── Collect data for bottom panel ────────────────────────────────────────
    // Collected into locals *before* closures so the borrow on `core.annotations`
    // is released before the deferred-action block and the CentralPanel.
    // Preserves the deferred-action / local-collection borrow pattern from app.rs.
    let kp_data: Vec<(String, bool, String, String)> =
        if let Some(ann) = core.annotations.get(core.current_idx) {
            KP_NAMES
                .iter()
                .map(|&name| {
                    let kp = ann.keypoint(name).unwrap();
                    let coords = if kp.x.is_some() {
                        format!("{:.0},{:.0}", kp.x.unwrap(), kp.y.unwrap())
                    } else {
                        "--".to_string()
                    };
                    let conf = kp.conf.map(|c| format!("{c:.2}")).unwrap_or("--".into());
                    (name.to_string(), kp.visible, coords, conf)
                })
                .collect()
        } else {
            Vec::new()
        };
    let current_cls = core
        .annotations
        .get(core.current_idx)
        .map(|a| a.classification.clone())
        .unwrap_or_default();
    let selected_kp = EDITOR_STATE.with(|s| s.borrow().canvas_state.selected_kp.clone());
    let (checked_count, total_count) = core.progress_counts();

    // Deferred actions — set in panel closures, applied after all panels are shown
    let mut new_selected_kp: Option<String> = None;
    let mut visibility_change: Option<(String, bool)> = None;
    let mut cls_action: Option<Classification> = None;
    let mut do_auto_classify = false;
    let mut nav_action: Option<&str> = None;
    let mut slider_goto: Option<usize> = None;

    // ── Bottom panel: two-column layout ──
    egui::TopBottomPanel::bottom("controls")
        .min_height(CONTROLS_MIN_HEIGHT)
        .show(ctx, |ui| {
            ui.columns(2, |cols| {
                // === LEFT COLUMN: slider + progress + unchecked nav ===
                let ui = &mut cols[0];

                // Row 1: slider
                let mut slider_val = core.current_idx as f64;
                let max = (core.annotations.len().max(1) - 1) as f64;
                if ui
                    .add(egui::Slider::new(&mut slider_val, 0.0..=max).show_value(false))
                    .changed()
                {
                    slider_goto = Some(slider_val as usize);
                }

                // Row 2: progress bar
                let pct = if total_count > 0 {
                    checked_count as f32 / total_count as f32
                } else {
                    0.0
                };
                ui.add(egui::ProgressBar::new(pct).text(format!("{checked_count}/{total_count}")));

                // Row 3: unchecked nav
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([120.0, BTN_H], egui::Button::new("<< Unchecked"))
                        .clicked()
                    {
                        nav_action = Some("prev_unc");
                    }
                    if ui
                        .add_sized([120.0, BTN_H], egui::Button::new("Unchecked >>"))
                        .clicked()
                    {
                        nav_action = Some("next_unc");
                    }
                    let unchecked_count = core.unchecked_count();
                    ui.colored_label(
                        Color32::from_rgb(192, 112, 0),
                        format!("{unchecked_count} unchecked"),
                    );
                });

                // Row 4: shortcuts hint
                ui.add_space(4.0);
                ui.label(
                    egui::RichText::new("Space=Confirm  Tab=KP  1/2/3=Classify  0=Clear")
                        .color(Color32::from_rgb(100, 100, 100)),
                );

                // Status message (5s timeout) — use core accessor
                if let Some(msg) = core.active_status_message() {
                    ui.colored_label(Color32::from_rgb(220, 200, 80), msg);
                }

                // === RIGHT COLUMN: nav + actions + classification + kp table ===
                let ui = &mut cols[1];

                // Row 1: Prev / Next | Confirm (big green) / Save (blue)
                ui.horizontal(|ui| {
                    if ui
                        .add_sized([70.0, BTN_H], egui::Button::new("< Prev"))
                        .clicked()
                    {
                        nav_action = Some("prev");
                    }
                    if ui
                        .add_sized([70.0, BTN_H], egui::Button::new("Next >"))
                        .clicked()
                    {
                        nav_action = Some("next");
                    }
                    ui.add_space(8.0);
                    // Primary: Confirm — large green filled button
                    let confirm_btn = egui::Button::new(
                        egui::RichText::new("Confirm")
                            .color(Color32::WHITE)
                            .strong(),
                    )
                    .fill(Color32::from_rgb(45, 125, 70));
                    if ui.add_sized([90.0, BIG_BTN_H], confirm_btn).clicked() {
                        nav_action = Some("confirm");
                    }
                    // Primary: Save — blue filled button
                    let save_btn =
                        egui::Button::new(egui::RichText::new("Save").color(Color32::WHITE))
                            .fill(Color32::from_rgb(50, 90, 160));
                    if ui.add_sized([70.0, BIG_BTN_H], save_btn).clicked() {
                        nav_action = Some("save");
                    }
                    if ui
                        .add_sized([55.0, BTN_H], egui::Button::new("Undo"))
                        .clicked()
                    {
                        nav_action = Some("undo");
                    }
                    if ui
                        .add_sized([55.0, BTN_H], egui::Button::new("Redo"))
                        .clicked()
                    {
                        nav_action = Some("redo");
                    }
                    if ui
                        .add_sized([55.0, BTN_H], egui::Button::new("Reset"))
                        .clicked()
                    {
                        nav_action = Some("reset_view");
                    }
                });

                // Row 2: Classification buttons — filled with distinct colors
                ui.add_space(2.0);
                ui.horizontal(|ui| {
                    let cls_buttons: &[(&str, Classification, Color32)] = &[
                        (
                            "1: Natural",
                            Classification::Natural,
                            Color32::from_rgb(51, 102, 153),
                        ),
                        (
                            "2: Flexion",
                            Classification::Flexion,
                            Color32::from_rgb(153, 102, 51),
                        ),
                        (
                            "3: Extension",
                            Classification::Extension,
                            Color32::from_rgb(102, 153, 51),
                        ),
                    ];
                    for (label, cls, fill) in cls_buttons {
                        let is_current = current_cls == *cls;
                        let btn = egui::Button::new(
                            egui::RichText::new(*label).color(Color32::WHITE).strong(),
                        )
                        .fill(if is_current {
                            *fill
                        } else {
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
                        egui::RichText::new("Auto").color(Color32::from_rgb(200, 200, 200)),
                    )
                    .fill(Color32::from_rgb(70, 70, 70));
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
                    .column(Column::auto().at_least(30.0)) // checkbox
                    .column(Column::auto().at_least(50.0)) // name
                    .column(Column::auto().at_least(100.0)) // coords
                    .column(Column::auto().at_least(60.0)); // conf

                table
                    .header(22.0, |mut header| {
                        header.col(|ui| {
                            ui.strong("");
                        });
                        header.col(|ui| {
                            ui.strong("KP");
                        });
                        header.col(|ui| {
                            ui.strong("X, Y");
                        });
                        header.col(|ui| {
                            ui.strong("Conf");
                        });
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
                                row.col(|ui| {
                                    ui.label(coords);
                                });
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
        core.goto_frame(goto);
        ctx.request_repaint();
    }
    match nav_action {
        Some("prev") => {
            if core.current_idx > 0 {
                core.goto_frame(core.current_idx - 1);
                ctx.request_repaint();
            }
        }
        Some("next") => {
            core.goto_frame(core.current_idx + 1);
            ctx.request_repaint();
        }
        Some("prev_unc") => {
            core.goto_prev_unchecked();
            ctx.request_repaint();
        }
        Some("next_unc") => {
            core.goto_next_unchecked();
            ctx.request_repaint();
        }
        Some("confirm") => {
            core.confirm_current();
            ctx.request_repaint();
        }
        Some("save") => {
            core.save();
        }
        Some("undo") => {
            core.do_undo();
            ctx.request_repaint();
        }
        Some("redo") => {
            core.do_redo();
            ctx.request_repaint();
        }
        Some("reset_view") => {
            EDITOR_STATE.with(|s| {
                s.borrow_mut().canvas_state.view_initialized = false;
            });
            ctx.request_repaint();
        }
        _ => {}
    }
    if let Some(cls) = cls_action {
        core.set_classification(cls);
        ctx.request_repaint();
    }
    if do_auto_classify {
        core.auto_classify();
        ctx.request_repaint();
    }
    if let Some(name) = new_selected_kp {
        EDITOR_STATE.with(|s| {
            let mut st = s.borrow_mut();
            st.canvas_state.selected_kp = name.clone();
            st.canvas_state.start_placing(&name);
        });
        core.status_message = Some((
            format!("Click on image to reposition [{name}]..."),
            std::time::Instant::now(),
        ));
        ctx.request_repaint();
    }
    if let Some((name, vis)) = visibility_change {
        if let Some(ann) = core.annotations.get_mut(core.current_idx) {
            if let Some(kp) = ann.keypoint_mut(&name) {
                kp.visible = vis;
                // Keep x/y intact so re-enabling shows the original position
            }
            if !vis {
                ann.status = Status::Corrected;
            }
            ann.recompute_angles();
            core.dirty = true;
        }
        ctx.request_repaint();
    }

    // ── Central panel: canvas ──
    egui::CentralPanel::default().show(ctx, |ui| {
        // Temporarily take view state out of the RefCell for the canvas call.
        // The borrow must be released before the baseline update below.
        let (texture_opt, img_size) = EDITOR_STATE.with(|s| {
            let st = s.borrow();
            (st.texture.clone(), st.img_size)
        });

        let ann = core.annotations.get_mut(core.current_idx);
        let action = EDITOR_STATE.with(|s| {
            let mut st = s.borrow_mut();
            canvas::draw_canvas(
                ui,
                &mut st.canvas_state,
                texture_opt.as_ref(),
                img_size,
                ann,
                core.current_idx,
                &mut core.undo_stack,
            )
        });

        if action.kp_moved || action.command_pushed {
            core.dirty = true;
        }
    });

    // Update baseline if a Natural frame's keypoints were moved.
    // Checked *after* CentralPanel to avoid borrow issues — same as app.rs.
    if let Some(ann) = core.annotations.get(core.current_idx) {
        if ann.classification == Classification::Natural && core.dirty {
            core.update_baseline();
        }
    }

    output
}

// ── browser ───────────────────────────────────────────────────────────────────

/// Render the classic session-browser layout.
///
/// Relocates `session_browser.rs update()` (~133–485) verbatim, operating on
/// `core` instead of `self`.  Export polling calls `core.poll_export()`, and
/// a repaint is requested while exporting (replaces the original
/// `ctx.request_repaint()` inside the `if self.exporting` block).
///
/// Returns a `ViewOutput` with `toggle_requested = true` when the user presses
/// the "HUD" toggle button in the filter bar.
pub fn browser(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput {
    let mut output = ViewOutput::default();

    // Poll async export channels; request repaint while still in flight.
    if core.poll_export() {
        ctx.request_repaint();
    }

    // Auto-refresh every 5 seconds
    if core.last_refresh.elapsed().as_secs() >= 5 {
        core.refresh();
    }

    // Top: filter bar
    egui::TopBottomPanel::top("filter_bar").show(ctx, |ui| {
        ui.horizontal(|ui| {
            ui.label("Filter:");

            egui::ComboBox::from_id_salt("source_filter")
                .selected_text(&core.filter_source)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut core.filter_source,
                        "All Sources".to_string(),
                        "All Sources",
                    );
                    for v in core.unique_values("source") {
                        ui.selectable_value(&mut core.filter_source, v.clone(), &v);
                    }
                });

            egui::ComboBox::from_id_salt("subject_filter")
                .selected_text(&core.filter_subject)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut core.filter_subject,
                        "All Subjects".to_string(),
                        "All Subjects",
                    );
                    for v in core.unique_values("subject") {
                        ui.selectable_value(&mut core.filter_subject, v.clone(), &v);
                    }
                });

            egui::ComboBox::from_id_salt("camera_filter")
                .selected_text(&core.filter_camera)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut core.filter_camera,
                        "All Cameras".to_string(),
                        "All Cameras",
                    );
                    for v in core.unique_values("camera") {
                        ui.selectable_value(&mut core.filter_camera, v.clone(), &v);
                    }
                });

            egui::ComboBox::from_id_salt("status_filter")
                .selected_text(&core.filter_status)
                .show_ui(ui, |ui| {
                    ui.selectable_value(
                        &mut core.filter_status,
                        "All Status".to_string(),
                        "All Status",
                    );
                    for v in ["--", "partial", "done"] {
                        ui.selectable_value(&mut core.filter_status, v.to_string(), v);
                    }
                });

            let visible = core
                .session_infos
                .iter()
                .filter(|si| core.matches_filter(si))
                .count();
            ui.label(format!("{visible} sessions"));

            // HUD toggle button (right-aligned)
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .button(
                        egui::RichText::new("HUD").color(egui::Color32::from_rgb(160, 200, 255)),
                    )
                    .clicked()
                {
                    output.toggle_requested = true;
                }
            });
        });
    });

    // Bottom: buttons + selected session info
    egui::TopBottomPanel::bottom("session_actions").show(ctx, |ui| {
        ui.horizontal(|ui| {
            let has_selection = core.selected_idx.is_some();
            let open_btn = egui::Button::new(
                egui::RichText::new("Open Editor")
                    .color(egui::Color32::WHITE)
                    .strong(),
            )
            .fill(egui::Color32::from_rgb(45, 125, 70));
            if ui.add_enabled(has_selection, open_btn).clicked() {
                core.open_selected(crate::shell::UiMode::Classic);
            }

            let export_label = if core.exporting {
                "Exporting\u{2026}"
            } else {
                "Export Done"
            };
            let export_btn = egui::Button::new(
                egui::RichText::new(export_label)
                    .color(egui::Color32::WHITE)
                    .strong(),
            )
            .fill(egui::Color32::from_rgb(26, 111, 181));
            if ui.add_enabled(!core.exporting, export_btn).clicked() {
                core.run_export();
            }

            ui.add_enabled_ui(!core.exporting, |ui| {
                ui.checkbox(&mut core.use_hardlink, "Hard-link (faster, same disk)");
            });

            if ui.button("Refresh").clicked() {
                core.refresh();
            }
        });

        // Progress bar while exporting
        if core.exporting {
            let (d, t) = core.export_progress;
            let frac = if t > 0 { d as f32 / t as f32 } else { 0.0 };
            ui.add(egui::ProgressBar::new(frac).text(format!("{d}/{t}")));
        }

        if let Some(idx) = core.selected_idx
            && let Some(si) = core.session_infos.get(idx)
        {
            ui.label(format!(
                "Selected: {}/{}/{} ({} frames)",
                si.subject, si.camera, si.position, si.total
            ));
        }
    });

    // Collect filtered+sorted indices upfront to avoid borrow conflicts in
    // the table closure — preserves the deferred-action borrow pattern.
    let filtered_indices = core.filtered_sorted_indices();

    let mut new_selection = core.selected_idx;
    let mut should_open = false;
    let mut clicked_col: Option<usize> = None;

    // Central: session table
    egui::CentralPanel::default().show(ctx, |ui| {
        use egui_extras::{Column, TableBuilder};

        let table = TableBuilder::new(ui)
            .striped(true)
            .resizable(true)
            .sense(egui::Sense::click())
            .column(Column::auto().at_least(80.0)) // Source
            .column(Column::auto().at_least(80.0)) // Subject
            .column(Column::auto().at_least(60.0)) // Camera
            .column(Column::auto().at_least(60.0)) // Position
            .column(Column::auto().at_least(50.0)) // Frames
            .column(Column::auto().at_least(70.0)) // Checked
            .column(Column::auto().at_least(60.0)) // Progress
            .column(Column::auto().at_least(60.0)); // Status

        let sort_column = core.sort_column;
        let sort_ascending = core.sort_ascending;

        let header_names = [
            "Source", "Subject", "Camera", "Position", "Frames", "Checked", "Progress", "Status",
        ];

        table
            .header(20.0, |mut header| {
                for (col_idx, &name) in header_names.iter().enumerate() {
                    header.col(|ui| {
                        let suffix = if sort_column == Some(col_idx) {
                            if sort_ascending { " ^" } else { " v" }
                        } else {
                            ""
                        };
                        if ui.strong(format!("{name}{suffix}")).clicked() {
                            clicked_col = Some(col_idx);
                        }
                    });
                }
            })
            .body(|mut body| {
                for &orig_idx in &filtered_indices {
                    let si = &core.session_infos[orig_idx];
                    let is_selected = core.selected_idx == Some(orig_idx);

                    body.row(18.0, |mut row| {
                        row.set_selected(is_selected);

                        row.col(|ui| {
                            ui.label(&si.source);
                        });
                        row.col(|ui| {
                            ui.label(&si.subject);
                        });
                        row.col(|ui| {
                            ui.label(&si.camera);
                        });
                        row.col(|ui| {
                            ui.label(&si.position);
                        });
                        row.col(|ui| {
                            ui.label(si.total.to_string());
                        });
                        row.col(|ui| {
                            ui.label(format!("{}/{}", si.checked, si.total));
                        });
                        row.col(|ui| {
                            ui.label(format!("{}%", si.progress_pct()));
                        });
                        row.col(|ui| {
                            let color = match si.status.as_str() {
                                "done" => egui::Color32::from_rgb(0, 180, 0),
                                "partial" => egui::Color32::from_rgb(200, 150, 0),
                                _ => egui::Color32::from_rgb(150, 150, 150),
                            };
                            ui.colored_label(color, &si.status);
                        });

                        let row_response = row.response();
                        if row_response.clicked() {
                            new_selection = Some(orig_idx);
                        }
                        if row_response.double_clicked() {
                            new_selection = Some(orig_idx);
                            should_open = true;
                        }
                    });
                }
            });
    });

    core.selected_idx = new_selection;
    if let Some(col) = clicked_col {
        core.apply_sort_click(col);
    }
    if should_open {
        core.open_selected(crate::shell::UiMode::Classic);
    }

    // Show export result message as a popup window
    let mut close_popup = false;
    if let Some(msg) = &core.export_message {
        let msg_clone = msg.clone();
        egui::Window::new("Export Result")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(&msg_clone);
                ui.add_space(8.0);
                if ui.button("OK").clicked() {
                    close_popup = true;
                }
            });
    }
    if close_popup {
        core.export_message = None;
    }

    output
}
