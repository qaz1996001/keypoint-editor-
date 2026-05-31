#![allow(dead_code)]

/// `BrowserCore` — extracted state and logic from `SessionBrowserApp`.
///
/// All UI-independent operations live here; view modules (`ui_classic`, `hud_browser`)
/// call these methods and render the results.

use std::path::PathBuf;
use crate::data::SessionInfo;
use crate::export::ExportResult;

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
    pub fn new(sessions: Vec<PathBuf>, root: PathBuf) -> Self { todo!() }
    pub fn refresh(&mut self) { todo!() }
    pub fn unique_values(&self, field: &str) -> Vec<String> { todo!() }
    pub fn matches_filter(&self, si: &SessionInfo) -> bool { todo!() }
    /// Poll async export channels. Returns `true` while export is still in flight.
    /// Does not call `ctx.request_repaint()` — callers must do that.
    pub fn poll_export(&mut self) -> bool { todo!() }
    pub fn filtered_sorted_indices(&self) -> Vec<usize> { todo!() }
    pub fn apply_sort_click(&mut self, col: usize) { todo!() }
    /// Spawn a child editor process for the selected session, passing `--ui <mode>`.
    pub fn open_selected(&self, ui_mode: crate::shell::UiMode) { todo!() }
    pub fn run_export(&mut self) { todo!() }
}
