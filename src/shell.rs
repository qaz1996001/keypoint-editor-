#![allow(dead_code)]

/// Shell layer: `UiMode` enum, `ViewOutput`, and the two `eframe::App` shells
/// (`EditorShell`, `BrowserShell`) that dispatch to classic / HUD views.
///
/// `run_editor` and `run_session_browser` are the top-level entry points called
/// from `main`.

use std::path::PathBuf;
use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;

/// Which UI skin is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiMode {
    #[default]
    Classic,
    Hud,
}

impl UiMode {
    /// Returns the CLI argument string for this mode.
    pub fn as_arg(self) -> &'static str { todo!() }

    /// Parses from a CLI argument string (case-insensitive).
    pub fn from_arg(s: &str) -> Self { todo!() }

    /// Switches to the other mode.
    pub fn toggled(self) -> Self { todo!() }
}

/// Value returned from a view's render function.
///
/// When `toggle_requested` is `true` the shell flips its `mode` and schedules a
/// repaint — the core is NOT reconstructed so all state is preserved.
#[derive(Default)]
pub struct ViewOutput {
    pub toggle_requested: bool,
}

/// Minimum repaint interval while the HUD skin is active (≈30 fps for animations).
/// Classic mode never schedules a timed repaint.
pub const HUD_REPAINT: std::time::Duration = std::time::Duration::from_millis(33);

// ── Editor shell ──────────────────────────────────────────────────────────────

pub struct EditorShell {
    pub core: EditorCore,
    pub mode: UiMode,
    /// Tracks which mode the theme was last applied for, so `apply_theme` /
    /// `Visuals::dark()` are only re-applied on mode change, not every frame.
    pub themed_for: Option<UiMode>,
}

impl EditorShell {
    pub fn new(core: EditorCore, mode: UiMode) -> Self { todo!() }
}

impl eframe::App for EditorShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) { todo!() }
}

// ── Browser shell ─────────────────────────────────────────────────────────────

pub struct BrowserShell {
    pub core: BrowserCore,
    pub mode: UiMode,
    /// Same gate as `EditorShell::themed_for`.
    pub themed_for: Option<UiMode>,
}

impl BrowserShell {
    pub fn new(core: BrowserCore, mode: UiMode) -> Self { todo!() }
}

impl eframe::App for BrowserShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) { todo!() }
}

// ── Entry points ──────────────────────────────────────────────────────────────

/// Launch the keypoint editor for a single session directory.
pub fn run_editor(session_dir: PathBuf, mode: UiMode) -> eframe::Result<()> { todo!() }

/// Launch the session browser for a collection of session directories.
pub fn run_session_browser(sessions: Vec<PathBuf>, root: PathBuf, mode: UiMode) -> eframe::Result<()> { todo!() }
