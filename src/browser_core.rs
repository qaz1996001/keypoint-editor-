#![allow(dead_code)]

/// `BrowserCore` — extracted state and logic from `SessionBrowserApp`.
///
/// All UI-independent operations live here; view modules (`ui_classic`, `hud_browser`)
/// call these methods and render the results.
use std::path::PathBuf;
use std::sync::mpsc::TryRecvError;

use crate::data::SessionInfo;
use crate::export::{CopyMode, ExportResult};

pub struct BrowserCore {
    pub sessions: Vec<PathBuf>,
    pub root: PathBuf,
    pub session_infos: Vec<SessionInfo>,
    pub csv_mtimes: Vec<Option<std::time::SystemTime>>,
    pub filter_source: String,
    pub filter_subject: String,
    pub filter_camera: String,
    pub filter_status: String,
    pub selected_idx: Option<usize>,
    pub last_refresh: std::time::Instant,
    pub sort_column: Option<usize>,
    pub sort_ascending: bool,
    pub export_message: Option<String>,
    pub exporting: bool,
    pub use_hardlink: bool,
    pub export_rx: Option<std::sync::mpsc::Receiver<Result<ExportResult, String>>>,
    pub progress_rx: Option<std::sync::mpsc::Receiver<(usize, usize)>>,
    pub export_progress: (usize, usize),
    pub export_output_dir: Option<PathBuf>,
}

impl BrowserCore {
    pub fn new(sessions: Vec<PathBuf>, root: PathBuf) -> Self {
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

    pub fn refresh(&mut self) {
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

    pub fn unique_values(&self, field: &str) -> Vec<String> {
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

    pub fn matches_filter(&self, si: &SessionInfo) -> bool {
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

    /// Poll async export channels. Returns `true` while export is still in flight.
    /// Does not call `ctx.request_repaint()` — callers must do that.
    pub fn poll_export(&mut self) -> bool {
        if !self.exporting {
            return false;
        }

        // Drain progress updates, keeping only the latest.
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

        // Check for result (single completion signal).
        let outcome = if let Some(rx) = &self.export_rx {
            match rx.try_recv() {
                Ok(Ok(result)) => Some(Ok(result)),
                Ok(Err(e)) => Some(Err(e)),
                Err(TryRecvError::Empty) => None,
                Err(TryRecvError::Disconnected) => Some(Err(
                    "Export failed: worker terminated unexpectedly".to_string(),
                )),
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

        // Return true while still exporting.
        self.exporting
    }

    pub fn filtered_sorted_indices(&self) -> Vec<usize> {
        let mut filtered_indices: Vec<usize> = self
            .session_infos
            .iter()
            .enumerate()
            .filter(|(_, si)| self.matches_filter(si))
            .map(|(i, _)| i)
            .collect();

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

        filtered_indices
    }

    pub fn apply_sort_click(&mut self, col: usize) {
        if self.sort_column == Some(col) {
            self.sort_ascending = !self.sort_ascending;
        } else {
            self.sort_column = Some(col);
            self.sort_ascending = true;
        }
    }

    /// Spawn a child editor process for the selected session, passing `--ui <mode>`.
    pub fn open_selected(&self, ui_mode: crate::shell::UiMode) {
        let Some(idx) = self.selected_idx else { return };
        if let Some(path) = self.sessions.get(idx) {
            if let Ok(exe) = std::env::current_exe() {
                let _ = std::process::Command::new(exe)
                    .arg(path)
                    .arg("--ui")
                    .arg(ui_mode.as_arg())
                    .spawn();
            }
        }
    }

    /// Export all confirmed/corrected frames as a YOLO Pose dataset (async).
    ///
    /// The native folder dialog runs on the calling thread; the heavy copy work is
    /// off-loaded to a background thread so the UI stays responsive.
    pub fn run_export(&mut self) {
        // Re-entrancy guard: do nothing if an export is already in flight.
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

        // Native modal MUST stay on the UI/calling thread.
        let picked = rfd::FileDialog::new()
            .set_title("Select export directory")
            .set_directory(&default_dir)
            .pick_folder();

        let Some(output_dir) = picked else { return };

        // Commit to starting the export.
        self.exporting = true;
        self.export_progress = (0, 0);
        self.export_output_dir = Some(output_dir.clone());

        let (result_tx, result_rx) = std::sync::mpsc::channel::<Result<ExportResult, String>>();
        let (progress_tx, progress_rx) = std::sync::mpsc::channel::<(usize, usize)>();

        self.export_rx = Some(result_rx);
        self.progress_rx = Some(progress_rx);

        // Clone owned data for the worker thread.
        let infos = self.session_infos.clone();
        let root = self.root.clone();
        let out = output_dir;
        let copy_mode = if self.use_hardlink {
            CopyMode::HardLink
        } else {
            CopyMode::Copy
        };

        std::thread::spawn(move || {
            let r =
                crate::export::export_yolo_pose(&infos, &out, &root, copy_mode, Some(&progress_tx));
            let _ = result_tx.send(r);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn create_test_session(dir: &std::path::Path, frames: usize, checked: usize) {
        let mut content = String::from(
            "\u{FEFF}Image,Eye_X,Eye_Y,Ear_X,Ear_Y,C7_X,C7_Y,CVA,HTA,DCVA,DHTA,Status,Classification\n",
        );
        for i in 0..frames {
            let status = if i < checked {
                "confirmed"
            } else {
                "unchecked"
            };
            content.push_str(&format!(
                "frame_{i:03}.jpg,100.0,200.0,150.0,250.0,120.0,350.0,78.0,45.0,,,{status},\n"
            ));
        }
        fs::write(dir.join("CVA_HTA_report.csv"), content).unwrap();
    }

    #[test]
    fn test_new_populates_session_infos() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        create_test_session(&s1, 5, 3);

        let core = BrowserCore::new(vec![s1.clone()], root.path().to_path_buf());
        assert_eq!(core.session_infos.len(), 1);
        assert_eq!(core.session_infos[0].total, 5);
        assert_eq!(core.session_infos[0].checked, 3);
        assert_eq!(core.session_infos[0].status, "partial");
        assert_eq!(core.filter_source, "All Sources");
        assert!(!core.exporting);
    }

    #[test]
    fn test_unique_values() {
        let root = tempfile::tempdir().unwrap();
        let paths = [
            root.path().join("subj1").join("cam1").join("sit"),
            root.path().join("subj1").join("cam2").join("sit"),
            root.path().join("subj2").join("cam1").join("stand"),
        ];
        for p in &paths {
            fs::create_dir_all(p).unwrap();
            create_test_session(p, 2, 2);
        }
        let sessions: Vec<PathBuf> = paths.iter().cloned().collect();
        let core = BrowserCore::new(sessions, root.path().to_path_buf());

        let subjects = core.unique_values("subject");
        assert_eq!(subjects, vec!["subj1", "subj2"]);

        let cameras = core.unique_values("camera");
        assert_eq!(cameras, vec!["cam1", "cam2"]);
    }

    #[test]
    fn test_matches_filter_all() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        create_test_session(&s1, 2, 2);

        let core = BrowserCore::new(vec![s1], root.path().to_path_buf());
        // Default filters: "All *" — everything passes.
        assert!(core.matches_filter(&core.session_infos[0]));
    }

    #[test]
    fn test_matches_filter_subject() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        let s2 = root.path().join("subj2").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();
        create_test_session(&s1, 1, 0);
        create_test_session(&s2, 1, 0);

        let mut core = BrowserCore::new(vec![s1, s2], root.path().to_path_buf());
        core.filter_subject = "subj1".to_string();

        let si0 = &core.session_infos[0].clone();
        let si1 = &core.session_infos[1].clone();
        assert!(core.matches_filter(si0));
        assert!(!core.matches_filter(si1));
    }

    #[test]
    fn test_filtered_sorted_indices_no_filter() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        let s2 = root.path().join("subj2").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();
        create_test_session(&s1, 2, 2);
        create_test_session(&s2, 3, 1);

        let core = BrowserCore::new(vec![s1, s2], root.path().to_path_buf());
        let indices = core.filtered_sorted_indices();
        assert_eq!(indices, vec![0, 1]);
    }

    #[test]
    fn test_filtered_sorted_indices_with_filter() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        let s2 = root.path().join("subj2").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();
        create_test_session(&s1, 2, 2);
        create_test_session(&s2, 3, 1);

        let mut core = BrowserCore::new(vec![s1, s2], root.path().to_path_buf());
        core.filter_subject = "subj1".to_string();

        let indices = core.filtered_sorted_indices();
        assert_eq!(indices, vec![0]);
    }

    #[test]
    fn test_filtered_sorted_indices_sort_by_subject() {
        let root = tempfile::tempdir().unwrap();
        // Create in reverse alphabetical order so sort changes things.
        let s1 = root.path().join("zebra").join("cam1").join("sit");
        let s2 = root.path().join("alpha").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        fs::create_dir_all(&s2).unwrap();
        create_test_session(&s1, 1, 0);
        create_test_session(&s2, 1, 0);

        let mut core = BrowserCore::new(vec![s1, s2], root.path().to_path_buf());
        core.sort_column = Some(1); // subject column
        core.sort_ascending = true;

        let indices = core.filtered_sorted_indices();
        // alpha < zebra, so index 1 (alpha) should come first.
        assert_eq!(indices[0], 1);
        assert_eq!(indices[1], 0);
    }

    #[test]
    fn test_apply_sort_click_toggle() {
        let root = tempfile::tempdir().unwrap();
        let mut core = BrowserCore::new(vec![], root.path().to_path_buf());

        // First click on col 2 sets it ascending.
        core.apply_sort_click(2);
        assert_eq!(core.sort_column, Some(2));
        assert!(core.sort_ascending);

        // Second click on same column toggles to descending.
        core.apply_sort_click(2);
        assert_eq!(core.sort_column, Some(2));
        assert!(!core.sort_ascending);

        // Click a different column resets to ascending.
        core.apply_sort_click(5);
        assert_eq!(core.sort_column, Some(5));
        assert!(core.sort_ascending);
    }

    #[test]
    fn test_refresh_detects_change() {
        let root = tempfile::tempdir().unwrap();
        let s1 = root.path().join("subj1").join("cam1").join("sit");
        fs::create_dir_all(&s1).unwrap();
        create_test_session(&s1, 3, 0);

        let mut core = BrowserCore::new(vec![s1.clone()], root.path().to_path_buf());
        assert_eq!(core.session_infos[0].checked, 0);

        // Simulate annotation tool checking frames by rewriting CSV.
        // Small sleep to guarantee mtime changes (1s resolution on some filesystems).
        // Since we just need the mtime to change, we can directly update the mtime
        // by writing new content.
        std::thread::sleep(std::time::Duration::from_millis(10));
        create_test_session(&s1, 3, 3);

        // Force mtime to look different by touching the file timestamp.
        // On most OSes, writing new content already updates mtime.
        core.refresh();
        assert_eq!(core.session_infos[0].checked, 3);
    }

    #[test]
    fn test_poll_export_false_when_not_exporting() {
        let root = tempfile::tempdir().unwrap();
        let mut core = BrowserCore::new(vec![], root.path().to_path_buf());
        assert!(!core.poll_export());
    }

    #[test]
    fn test_poll_export_drains_progress_and_completes() {
        let root = tempfile::tempdir().unwrap();
        let mut core = BrowserCore::new(vec![], root.path().to_path_buf());

        let (result_tx, result_rx) = std::sync::mpsc::channel::<Result<ExportResult, String>>();
        let (progress_tx, progress_rx) = std::sync::mpsc::channel::<(usize, usize)>();

        core.exporting = true;
        core.export_rx = Some(result_rx);
        core.progress_rx = Some(progress_rx);
        core.export_output_dir = Some(root.path().to_path_buf());

        // Send some progress updates.
        let _ = progress_tx.send((3, 10));
        let _ = progress_tx.send((7, 10));

        // Still in flight: no result yet.
        assert!(core.poll_export());
        assert_eq!(core.export_progress, (7, 10));

        // Now send the result.
        let _ = result_tx.send(Ok(ExportResult {
            train_count: 8,
            val_count: 2,
            skipped: 0,
            subjects: vec!["subj1".to_string()],
            data_yaml_path: root.path().join("data.yaml"),
        }));

        // poll_export should transition to done.
        let still_going = core.poll_export();
        assert!(!still_going);
        assert!(!core.exporting);
        assert!(core.export_message.is_some());
        let msg = core.export_message.as_ref().unwrap();
        assert!(msg.contains("Export done"));
        assert!(msg.contains("8 train"));
    }

    #[test]
    fn test_poll_export_error_path() {
        let root = tempfile::tempdir().unwrap();
        let mut core = BrowserCore::new(vec![], root.path().to_path_buf());

        let (result_tx, result_rx) = std::sync::mpsc::channel::<Result<ExportResult, String>>();
        let (_, progress_rx) = std::sync::mpsc::channel::<(usize, usize)>();

        core.exporting = true;
        core.export_rx = Some(result_rx);
        core.progress_rx = Some(progress_rx);

        let _ = result_tx.send(Err("something went wrong".to_string()));
        let still_going = core.poll_export();
        assert!(!still_going);
        assert!(
            core.export_message
                .as_deref()
                .unwrap()
                .contains("something went wrong")
        );
    }

    #[test]
    fn test_poll_export_worker_disconnect() {
        let root = tempfile::tempdir().unwrap();
        let mut core = BrowserCore::new(vec![], root.path().to_path_buf());

        let (result_tx, result_rx) = std::sync::mpsc::channel::<Result<ExportResult, String>>();
        let (_, progress_rx) = std::sync::mpsc::channel::<(usize, usize)>();

        core.exporting = true;
        core.export_rx = Some(result_rx);
        core.progress_rx = Some(progress_rx);

        // Drop sender to simulate unexpected thread termination.
        drop(result_tx);

        let still_going = core.poll_export();
        assert!(!still_going);
        assert!(
            core.export_message
                .as_deref()
                .unwrap()
                .contains("worker terminated unexpectedly")
        );
    }
}
