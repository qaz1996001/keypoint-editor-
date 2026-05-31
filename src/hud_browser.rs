/// HUD session-browser view — sci-fi / heads-up-display skin for the session browser.
///
/// Layout
/// ──────
///  ┌─ TopBar (filter_bar) ────────────────────────────────────────────────────┐
///  │  [HUD BROWSER]  Source▾  Subject▾  Camera▾  Status▾  [N sessions]       │
///  │  [Toggle Classic]  [Refresh]                                             │
///  └──────────────────────────────────────────────────────────────────────────┘
///  ┌─ CentralPanel ───────────────────────────────────────────────────────────┐
///  │  TableBuilder: 8 sortable columns, row-select, double-click → open      │
///  └──────────────────────────────────────────────────────────────────────────┘
///  ┌─ BottomPanel (session_actions) ──────────────────────────────────────────┐
///  │  [Open Editor]  [Export Done]  □ Hard-link  progress bar (while export) │
///  │  Selected: subject/camera/position (N frames)                            │
///  └──────────────────────────────────────────────────────────────────────────┘
///
/// Export polling
/// ──────────────
/// Each frame calls `core.poll_export()`, which drains the async channels and
/// returns `true` while the export is in-flight.  The HUD shell already drives
/// `ctx.request_repaint_after(HUD_REPAINT)` for animation; here we additionally
/// call `ctx.request_repaint()` immediately when `poll_export` returns `true` so
/// the progress bar updates without waiting for the next animation tick.
///
/// Popup
/// ─────
/// When `core.export_message` is `Some(…)` a centred modal window is shown with
/// the result text and an [OK] button that clears it.
use eframe::egui::{
    self, Align, Align2, Button, Color32, Frame, Label, Layout, Margin, RichText, Sense, Stroke,
    Vec2,
};
use egui_extras::{Column, TableBuilder};

use crate::browser_core::BrowserCore;
use crate::hud_theme::{
    C_BACKGROUND, C_ERROR, C_ON_SURFACE, C_ON_SURFACE_VARIANT, C_OUTLINE_VARIANT, C_PRIMARY,
    C_SECONDARY, C_SURFACE_BRIGHT, C_SURFACE_CONTAINER, C_SURFACE_CONTAINER_HIGH,
    C_SURFACE_CONTAINER_LOWEST, C_WARN, body_font, label_xs_mono, mono_font,
};
use crate::shell::{UiMode, ViewOutput};

// ── Column metadata ───────────────────────────────────────────────────────────

const COL_NAMES: [&str; 8] = [
    "SOURCE",
    "SUBJECT",
    "CAMERA",
    "POSITION",
    "FRAMES",
    "CHECKED",
    "PROGRESS%",
    "STATUS",
];
const COL_MIN_W: [f32; 8] = [80.0, 80.0, 60.0, 60.0, 50.0, 70.0, 68.0, 70.0];

// ── HUD chrome helpers ────────────────────────────────────────────────────────

/// Draw L-shaped corner brackets at the four corners of `rect`.
fn draw_corner_brackets(painter: &egui::Painter, rect: egui::Rect, color: Color32, size: f32) {
    let s = size;
    let t = 1.5_f32;
    // Top-left
    painter.line_segment(
        [rect.left_top(), rect.left_top() + egui::vec2(s, 0.0)],
        Stroke::new(t, color),
    );
    painter.line_segment(
        [rect.left_top(), rect.left_top() + egui::vec2(0.0, s)],
        Stroke::new(t, color),
    );
    // Top-right
    painter.line_segment(
        [rect.right_top(), rect.right_top() + egui::vec2(-s, 0.0)],
        Stroke::new(t, color),
    );
    painter.line_segment(
        [rect.right_top(), rect.right_top() + egui::vec2(0.0, s)],
        Stroke::new(t, color),
    );
    // Bottom-left
    painter.line_segment(
        [rect.left_bottom(), rect.left_bottom() + egui::vec2(s, 0.0)],
        Stroke::new(t, color),
    );
    painter.line_segment(
        [rect.left_bottom(), rect.left_bottom() + egui::vec2(0.0, -s)],
        Stroke::new(t, color),
    );
    // Bottom-right
    painter.line_segment(
        [
            rect.right_bottom(),
            rect.right_bottom() + egui::vec2(-s, 0.0),
        ],
        Stroke::new(t, color),
    );
    painter.line_segment(
        [
            rect.right_bottom(),
            rect.right_bottom() + egui::vec2(0.0, -s),
        ],
        Stroke::new(t, color),
    );
}

/// Status color per the HUD palette.
fn status_color(status: &str) -> Color32 {
    match status {
        "done" => C_SECONDARY,
        "partial" => C_WARN,
        _ => C_ON_SURFACE_VARIANT,
    }
}

// ── Public entry point ────────────────────────────────────────────────────────

/// Render the HUD browser for one frame.  Called from `ui_hud::browser`.
///
/// # Export polling contract
/// `core.poll_export()` is called once per frame before any layout.  It returns
/// `true` while the background export thread is still running, which is used to
/// call `ctx.request_repaint()` immediately (progress bar needs high refresh
/// regardless of the HUD animation timer).
pub fn show(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput {
    let mut output = ViewOutput::default();

    // ── Export polling ────────────────────────────────────────────────────────
    // Must happen BEFORE layout so state is current for this frame's UI.
    if core.poll_export() {
        ctx.request_repaint();
    }

    // ── Auto-refresh every 5 seconds ─────────────────────────────────────────
    if core.last_refresh.elapsed().as_secs() >= 5 {
        core.refresh();
    }

    // Pre-compute filtered/sorted indices outside closures to avoid borrow
    // conflicts inside the table body closure (see session_browser.rs note).
    let filtered_indices = core.filtered_sorted_indices();
    let visible_count = filtered_indices.len();

    // Deferred actions collected during table body iteration.
    let mut new_selection = core.selected_idx;
    let mut should_open = false;
    let mut clicked_col: Option<usize> = None;

    // ── Top bar ───────────────────────────────────────────────────────────────
    egui::TopBottomPanel::top("hud_filter_bar")
        .frame(
            Frame::new()
                .fill(C_SURFACE_CONTAINER_LOWEST)
                .inner_margin(Margin::symmetric(12, 6))
                .stroke(Stroke::new(1.0, C_OUTLINE_VARIANT)),
        )
        .show(ctx, |ui| {
            ui.horizontal_wrapped(|ui| {
                // HUD title badge
                ui.add(
                    Label::new(
                        RichText::new("HUD BROWSER")
                            .font(label_xs_mono())
                            .color(C_PRIMARY)
                            .strong(),
                    )
                    .selectable(false),
                );

                ui.add_space(8.0);

                // ── 4 filter combos ───────────────────────────────────────────
                // Pre-collect unique values upfront so we never hold an
                // immutable borrow on `core` at the same time as a mutable one
                // (the combo's `show_ui` closure needs `&mut filter_*`).
                let source_vals = core.unique_values("source");
                let subject_vals = core.unique_values("subject");
                let camera_vals = core.unique_values("camera");
                let status_vals = core.unique_values("status");

                // (combo_id, all_label, &mut filter, unique_vals)
                let combos: [(&str, &str, &mut String, &[String]); 4] = [
                    (
                        "source_filter",
                        "All Sources",
                        &mut core.filter_source,
                        &source_vals,
                    ),
                    (
                        "subject_filter",
                        "All Subjects",
                        &mut core.filter_subject,
                        &subject_vals,
                    ),
                    (
                        "camera_filter",
                        "All Cameras",
                        &mut core.filter_camera,
                        &camera_vals,
                    ),
                    (
                        "status_filter",
                        "All Status",
                        &mut core.filter_status,
                        &status_vals,
                    ),
                ];

                for (id, all_label, filter_val, vals) in combos {
                    egui::ComboBox::from_id_salt(id)
                        .selected_text(
                            RichText::new(filter_val.as_str())
                                .font(label_xs_mono())
                                .color(if filter_val.as_str() == all_label {
                                    C_ON_SURFACE_VARIANT
                                } else {
                                    C_PRIMARY
                                }),
                        )
                        .show_ui(ui, |ui| {
                            ui.selectable_value(filter_val, all_label.to_string(), all_label);
                            for v in vals {
                                let label = v.clone();
                                ui.selectable_value(filter_val, v.clone(), label);
                            }
                        });
                }

                // Session count readout
                ui.add_space(4.0);
                ui.add(
                    Label::new(
                        RichText::new(format!("{visible_count} sessions"))
                            .font(label_xs_mono())
                            .color(C_ON_SURFACE_VARIANT),
                    )
                    .selectable(false),
                );

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // Toggle to Classic button
                    let toggle_btn = Button::new(
                        RichText::new("CLASSIC")
                            .font(label_xs_mono())
                            .color(C_ON_SURFACE_VARIANT),
                    )
                    .fill(C_SURFACE_CONTAINER_HIGH)
                    .stroke(Stroke::new(1.0, C_OUTLINE_VARIANT));
                    if ui.add(toggle_btn).clicked() {
                        output.toggle_requested = true;
                    }

                    ui.add_space(4.0);

                    // Refresh button
                    let refresh_btn = Button::new(
                        RichText::new("REFRESH")
                            .font(label_xs_mono())
                            .color(C_PRIMARY),
                    )
                    .fill(C_SURFACE_CONTAINER_HIGH)
                    .stroke(Stroke::new(1.0, C_PRIMARY));
                    if ui.add(refresh_btn).clicked() {
                        core.refresh();
                    }
                });
            });
        });

    // ── Bottom bar ────────────────────────────────────────────────────────────
    egui::TopBottomPanel::bottom("hud_session_actions")
        .frame(
            Frame::new()
                .fill(C_SURFACE_CONTAINER_LOWEST)
                .inner_margin(Margin::symmetric(12, 6))
                .stroke(Stroke::new(1.0, C_OUTLINE_VARIANT)),
        )
        .show(ctx, |ui| {
            ui.horizontal(|ui| {
                // Open Editor button (neon green, enabled only when a session is selected)
                let has_selection = core.selected_idx.is_some();
                let open_btn = Button::new(
                    RichText::new("OPEN EDITOR")
                        .font(mono_font())
                        .color(if has_selection {
                            C_BACKGROUND
                        } else {
                            C_ON_SURFACE_VARIANT
                        })
                        .strong(),
                )
                .fill(if has_selection {
                    C_SECONDARY
                } else {
                    C_SURFACE_CONTAINER_HIGH
                })
                .stroke(Stroke::new(
                    1.0,
                    if has_selection {
                        C_SECONDARY
                    } else {
                        C_OUTLINE_VARIANT
                    },
                ));
                if ui.add_enabled(has_selection, open_btn).clicked() {
                    core.open_selected(UiMode::Hud);
                }

                ui.add_space(6.0);

                // Export Done button (blue, disabled while exporting)
                let export_label = if core.exporting {
                    "EXPORTING..."
                } else {
                    "EXPORT DONE"
                };
                let export_btn = Button::new(
                    RichText::new(export_label)
                        .font(mono_font())
                        .color(if core.exporting {
                            C_ON_SURFACE_VARIANT
                        } else {
                            Color32::WHITE
                        })
                        .strong(),
                )
                .fill(if core.exporting {
                    C_SURFACE_CONTAINER_HIGH
                } else {
                    Color32::from_rgb(0x1a, 0x6f, 0xb5)
                })
                .stroke(Stroke::new(
                    1.0,
                    if core.exporting {
                        C_OUTLINE_VARIANT
                    } else {
                        C_PRIMARY
                    },
                ));
                if ui.add_enabled(!core.exporting, export_btn).clicked() {
                    core.run_export();
                }

                ui.add_space(6.0);

                // Hard-link checkbox
                ui.add_enabled_ui(!core.exporting, |ui| {
                    let cb_label = RichText::new("Hard-link")
                        .font(label_xs_mono())
                        .color(C_ON_SURFACE_VARIANT);
                    ui.checkbox(&mut core.use_hardlink, cb_label);
                });
            });

            // Progress bar while exporting
            if core.exporting {
                let (done, total) = core.export_progress;
                let frac = if total > 0 {
                    done as f32 / total as f32
                } else {
                    0.0
                };
                ui.add_space(4.0);
                ui.add(
                    egui::ProgressBar::new(frac)
                        .text(
                            RichText::new(format!("{done} / {total}"))
                                .font(label_xs_mono())
                                .color(C_ON_SURFACE),
                        )
                        .desired_width(ui.available_width())
                        .fill(C_PRIMARY),
                );
            }

            // Selection readout
            if let (Some(idx), Some(si)) = (
                core.selected_idx,
                core.selected_idx.and_then(|i| core.session_infos.get(i)),
            ) {
                let _ = idx; // suppress unused warning
                ui.add_space(2.0);
                ui.add(
                    Label::new(
                        RichText::new(format!(
                            "SEL: {}/{}/{} — {} frames, {}% done",
                            si.subject,
                            si.camera,
                            si.position,
                            si.total,
                            si.progress_pct(),
                        ))
                        .font(label_xs_mono())
                        .color(C_PRIMARY),
                    )
                    .selectable(false),
                );
            }
        });

    // ── Central panel — session table ─────────────────────────────────────────
    egui::CentralPanel::default()
        .frame(
            Frame::new()
                .fill(C_BACKGROUND)
                .inner_margin(Margin::same(0)),
        )
        .show(ctx, |ui| {
            // Corner-bracket HUD chrome around the table area
            let table_rect = ui.max_rect();
            let painter = ui.painter();
            draw_corner_brackets(painter, table_rect, C_PRIMARY, 12.0);

            let sort_column = core.sort_column;
            let sort_ascending = core.sort_ascending;

            let table = TableBuilder::new(ui)
                .striped(true)
                .resizable(true)
                .sense(Sense::click())
                .cell_layout(Layout::left_to_right(Align::Center))
                .column(Column::auto().at_least(COL_MIN_W[0]))
                .column(Column::auto().at_least(COL_MIN_W[1]))
                .column(Column::auto().at_least(COL_MIN_W[2]))
                .column(Column::auto().at_least(COL_MIN_W[3]))
                .column(Column::auto().at_least(COL_MIN_W[4]))
                .column(Column::auto().at_least(COL_MIN_W[5]))
                .column(Column::auto().at_least(COL_MIN_W[6]))
                .column(Column::remainder().at_least(COL_MIN_W[7]));

            table
                .header(22.0, |mut header| {
                    for (col_idx, &name) in COL_NAMES.iter().enumerate() {
                        header.col(|ui| {
                            let is_sort_col = sort_column == Some(col_idx);
                            let arrow = if is_sort_col {
                                if sort_ascending { " ^" } else { " v" }
                            } else {
                                ""
                            };
                            let color = if is_sort_col {
                                C_PRIMARY
                            } else {
                                C_ON_SURFACE_VARIANT
                            };
                            let text = RichText::new(format!("{name}{arrow}"))
                                .font(label_xs_mono())
                                .color(color)
                                .strong();
                            // Fill header cell with a slightly lighter surface
                            Frame::new()
                                .fill(C_SURFACE_CONTAINER_HIGH)
                                .inner_margin(Margin::symmetric(4, 2))
                                .show(ui, |ui| {
                                    if ui
                                        .add(
                                            Button::new(text)
                                                .fill(Color32::TRANSPARENT)
                                                .stroke(Stroke::NONE),
                                        )
                                        .clicked()
                                    {
                                        clicked_col = Some(col_idx);
                                    }
                                });
                        });
                    }
                })
                .body(|mut body| {
                    for &orig_idx in &filtered_indices {
                        let si = &core.session_infos[orig_idx];
                        let is_selected = core.selected_idx == Some(orig_idx);

                        // Row highlight: selected rows use primary-tinted fill.
                        let row_fill = if is_selected {
                            Color32::from_rgba_unmultiplied(
                                C_PRIMARY.r(),
                                C_PRIMARY.g(),
                                C_PRIMARY.b(),
                                35,
                            )
                        } else {
                            Color32::TRANSPARENT
                        };

                        body.row(20.0, |mut row| {
                            row.set_selected(is_selected);

                            // ── Source ────────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(&si.source)
                                            .font(mono_font())
                                            .color(C_ON_SURFACE_VARIANT),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Subject ───────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(&si.subject).font(mono_font()).color(
                                            if is_selected { C_PRIMARY } else { C_ON_SURFACE },
                                        ),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Camera ────────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(&si.camera)
                                            .font(mono_font())
                                            .color(C_ON_SURFACE_VARIANT),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Position ──────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(&si.position)
                                            .font(mono_font())
                                            .color(C_ON_SURFACE_VARIANT),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Frames (total) ────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(si.total.to_string())
                                            .font(mono_font())
                                            .color(C_ON_SURFACE),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Checked ───────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("{}/{}", si.checked, si.total))
                                            .font(mono_font())
                                            .color(C_ON_SURFACE),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Progress % ────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                let pct = si.progress_pct();
                                let bar_color = match si.status.as_str() {
                                    "done" => C_SECONDARY,
                                    "partial" => C_WARN,
                                    _ => C_SURFACE_BRIGHT,
                                };
                                // Compact inline progress bar + label
                                let bar_rect = {
                                    let (resp, painter) =
                                        ui.allocate_painter(Vec2::new(50.0, 6.0), Sense::hover());
                                    let r = resp.rect;
                                    painter.rect_filled(r, 1.0, C_OUTLINE_VARIANT);
                                    if pct > 0 {
                                        let fill_w = r.width() * pct as f32 / 100.0;
                                        painter.rect_filled(
                                            egui::Rect::from_min_size(
                                                r.min,
                                                Vec2::new(fill_w, r.height()),
                                            ),
                                            1.0,
                                            bar_color,
                                        );
                                    }
                                    r
                                };
                                let _ = bar_rect;
                                ui.add_space(2.0);
                                ui.add(
                                    Label::new(
                                        RichText::new(format!("{pct}%"))
                                            .font(label_xs_mono())
                                            .color(bar_color),
                                    )
                                    .selectable(false),
                                );
                            });
                            // ── Status ────────────────────────────────────────
                            row.col(|ui| {
                                cell_bg(ui, row_fill);
                                let s_color = status_color(&si.status);
                                ui.add(
                                    Label::new(
                                        RichText::new(&si.status)
                                            .font(label_xs_mono())
                                            .color(s_color)
                                            .strong(),
                                    )
                                    .selectable(false),
                                );
                            });

                            // Row interaction: click to select, double-click to open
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

    // ── Apply deferred mutations ──────────────────────────────────────────────
    core.selected_idx = new_selection;
    if let Some(col) = clicked_col {
        core.apply_sort_click(col);
    }
    if should_open {
        core.open_selected(UiMode::Hud);
    }

    // ── Export result popup ───────────────────────────────────────────────────
    // Clone the message to avoid holding an immutable borrow on `core` while we
    // potentially need to mutably clear it.
    let msg_clone = core.export_message.clone();
    let mut close_popup = false;
    if let Some(ref msg) = msg_clone {
        egui::Window::new(
            RichText::new("EXPORT RESULT")
                .font(label_xs_mono())
                .color(C_PRIMARY)
                .strong(),
        )
        .collapsible(false)
        .resizable(false)
        .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
        .frame(
            Frame::window(&ctx.style())
                .fill(C_SURFACE_CONTAINER)
                .stroke(Stroke::new(1.0, C_PRIMARY)),
        )
        .show(ctx, |ui| {
            // Corner brackets inside the popup
            let r = ui.max_rect().expand(4.0);
            draw_corner_brackets(ui.painter(), r, C_PRIMARY, 8.0);

            ui.add(
                Label::new(
                    RichText::new(msg.as_str())
                        .font(mono_font())
                        .color(C_ON_SURFACE),
                )
                .selectable(false),
            );
            ui.add_space(10.0);

            let ok_btn = Button::new(
                RichText::new("OK")
                    .font(mono_font())
                    .color(C_BACKGROUND)
                    .strong(),
            )
            .fill(C_PRIMARY)
            .stroke(Stroke::NONE)
            .min_size(Vec2::new(60.0, 26.0));
            if ui.add(ok_btn).clicked() {
                close_popup = true;
            }
        });
    }
    if close_popup {
        core.export_message = None;
    }

    // Dim the error color for the status column (re-export if needed):
    // C_ERROR is imported so future callers can use it without dead_code warn.
    let _ = C_ERROR;

    output
}

// ── Inline helpers ────────────────────────────────────────────────────────────

/// Fill the current cell's full allocated rectangle with `color`.
/// Used to paint the selected-row tint behind each cell independently
/// (egui_extras does not expose row backgrounds directly for custom fills).
#[inline]
fn cell_bg(ui: &mut egui::Ui, color: Color32) {
    if color != Color32::TRANSPARENT {
        let rect = ui.max_rect();
        ui.painter().rect_filled(rect, 0.0, color);
    }
}
