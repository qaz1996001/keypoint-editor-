/// Session Browser window: lists all sessions, filter, open editor.
/// TODO: Full implementation with filtering and multi-window support.

use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use crate::export::{CopyMode, ExportResult};

pub fn run_session_browser(sessions: Vec<PathBuf>, root: PathBuf) -> eframe::Result<()> {
    let root_name = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([800.0, 600.0])
            .with_title(format!("Session Browser - {root_name}")),
        ..Default::default()
    };

    eframe::run_native(
        &format!("Session Browser - {root_name}"),
        options,
        Box::new(move |cc| {
            cc.egui_ctx.set_visuals(eframe::egui::Visuals::dark());
            cc.egui_ctx.set_pixels_per_point(crate::app::UI_SCALE);
            crate::ui_util::setup_cjk_fonts(&cc.egui_ctx);
            Ok(Box::new(SessionBrowserApp::new(sessions, root)))
        }),
    )
}

struct SessionBrowserApp {
    sessions: Vec<PathBuf>,
    root: PathBuf,
    session_infos: Vec<crate::data::SessionInfo>,
    csv_mtimes: Vec<Option<std::time::SystemTime>>,
    filter_source: String,
    filter_subject: String,
    filter_camera: String,
    filter_status: String,
    selected_idx: Option<usize>,
    last_refresh: std::time::Instant,
    sort_column: Option<usize>,
    sort_ascending: bool,
    export_message: Option<String>,
    // Async export state
    exporting: bool,
    use_hardlink: bool,
    export_rx: Option<std::sync::mpsc::Receiver<Result<ExportResult, String>>>,
    progress_rx: Option<std::sync::mpsc::Receiver<(usize, usize)>>,
    export_progress: (usize, usize),
    export_output_dir: Option<PathBuf>,
}

impl SessionBrowserApp {
    fn new(sessions: Vec<PathBuf>, root: PathBuf) -> Self {
        let session_infos: Vec<_> = sessions
            .iter()
            .map(|s| crate::data::SessionInfo::from_path(s, &root))
            .collect();

        let csv_mtimes: Vec<_> = sessions
            .iter()
            .map(|s| {
                let (csv_path, _) = crate::csv_io::detect_csv_paths(s);
                std::fs::metadata(csv_path)
                    .ok()
                    .and_then(|m| m.modified().ok())
            })
            .collect();

        Self {
            sessions,
            root,
            session_infos,
            csv_mtimes,
            filter_source: "All Sources".to_string(),
            filter_subject: "All Subjects".to_string(),
            filter_camera: "All Cameras".to_string(),
            filter_status: "All Status".to_string(),
            selected_idx: None,
            last_refresh: std::time::Instant::now(),
            sort_column: None,
            sort_ascending: true,
            export_message: None,
            exporting: false,
            use_hardlink: false,
            export_rx: None,
            progress_rx: None,
            export_progress: (0, 0),
            export_output_dir: None,
        }
    }

    fn refresh(&mut self) {
        for (i, session_path) in self.sessions.iter().enumerate() {
            let (csv_path, _) = crate::csv_io::detect_csv_paths(session_path);
            let new_mtime = std::fs::metadata(&csv_path)
                .ok()
                .and_then(|m| m.modified().ok());
            if new_mtime != self.csv_mtimes[i] {
                self.session_infos[i] =
                    crate::data::SessionInfo::from_path(session_path, &self.root);
                self.csv_mtimes[i] = new_mtime;
            }
        }
        self.last_refresh = std::time::Instant::now();
    }

    fn unique_values(&self, field: &str) -> Vec<String> {
        let mut vals: Vec<String> = self
            .session_infos
            .iter()
            .map(|si| match field {
                "source" => si.source.clone(),
                "subject" => si.subject.clone(),
                "camera" => si.camera.clone(),
                "status" => si.status.clone(),
                _ => String::new(),
            })
            .filter(|s| !s.is_empty())
            .collect();
        vals.sort();
        vals.dedup();
        vals
    }
}

impl eframe::App for SessionBrowserApp {
    fn update(&mut self, ctx: &eframe::egui::Context, _frame: &mut eframe::Frame) {
        use eframe::egui;

        // Poll async export channels each frame
        if self.exporting {
            ctx.request_repaint();

            // Drain progress updates, keeping only the latest
            if self.progress_rx.is_some() {
                let mut disconnected = false;
                if let Some(rx) = &self.progress_rx {
                    loop {
                        match rx.try_recv() {
                            Ok(p) => self.export_progress = p,
                            Err(TryRecvError::Empty) => break,
                            Err(TryRecvError::Disconnected) => {
                                disconnected = true;
                                break;
                            }
                        }
                    }
                }
                if disconnected {
                    self.progress_rx = None;
                }
            }

            // Check for result (single completion signal)
            let outcome = if let Some(rx) = &self.export_rx {
                match rx.try_recv() {
                    Ok(Ok(result)) => Some(Ok(result)),
                    Ok(Err(e)) => Some(Err(e)),
                    Err(TryRecvError::Empty) => None,
                    Err(TryRecvError::Disconnected) => {
                        Some(Err("Export failed: worker terminated unexpectedly".to_string()))
                    }
                }
            } else {
                None
            };

            if let Some(result) = outcome {
                match result {
                    Ok(r) => {
                        let out_display = self
                            .export_output_dir
                            .as_ref()
                            .map(|p| p.display().to_string())
                            .unwrap_or_default();
                        self.export_message = Some(format!(
                            "Export done: {} train, {} val, {} skipped\nSubjects: {}\nOutput: {}",
                            r.train_count,
                            r.val_count,
                            r.skipped,
                            r.subjects.join(", "),
                            out_display,
                        ));
                    }
                    Err(e) => {
                        self.export_message = Some(e);
                    }
                }
                self.exporting = false;
                self.export_rx = None;
                self.progress_rx = None;
            }
        }

        // Auto-refresh every 5 seconds
        if self.last_refresh.elapsed().as_secs() >= 5 {
            self.refresh();
        }

        // Top: filter bar
        egui::TopBottomPanel::top("filter_bar").show(ctx, |ui| {
            ui.horizontal(|ui| {
                ui.label("Filter:");

                egui::ComboBox::from_id_salt("source_filter")
                    .selected_text(&self.filter_source)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.filter_source,
                            "All Sources".to_string(),
                            "All Sources",
                        );
                        for v in self.unique_values("source") {
                            ui.selectable_value(&mut self.filter_source, v.clone(), &v);
                        }
                    });

                egui::ComboBox::from_id_salt("subject_filter")
                    .selected_text(&self.filter_subject)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.filter_subject,
                            "All Subjects".to_string(),
                            "All Subjects",
                        );
                        for v in self.unique_values("subject") {
                            ui.selectable_value(&mut self.filter_subject, v.clone(), &v);
                        }
                    });

                egui::ComboBox::from_id_salt("camera_filter")
                    .selected_text(&self.filter_camera)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.filter_camera,
                            "All Cameras".to_string(),
                            "All Cameras",
                        );
                        for v in self.unique_values("camera") {
                            ui.selectable_value(&mut self.filter_camera, v.clone(), &v);
                        }
                    });

                egui::ComboBox::from_id_salt("status_filter")
                    .selected_text(&self.filter_status)
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut self.filter_status,
                            "All Status".to_string(),
                            "All Status",
                        );
                        for v in ["--", "partial", "done"] {
                            ui.selectable_value(&mut self.filter_status, v.to_string(), v);
                        }
                    });

                let visible = self
                    .session_infos
                    .iter()
                    .filter(|si| self.matches_filter(si))
                    .count();
                ui.label(format!("{visible} sessions"));
            });
        });

        // Bottom: buttons + selected session info
        egui::TopBottomPanel::bottom("session_actions").show(ctx, |ui| {
            ui.horizontal(|ui| {
                let has_selection = self.selected_idx.is_some();
                let open_btn = egui::Button::new(
                    egui::RichText::new("Open Editor")
                        .color(egui::Color32::WHITE)
                        .strong(),
                )
                .fill(egui::Color32::from_rgb(45, 125, 70)); // #2d7d46
                if ui.add_enabled(has_selection, open_btn).clicked() {
                    self.open_selected();
                }

                let export_label = if self.exporting {
                    "Exporting\u{2026}"
                } else {
                    "Export Done"
                };
                let export_btn = egui::Button::new(
                    egui::RichText::new(export_label)
                        .color(egui::Color32::WHITE)
                        .strong(),
                )
                .fill(egui::Color32::from_rgb(26, 111, 181)); // #1a6fb5
                if ui.add_enabled(!self.exporting, export_btn).clicked() {
                    self.run_export();
                }

                ui.add_enabled_ui(!self.exporting, |ui| {
                    ui.checkbox(&mut self.use_hardlink, "Hard-link (faster, same disk)");
                });

                if ui.button("Refresh").clicked() {
                    self.refresh();
                }
            });

            // Progress bar while exporting
            if self.exporting {
                let (d, t) = self.export_progress;
                let frac = if t > 0 { d as f32 / t as f32 } else { 0.0 };
                ui.add(egui::ProgressBar::new(frac).text(format!("{d}/{t}")));
            }

            if let Some(idx) = self.selected_idx
                && let Some(si) = self.session_infos.get(idx)
            {
                ui.label(format!(
                    "Selected: {}/{}/{} ({} frames)",
                    si.subject, si.camera, si.position, si.total
                ));
            }
        });

        // Collect filtered indices upfront to avoid borrow conflicts in table closure
        let mut filtered_indices: Vec<usize> = self
            .session_infos
            .iter()
            .enumerate()
            .filter(|(_, si)| self.matches_filter(si))
            .map(|(i, _)| i)
            .collect();

        // Sort filtered indices by selected column
        if let Some(col) = self.sort_column {
            let infos = &self.session_infos;
            let asc = self.sort_ascending;
            filtered_indices.sort_by(|&a, &b| {
                let si_a = &infos[a];
                let si_b = &infos[b];
                let cmp = match col {
                    0 => si_a.source.cmp(&si_b.source),
                    1 => si_a.subject.cmp(&si_b.subject),
                    2 => si_a.camera.cmp(&si_b.camera),
                    3 => si_a.position.cmp(&si_b.position),
                    4 => si_a.total.cmp(&si_b.total),
                    5 => si_a.checked.cmp(&si_b.checked),
                    6 => si_a.progress_pct().cmp(&si_b.progress_pct()),
                    7 => si_a.status.cmp(&si_b.status),
                    _ => std::cmp::Ordering::Equal,
                };
                if asc { cmp } else { cmp.reverse() }
            });
        }

        let mut new_selection = self.selected_idx;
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

            let sort_column = self.sort_column;
            let sort_ascending = self.sort_ascending;

            let header_names = [
                "Source", "Subject", "Camera", "Position", "Frames", "Checked", "Progress",
                "Status",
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
                        let si = &self.session_infos[orig_idx];
                        let is_selected = self.selected_idx == Some(orig_idx);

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

        self.selected_idx = new_selection;
        if let Some(col) = clicked_col {
            if self.sort_column == Some(col) {
                self.sort_ascending = !self.sort_ascending;
            } else {
                self.sort_column = Some(col);
                self.sort_ascending = true;
            }
        }
        if should_open {
            self.open_selected();
        }

        // Show export result message as a popup window
        let mut close_popup = false;
        if let Some(msg) = &self.export_message {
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
            self.export_message = None;
        }
    }
}

impl SessionBrowserApp {
    /// Open the selected session in a new editor process.
    fn open_selected(&self) {
        let Some(idx) = self.selected_idx else { return };
        if let Some(path) = self.sessions.get(idx)
            && let Ok(exe) = std::env::current_exe()
        {
            let _ = std::process::Command::new(exe).arg(path).spawn();
        }
    }

    /// Export all confirmed/corrected frames as a YOLO Pose dataset (async).
    ///
    /// The native folder dialog runs on the UI thread; the heavy work is
    /// off-loaded to a background thread so the UI stays responsive.
    fn run_export(&mut self) {
        // Re-entrancy guard: do nothing if an export is already in flight
        if self.exporting {
            return;
        }

        let source_name = self
            .root
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_string();

        let default_dir = self
            .root
            .parent()
            .unwrap_or(&self.root)
            .join("dataset")
            .join(format!("aiaa_corrected_{source_name}"));

        // Native modal MUST stay on the UI thread
        let picked = rfd::FileDialog::new()
            .set_title("Select export directory")
            .set_directory(&default_dir)
            .pick_folder();

        let Some(output_dir) = picked else { return };

        // --- commit to starting the export ---
        self.exporting = true;
        self.export_progress = (0, 0);
        self.export_output_dir = Some(output_dir.clone()); // keep for popup (clone before move)

        let (result_tx, result_rx) =
            std::sync::mpsc::channel::<Result<ExportResult, String>>();
        let (progress_tx, progress_rx) = std::sync::mpsc::channel::<(usize, usize)>();

        self.export_rx = Some(result_rx);
        self.progress_rx = Some(progress_rx);

        // Clone owned data for the worker thread
        let infos = self.session_infos.clone();
        let root = self.root.clone();
        let out = output_dir;
        let copy_mode = if self.use_hardlink {
            CopyMode::HardLink
        } else {
            CopyMode::Copy
        };

        std::thread::spawn(move || {
            let r = crate::export::export_yolo_pose(&infos, &out, &root, copy_mode, Some(&progress_tx));
            let _ = result_tx.send(r);
        });
    }

    fn matches_filter(&self, si: &crate::data::SessionInfo) -> bool {
        if self.filter_source != "All Sources" && si.source != self.filter_source {
            return false;
        }
        if self.filter_subject != "All Subjects" && si.subject != self.filter_subject {
            return false;
        }
        if self.filter_camera != "All Cameras" && si.camera != self.filter_camera {
            return false;
        }
        if self.filter_status != "All Status" && si.status != self.filter_status {
            return false;
        }
        true
    }
}
