/// HUD editor view — sci-fi / heads-up-display skin for the keypoint editor.
///
/// Reproduces the reference layout from `ref/keypoint-editor/`:
///
/// ```text
/// ┌─────────────────────────────────────────────────────────────┐
/// │  TOP BAR: brand / nav / dirty flag / baseline / [CLASSIC]  │
/// ├────────────────────────────────────────┬────────────────────┤
/// │                                        │  KP table          │
/// │        CENTRAL VIEWPORT                │  Metrics strip     │
/// │  (hud_canvas::draw_hud_viewport)       │  Classification    │
/// │                                        │  Inspector mag     │
/// ├────────────────────────────────────────┴────────────────────┤
/// │  CONTROL BAR: frame counter / Prev-Next / Confirm / Save   │
/// │               Undo/Redo/Reset / <<Unchecked>>  / shortcuts  │
/// └─────────────────────────────────────────────────────────────┘
/// ```
///
/// Every action calls the **same `EditorCore` method** used by `ui_classic::editor`
/// so the data outcomes are bit-for-bit identical regardless of which skin is active.
///
/// # Borrow safety
///
/// The deferred-action / local-collection borrow pattern from `ui_classic::editor`
/// is preserved verbatim:
/// - Snapshot all view-local data from `core` before entering panel closures.
/// - Collect intended mutations into plain locals (`Option<…>` / `bool`).
/// - Apply mutations after all panels return, before calling `CentralPanel`.
///
/// This avoids simultaneous mutable borrows of `core.annotations` inside closures.
use eframe::egui;
use egui::{Color32, RichText};

use crate::canvas;
use crate::data::{Classification, FrameAnnotation, KP_NAMES, Status};
use crate::editor_core::EditorCore;
use crate::hud_canvas::{HudViewportParams, draw_hud_viewport};
use crate::hud_theme::{
    C_ON_SURFACE, C_ON_SURFACE_VARIANT, C_PRIMARY, C_PRIMARY_CONTAINER, C_SECONDARY,
    C_SURFACE_BRIGHT, C_SURFACE_CONTAINER, C_SURFACE_CONTAINER_HIGH, C_SURFACE_CONTAINER_HIGHEST,
    C_WARN, body_font, mono_font,
};
use crate::shell::ViewOutput;

// ── Layout constants ──────────────────────────────────────────────────────────

const BTN_H: f32 = 28.0;
const BIG_BTN_H: f32 = 34.0;
const SIDEBAR_W: f32 = 320.0;

// ── Public entry point ────────────────────────────────────────────────────────

/// Render the HUD editor for one frame. Called from `ui_hud::editor`.
pub fn show(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput {
    let mut output = ViewOutput::default();

    // ── 1. Close interception: warn if unsaved ────────────────────────────────
    if ctx.input(|i| i.viewport().close_requested()) && core.dirty {
        ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
        core.show_close_dialog = true;
    }

    // ── 2. Close dialog ───────────────────────────────────────────────────────
    if core.show_close_dialog {
        let mut close_action: Option<&str> = None;
        egui::Window::new("Unsaved Changes")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label("You have unsaved changes. What do you want to do?");
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(RichText::new("Save & Close").strong()).clicked() {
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
                core.show_close_dialog = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some("discard_close") => {
                core.show_close_dialog = false;
                core.dirty = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            Some("cancel") => {
                core.show_close_dialog = false;
            }
            _ => {}
        }
    }

    // ── 3. Load current image texture ─────────────────────────────────────────
    core.load_current_image(ctx);

    // ── 4. Keyboard shortcuts (identical to ui_classic::editor) ───────────────
    // Single ctx.input lock per frame acquires all key/modifier state at once.
    struct Keys {
        space: bool,
        left: bool,
        right: bool,
        tab: bool,
        delete_key: bool,
        home: bool,
        ctrl_z: bool,
        ctrl_y: bool,
        ctrl_s: bool,
        key_1: bool,
        key_2: bool,
        key_3: bool,
        key_0: bool,
    }
    let k = ctx.input(|i| Keys {
        space: i.key_pressed(egui::Key::Space),
        left: i.key_pressed(egui::Key::ArrowLeft),
        right: i.key_pressed(egui::Key::ArrowRight),
        tab: i.key_pressed(egui::Key::Tab),
        delete_key: i.key_pressed(egui::Key::Delete),
        home: i.key_pressed(egui::Key::Home),
        ctrl_z: i.modifiers.ctrl && i.key_pressed(egui::Key::Z),
        ctrl_y: i.modifiers.ctrl && i.key_pressed(egui::Key::Y),
        ctrl_s: i.modifiers.ctrl && i.key_pressed(egui::Key::S),
        key_1: i.key_pressed(egui::Key::Num1),
        key_2: i.key_pressed(egui::Key::Num2),
        key_3: i.key_pressed(egui::Key::Num3),
        key_0: i.key_pressed(egui::Key::Num0),
    });

    if k.space {
        core.confirm_current();
        let now = ctx.input(|i| i.time);
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("hud_confirm_pulse"), now));
        ctx.request_repaint();
    }
    if k.left && core.current_idx > 0 {
        core.goto_frame(core.current_idx - 1);
        ctx.request_repaint();
    }
    if k.right {
        core.goto_frame(core.current_idx + 1);
        ctx.request_repaint();
    }
    if k.tab {
        core.canvas_state.select_next_kp();
        let kp = core.canvas_state.selected_kp.clone();
        core.canvas_state.start_placing(&kp);
        core.status_message = Some((
            format!("Click on image to reposition [{kp}]..."),
            std::time::Instant::now(),
        ));
        ctx.request_repaint();
    }
    if k.delete_key {
        core.delete_selected_kp();
        ctx.request_repaint();
    }
    if k.ctrl_z {
        core.do_undo();
        ctx.request_repaint();
    }
    if k.ctrl_y {
        core.do_redo();
        ctx.request_repaint();
    }
    if k.ctrl_s {
        core.save();
    }
    if k.key_1 {
        core.set_classification(Classification::Natural);
        ctx.request_repaint();
    }
    if k.key_2 {
        core.set_classification(Classification::Flexion);
        ctx.request_repaint();
    }
    if k.key_3 {
        core.set_classification(Classification::Extension);
        ctx.request_repaint();
    }
    if k.key_0 {
        core.set_classification(Classification::None);
        ctx.request_repaint();
    }
    if k.home {
        core.canvas_state.user_adjusted = false;
        ctx.request_repaint();
    }

    // ── 5. Snapshot view-local data before closures ───────────────────────────
    // Collect into locals so no borrow of `core.annotations` is held across the
    // panel closures — preserves the deferred-action borrow pattern.
    let current_idx = core.current_idx;
    let total_count = core.annotations.len();
    let dirty = core.dirty;
    let baseline_cva = core.baseline_cva;
    let n_natural = core.natural_count();
    let (checked_count, _) = core.progress_counts();
    let unchecked_count = core.unchecked_count();
    let selected_kp = core.canvas_state.selected_kp.clone();
    let fhd_str = core.current_fhd_str();

    let (cva_str, hta_str, dcva_str, dhta_str, status_val, cls_val) =
        if let Some(ann) = core.annotations.get(current_idx) {
            (
                ann.cva.map(|v| format!("{v:.1}")).unwrap_or("--".into()),
                ann.hta.map(|v| format!("{v:.1}")).unwrap_or("--".into()),
                ann.delta_cva
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or("--".into()),
                ann.delta_hta
                    .map(|v| format!("{v:.1}"))
                    .unwrap_or("--".into()),
                ann.status.clone(),
                ann.classification.clone(),
            )
        } else {
            (
                "--".into(),
                "--".into(),
                "--".into(),
                "--".into(),
                Status::Unchecked,
                Classification::None,
            )
        };

    // Keypoint table rows: (name, visible, x_str, y_str, conf_str, conf_f32)
    let kp_rows: Vec<(String, bool, String, String, String, f32)> =
        if let Some(ann) = core.annotations.get(current_idx) {
            KP_NAMES
                .iter()
                .map(|&name| {
                    let kp = ann.keypoint(name).unwrap();
                    let x_str = kp.x.map(|v| format!("{v:.0}")).unwrap_or("--".into());
                    let y_str = kp.y.map(|v| format!("{v:.0}")).unwrap_or("--".into());
                    let conf_str = kp.conf.map(|c| format!("{c:.2}")).unwrap_or("--".into());
                    let conf_f32 = kp.conf.map(|c| c as f32).unwrap_or(0.0);
                    (
                        name.to_string(),
                        kp.visible,
                        x_str,
                        y_str,
                        conf_str,
                        conf_f32,
                    )
                })
                .collect()
        } else {
            Vec::new()
        };

    // Deferred mutations — set in panel closures, applied after all panels return.
    let mut nav_action: Option<&str> = None;
    let mut cls_action: Option<Classification> = None;
    let mut do_auto_classify = false;
    let mut new_selected_kp: Option<String> = None;
    let mut visibility_change: Option<(String, bool)> = None;

    // ── 6. TOP BAR ────────────────────────────────────────────────────────────
    egui::TopBottomPanel::top("hud_top_bar")
        .frame(
            egui::Frame::NONE
                .fill(C_SURFACE_CONTAINER)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Brand
                ui.label(
                    RichText::new("_SYSTEM_v4.2")
                        .font(mono_font())
                        .color(C_PRIMARY)
                        .strong(),
                );
                ui.add_space(8.0);
                ui.separator();
                ui.add_space(8.0);

                // Dirty flag
                let dirty_text = if dirty { "[unsaved]" } else { "[saved]" };
                let dirty_color = if dirty { C_WARN } else { C_SECONDARY };
                ui.label(
                    RichText::new(dirty_text)
                        .font(mono_font())
                        .color(dirty_color),
                );

                ui.add_space(8.0);

                // Status badge
                let status_color = match status_val {
                    Status::Unchecked => C_ON_SURFACE_VARIANT,
                    Status::Confirmed => C_SECONDARY,
                    Status::Corrected => C_WARN,
                };
                ui.label(
                    RichText::new(format!("[{}]", status_val.as_str()))
                        .font(mono_font())
                        .color(status_color),
                );

                // Classification badge
                if cls_val.is_some()
                    && let Some((r, g, b)) = cls_val.color()
                {
                    ui.label(
                        RichText::new(format!("[{}]", cls_val.as_str()))
                            .font(mono_font())
                            .color(Color32::from_rgb(r, g, b)),
                    );
                }

                ui.add_space(8.0);

                // Baseline info — capped at 180 px so it never runs into the right group.
                let baseline_text = if n_natural > 0 {
                    if let Some(bc) = baseline_cva {
                        format!("Baseline: {n_natural}f CVA={bc:.1}")
                    } else {
                        format!("Baseline: {n_natural} frames")
                    }
                } else {
                    "Baseline: auto".to_string()
                };
                let baseline_color = if n_natural > 0 {
                    C_PRIMARY
                } else {
                    C_ON_SURFACE_VARIANT
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(baseline_text)
                            .font(body_font())
                            .color(baseline_color),
                    )
                    .truncate(),
                );

                // Right-aligned: progress + toggle
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    // CLASSIC toggle button
                    let toggle_btn = egui::Button::new(
                        RichText::new("CLASSIC")
                            .font(mono_font())
                            .color(C_PRIMARY_CONTAINER),
                    )
                    .fill(C_SURFACE_BRIGHT)
                    .stroke(egui::Stroke::new(1.0, C_PRIMARY_CONTAINER));
                    if ui.add(toggle_btn).clicked() {
                        output.toggle_requested = true;
                    }

                    ui.add_space(8.0);

                    // Progress text
                    let pct = if total_count > 0 {
                        checked_count * 100 / total_count
                    } else {
                        0
                    };
                    ui.label(
                        RichText::new(format!("{checked_count}/{total_count} ({pct}%)"))
                            .font(mono_font())
                            .color(C_ON_SURFACE_VARIANT),
                    );
                });
            });
        });

    // ── 7. BOTTOM CONTROL BAR ─────────────────────────────────────────────────
    egui::TopBottomPanel::bottom("hud_control_bar")
        .frame(
            egui::Frame::NONE
                .fill(C_SURFACE_CONTAINER)
                .inner_margin(egui::Margin::symmetric(12, 6)),
        )
        .show(ctx, |ui| {
            // Row 1: frame counter | Prev/Next | Confirm | Save | Undo/Redo/Reset
            ui.horizontal(|ui| {
                // Frame counter + status
                ui.label(
                    RichText::new(format!("{} / {}", current_idx + 1, total_count))
                        .font(mono_font())
                        .color(C_ON_SURFACE),
                );
                let status_abbr = match status_val {
                    Status::Unchecked => "unc",
                    Status::Confirmed => "ok",
                    Status::Corrected => "fix",
                };
                ui.label(
                    RichText::new(format!("[{status_abbr}]"))
                        .font(mono_font())
                        .color(status_color_for(&status_val)),
                );

                ui.add_space(8.0);

                // Prev / Next
                if ui
                    .add_sized([60.0, BTN_H], egui::Button::new("< Prev"))
                    .clicked()
                {
                    nav_action = Some("prev");
                }
                if ui
                    .add_sized([60.0, BTN_H], egui::Button::new("Next >"))
                    .clicked()
                {
                    nav_action = Some("next");
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // Confirm (big, green)
                let confirm_btn = egui::Button::new(
                    RichText::new("Confirm [Space]")
                        .color(Color32::WHITE)
                        .strong(),
                )
                .fill(Color32::from_rgb(30, 110, 60));
                if ui.add_sized([130.0, BIG_BTN_H], confirm_btn).clicked() {
                    nav_action = Some("confirm");
                }

                // Save (blue)
                let save_btn =
                    egui::Button::new(RichText::new("Save [Ctrl+S]").color(Color32::WHITE))
                        .fill(Color32::from_rgb(30, 70, 140));
                if ui.add_sized([110.0, BIG_BTN_H], save_btn).clicked() {
                    nav_action = Some("save");
                }

                ui.add_space(4.0);
                ui.separator();
                ui.add_space(4.0);

                // Undo / Redo / Reset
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

            // Status message row — dedicated full-width line so the message
            // never overlaps buttons.  A fixed minimum height is reserved even
            // when there is no active message, preventing layout jumps.
            ui.add_space(1.0);
            let status_msg = core.active_status_message().map(|s| s.to_owned());
            let (status_text, status_color) = if let Some(ref msg) = status_msg {
                (msg.as_str(), C_WARN)
            } else {
                ("", C_ON_SURFACE_VARIANT)
            };
            ui.horizontal(|ui| {
                ui.add(
                    egui::Label::new(
                        RichText::new(status_text)
                            .font(body_font())
                            .color(status_color),
                    )
                    .truncate(),
                );
            });

            // Row 2: << Unchecked | Unchecked >> | unchecked count | shortcuts
            // Uses horizontal_wrapped so hints flow to the next line instead of
            // running past the window edge.
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                if ui
                    .add_sized([100.0, BTN_H], egui::Button::new("<< Unchecked"))
                    .clicked()
                {
                    nav_action = Some("prev_unc");
                }
                if ui
                    .add_sized([100.0, BTN_H], egui::Button::new("Unchecked >>"))
                    .clicked()
                {
                    nav_action = Some("next_unc");
                }
                ui.label(
                    RichText::new(format!("{unchecked_count} unchecked"))
                        .font(body_font())
                        .color(C_WARN),
                );

                ui.add_space(12.0);

                // Keyboard hint strip — wraps automatically when narrow
                let hints: &[(&str, &str)] = &[
                    ("Space", "Confirm"),
                    ("Tab", "KP"),
                    ("1/2/3", "Classify"),
                    ("0", "Clear"),
                    ("Ctrl+Z/Y", "Undo/Redo"),
                    ("Home", "Reset view"),
                    ("Del", "Delete KP"),
                ];
                for (key, desc) in hints {
                    ui.label(
                        RichText::new(format!("[{key}]={desc}"))
                            .font(egui::FontId::new(10.0, egui::FontFamily::Monospace))
                            .color(C_ON_SURFACE_VARIANT),
                    );
                }
            });
        });

    // ── 8. RIGHT SIDEBAR ──────────────────────────────────────────────────────
    egui::SidePanel::right("hud_sidebar")
        .exact_width(SIDEBAR_W)
        .frame(
            egui::Frame::NONE
                .fill(C_SURFACE_CONTAINER)
                .inner_margin(egui::Margin::symmetric(8, 8)),
        )
        .show(ctx, |ui| {
            ui.set_clip_rect(ui.max_rect());

            egui::ScrollArea::vertical()
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    // ── 8a. Inspector magnifier (top) ─────────────────────────────────
                    ui.label(
                        RichText::new(format!("Inspector: {selected_kp}"))
                            .font(body_font())
                            .color(C_ON_SURFACE_VARIANT),
                    );
                    ui.add_space(4.0);

                    // Reserve a fixed-size rect for the magnifier so it doesn't
                    // overlap with content below.  draw_magnifier_inline draws
                    // into this allocated rect instead of floating in available space.
                    let mag_size = 160.0_f32;
                    let (mag_rect, _) =
                        ui.allocate_exact_size(egui::Vec2::splat(mag_size), egui::Sense::hover());
                    draw_magnifier_inline(
                        ui,
                        mag_rect,
                        core.texture.as_ref(),
                        core.img_size,
                        core.annotations.get(current_idx),
                        &selected_kp,
                    );

                    ui.add_space(8.0);
                    ui.add(egui::Separator::default().horizontal());

                    // ── 8b. KP table (left) + Metrics (right) side by side ───────────
                    ui.add_space(4.0);
                    let kp_col_w = SIDEBAR_W * 0.55;
                    ui.horizontal_top(|ui| {
                        // Left: KP table
                        ui.vertical(|ui| {
                            ui.set_width(kp_col_w);
                            ui.horizontal(|ui| {
                                for h in ["V", "KP", "X", "Y", "Conf"] {
                                    ui.label(
                                        RichText::new(h)
                                            .font(body_font())
                                            .color(C_ON_SURFACE_VARIANT)
                                            .size(10.0),
                                    );
                                }
                            });
                            ui.add(egui::Separator::default().horizontal());

                            for (name, visible, x_str, y_str, conf_str, conf_f32) in &kp_rows {
                                let is_selected = *name == selected_kp;
                                let kp_color = canvas::kp_color(name);

                                let row_fill = if is_selected {
                                    C_SURFACE_CONTAINER_HIGHEST
                                } else {
                                    Color32::TRANSPARENT
                                };
                                let row_frame = egui::Frame::NONE
                                    .fill(row_fill)
                                    .inner_margin(egui::Margin::symmetric(2, 1))
                                    .corner_radius(egui::CornerRadius::same(3));

                                row_frame.show(ui, |ui| {
                                    ui.horizontal(|ui| {
                                        let mut vis = *visible;
                                        if ui.checkbox(&mut vis, "").changed() {
                                            visibility_change = Some((name.clone(), vis));
                                        }

                                        let name_resp = ui.add(
                                            egui::Label::new(
                                                RichText::new(name.as_str())
                                                    .font(mono_font())
                                                    .color(kp_color)
                                                    .strong(),
                                            )
                                            .sense(egui::Sense::click()),
                                        );
                                        if name_resp.clicked() {
                                            new_selected_kp = Some(name.clone());
                                        }

                                        ui.label(
                                            RichText::new(format!("{x_str},{y_str}"))
                                                .font(egui::FontId::new(
                                                    10.0,
                                                    egui::FontFamily::Monospace,
                                                ))
                                                .color(C_ON_SURFACE_VARIANT),
                                        );
                                    });

                                    ui.horizontal(|ui| {
                                        ui.add_space(18.0);
                                        ui.add(
                                            egui::ProgressBar::new(*conf_f32)
                                                .desired_width(50.0)
                                                .desired_height(4.0)
                                                .fill(kp_color),
                                        );
                                        ui.label(
                                            RichText::new(conf_str.as_str())
                                                .font(egui::FontId::new(
                                                    10.0,
                                                    egui::FontFamily::Monospace,
                                                ))
                                                .color(C_ON_SURFACE_VARIANT),
                                        );
                                    });
                                });
                            }
                        });

                        // Right: Metrics
                        ui.vertical(|ui| {
                            let metrics: &[(&str, &str)] = &[
                                ("CVA", &cva_str),
                                ("HTA", &hta_str),
                                ("FHD", &fhd_str),
                                ("dCVA", &dcva_str),
                                ("dHTA", &dhta_str),
                            ];
                            egui::Grid::new("hud_metrics_grid")
                                .num_columns(2)
                                .spacing([6.0, 2.0])
                                .show(ui, |ui| {
                                    for (label, val) in metrics {
                                        ui.label(
                                            RichText::new(*label)
                                                .font(egui::FontId::new(
                                                    11.0,
                                                    egui::FontFamily::Monospace,
                                                ))
                                                .color(C_ON_SURFACE_VARIANT),
                                        );
                                        let val_color = if *val == "--" {
                                            C_ON_SURFACE_VARIANT
                                        } else {
                                            C_ON_SURFACE
                                        };
                                        ui.label(
                                            RichText::new(*val)
                                                .font(egui::FontId::new(
                                                    11.0,
                                                    egui::FontFamily::Monospace,
                                                ))
                                                .color(val_color),
                                        );
                                        ui.end_row();
                                    }
                                });
                        });
                    });

                    ui.add_space(8.0);
                    ui.add(egui::Separator::default().horizontal());

                    // ── 8c. Classification panel (two rows) ──────────────────────────
                    ui.add_space(4.0);

                    // Active classification readout
                    ui.horizontal(|ui| {
                        ui.label(
                            RichText::new("Classification")
                                .font(body_font())
                                .color(C_ON_SURFACE)
                                .strong(),
                        );
                        if cls_val.is_some()
                            && let Some((r, g, b)) = cls_val.color()
                        {
                            ui.label(
                                RichText::new(format!("[{}]", cls_val.as_str()))
                                    .font(mono_font())
                                    .color(Color32::from_rgb(r, g, b)),
                            );
                        }
                    });

                    ui.add_space(4.0);

                    // Row 1: 1 Nat / 2 Flex / 3 Ext
                    let cls_buttons: &[(&str, Classification, (u8, u8, u8))] = &[
                        ("1 Nat", Classification::Natural, (51, 102, 153)),
                        ("2 Flex", Classification::Flexion, (153, 102, 51)),
                        ("3 Ext", Classification::Extension, (102, 153, 51)),
                    ];
                    ui.horizontal(|ui| {
                        for (label, cls, (r, g, b)) in cls_buttons {
                            let is_active = cls_val == *cls;
                            let fill = if is_active {
                                Color32::from_rgb(*r, *g, *b)
                            } else {
                                Color32::from_rgb(r / 2, g / 2, b / 2)
                            };
                            let btn = egui::Button::new(
                                RichText::new(*label)
                                    .color(Color32::WHITE)
                                    .size(11.0)
                                    .strong(),
                            )
                            .fill(fill);
                            if ui.add_sized([80.0, BTN_H], btn).clicked() {
                                cls_action = Some(cls.clone());
                            }
                        }
                    });

                    // Row 2: 0 Clr / Auto
                    ui.horizontal(|ui| {
                        if ui
                            .add_sized([80.0, BTN_H], egui::Button::new("0 Clr"))
                            .clicked()
                        {
                            cls_action = Some(Classification::None);
                        }
                        let auto_btn =
                            egui::Button::new(RichText::new("Auto").color(C_ON_SURFACE_VARIANT))
                                .fill(C_SURFACE_CONTAINER_HIGH);
                        if ui.add_sized([80.0, BTN_H], auto_btn).clicked() {
                            do_auto_classify = true;
                        }
                    });
                }); // end ScrollArea
        });

    // ── 9. Apply deferred actions ──────────────────────────────────────────────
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
            let now = ctx.input(|i| i.time);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("hud_confirm_pulse"), now));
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
            core.canvas_state.user_adjusted = false;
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
        core.canvas_state.selected_kp = name.clone();
        core.canvas_state.start_placing(&name);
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
            }
            if !vis {
                ann.status = Status::Corrected;
            }
            ann.recompute_angles();
            core.dirty = true;
        }
        core.recompute_counts();
        ctx.request_repaint();
    }

    // ── 10. CENTRAL VIEWPORT ──────────────────────────────────────────────────
    // Collect texture/img_size into locals before mutable borrow of
    // core.annotations — preserves the deferred-action borrow pattern.
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(Color32::from_rgb(10, 14, 20)))
        .show(ctx, |ui| {
            let texture_opt = core.texture.clone();
            let img_size = core.img_size;
            let frame_idx = core.current_idx;
            let time = ctx.input(|i| i.time);
            let selected_kp_snap = core.canvas_state.selected_kp.clone();
            let confirm_pulse_start: Option<f64> =
                ctx.data(|d| d.get_temp(egui::Id::new("hud_confirm_pulse")));

            let ann = core.annotations.get_mut(frame_idx);
            let action = draw_hud_viewport(
                ui,
                &mut core.canvas_state,
                ann,
                &mut core.undo_stack,
                &HudViewportParams {
                    texture: texture_opt.as_ref(),
                    img_size,
                    frame_idx,
                    time,
                    selected_kp: &selected_kp_snap,
                    confirm_pulse_start,
                },
            );

            if action.kp_moved || action.command_pushed {
                core.dirty = true;
                core.recompute_counts();
            }
        });

    // ── 11. Post-canvas baseline update ──────────────────────────────────────
    // Mirrors ui_classic::editor — must run AFTER CentralPanel to avoid borrow
    // conflicts with core.annotations.
    if let Some(ann) = core.annotations.get(core.current_idx)
        && ann.classification == Classification::Natural
        && core.dirty
    {
        core.update_baseline();
    }

    output
}

// ── Private helpers ───────────────────────────────────────────────────────────

/// Draw magnifier into a pre-allocated rect in the sidebar (not floating overlay).
fn draw_magnifier_inline(
    ui: &mut egui::Ui,
    dest_rect: egui::Rect,
    texture: Option<&egui::TextureHandle>,
    img_size: Option<[f32; 2]>,
    ann: Option<&FrameAnnotation>,
    selected_kp: &str,
) {
    let painter = ui.painter_at(dest_rect);

    // Background fill
    painter.rect_filled(dest_rect, 2.0, Color32::from_black_alpha(180));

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
    let mag_zoom = 3.0_f32;
    let mag_size = dest_rect.width();

    // Compute UV sub-rect centred on keypoint
    let kp_u = kp.x.unwrap() as f32 / img_w;
    let kp_v = kp.y.unwrap() as f32 / img_h;
    let half_u = (mag_size / 2.0) / (mag_zoom * img_w);
    let half_v = (mag_size / 2.0) / (mag_zoom * img_h);
    let uv_min = egui::Pos2::new((kp_u - half_u).max(0.0), (kp_v - half_v).max(0.0));
    let uv_max = egui::Pos2::new((kp_u + half_u).min(1.0), (kp_v + half_v).min(1.0));
    let uv_rect = egui::Rect::from_min_max(uv_min, uv_max);

    // Draw texture sub-region
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.add_rect_with_uv(dest_rect, uv_rect, Color32::WHITE);
    painter.add(egui::Shape::mesh(mesh));

    // Crosshair
    let centre = dest_rect.center();
    let ch_color =
        Color32::from_rgba_unmultiplied(C_SECONDARY.r(), C_SECONDARY.g(), C_SECONDARY.b(), 200);
    painter.circle_stroke(centre, 7.0, egui::Stroke::new(1.0, ch_color));
    painter.circle_filled(centre, 2.0, ch_color);

    // Border
    painter.rect_stroke(
        dest_rect,
        2.0,
        egui::Stroke::new(1.0, C_ON_SURFACE_VARIANT),
        egui::StrokeKind::Outside,
    );
}

fn status_color_for(status: &Status) -> Color32 {
    match status {
        Status::Unchecked => C_ON_SURFACE_VARIANT,
        Status::Confirmed => C_SECONDARY,
        Status::Corrected => C_WARN,
    }
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    /// Verify that `status_color_for` returns distinct colors for each status.
    #[test]
    fn status_color_all_variants_distinct() {
        let unc = status_color_for(&Status::Unchecked);
        let con = status_color_for(&Status::Confirmed);
        let cor = status_color_for(&Status::Corrected);
        assert_ne!(unc, con, "Unchecked and Confirmed must differ");
        assert_ne!(unc, cor, "Unchecked and Corrected must differ");
        assert_ne!(con, cor, "Confirmed and Corrected must differ");
    }

    /// SIDEBAR_W is within reasonable bounds.
    #[test]
    fn sidebar_width_reasonable() {
        const { assert!(SIDEBAR_W >= 150.0 && SIDEBAR_W <= 400.0) };
    }

    /// Button heights are positive.
    #[test]
    fn btn_heights_positive() {
        const { assert!(BTN_H > 0.0) };
        const { assert!(BIG_BTN_H > BTN_H) };
    }
}
