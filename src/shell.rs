#![allow(dead_code)]

/// Shell layer: `UiMode` enum, `ViewOutput`, and the two `eframe::App` shells
/// (`EditorShell`, `BrowserShell`) that dispatch to classic / HUD views.
///
/// `run_editor` and `run_session_browser` are the top-level entry points called
/// from `main`.
///
/// # Theming strategy
///
/// Theming is applied once per mode *transition*, not every frame.  The
/// `themed_for` field records which mode has already been themed; on the first
/// frame and after every toggle the shell compares `themed_for` against `mode`
/// and, when they differ, calls either `hud_theme::apply_theme` (HUD) or
/// `ctx.set_visuals(Visuals::dark())` (Classic), then sets `themed_for =
/// Some(mode)`.  Subsequent frames skip the call entirely, which avoids
/// reconstructing the `Visuals` / `Style` objects on every update.
///
/// # Repaint scoping
///
/// Only the HUD mode calls `ctx.request_repaint_after(HUD_REPAINT)` at the
/// end of each frame, achieving ~30 fps continuous animation.  Classic mode
/// leaves eframe in its default on-demand repaint state so the MiMalloc frame-
/// rate fix is not undermined by spurious wakeups.
///
/// # Font installation
///
/// Fonts are installed **once at startup** inside the `eframe::run_native`
/// creation callback:
///   1. `ui_util::setup_cjk_fonts` — loads a system CJK font into the default
///      `FontDefinitions` (proportional + monospace fallback).
///   2. `hud_theme::setup_fonts` — loads Inter + JetBrains Mono, then
///      re-appends the CJK fallback so Chinese characters still render.
///
/// Both calls run regardless of the initial `mode`, so live toggling never
/// needs a font reload.
use std::path::PathBuf;

use eframe::egui;

use crate::browser_core::BrowserCore;
use crate::editor_core::EditorCore;

// ── UI window constants ───────────────────────────────────────────────────────

/// Pixel-per-point scale applied at startup (matches the value in `app.rs`).
const UI_SCALE: f32 = 1.35;

/// Default editor window size [width, height] in logical pixels.
const EDITOR_WINDOW_SIZE: [f32; 2] = [1280.0, 860.0];

/// Default session browser window size [width, height] in logical pixels.
const BROWSER_WINDOW_SIZE: [f32; 2] = [1280.0, 860.0];

/// Minimum window size enforced on both editor and browser viewports.
const MIN_WINDOW_SIZE: [f32; 2] = [1200.0, 800.0];

// ── UiMode ───────────────────────────────────────────────────────────────────

/// Which UI skin is active.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiMode {
    #[default]
    Classic,
    Hud,
}

impl UiMode {
    /// Returns the canonical CLI argument string for this mode.
    ///
    /// ```
    /// use keypoint_editor::shell::UiMode;
    /// assert_eq!(UiMode::Classic.as_arg(), "classic");
    /// assert_eq!(UiMode::Hud.as_arg(), "hud");
    /// ```
    pub fn as_arg(self) -> &'static str {
        match self {
            UiMode::Classic => "classic",
            UiMode::Hud => "hud",
        }
    }

    /// Parses a CLI argument string (case-insensitive).
    ///
    /// Returns `UiMode::Classic` for any unrecognised string (default).
    ///
    /// ```
    /// use keypoint_editor::shell::UiMode;
    /// assert_eq!(UiMode::from_arg("hud"), UiMode::Hud);
    /// assert_eq!(UiMode::from_arg("HUD"), UiMode::Hud);
    /// assert_eq!(UiMode::from_arg("classic"), UiMode::Classic);
    /// assert_eq!(UiMode::from_arg("unknown"), UiMode::Classic);
    /// ```
    pub fn from_arg(s: &str) -> Self {
        match s.to_ascii_lowercase().as_str() {
            "hud" => UiMode::Hud,
            _ => UiMode::Classic,
        }
    }

    /// Returns the other mode (Classic ↔ HUD).
    ///
    /// ```
    /// use keypoint_editor::shell::UiMode;
    /// assert_eq!(UiMode::Classic.toggled(), UiMode::Hud);
    /// assert_eq!(UiMode::Hud.toggled(), UiMode::Classic);
    /// ```
    pub fn toggled(self) -> Self {
        match self {
            UiMode::Classic => UiMode::Hud,
            UiMode::Hud => UiMode::Classic,
        }
    }
}

// ── ViewOutput ────────────────────────────────────────────────────────────────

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

// ── Theming helpers ───────────────────────────────────────────────────────────

/// Apply the correct theme for `mode` if it has not yet been applied.
///
/// Returns `true` if the theme was (re-)applied, `false` if `themed_for`
/// already matches `mode` (no work done).
#[inline]
fn ensure_themed(ctx: &egui::Context, mode: UiMode, themed_for: &mut Option<UiMode>) -> bool {
    if *themed_for == Some(mode) {
        return false;
    }
    match mode {
        UiMode::Hud => crate::hud_theme::apply_theme(ctx),
        UiMode::Classic => ctx.set_visuals(egui::Visuals::dark()),
    }
    *themed_for = Some(mode);
    true
}

// ── Editor shell ──────────────────────────────────────────────────────────────

pub struct EditorShell {
    pub core: EditorCore,
    pub mode: UiMode,
    /// Tracks which mode the theme was last applied for, so `apply_theme` /
    /// `Visuals::dark()` are only re-applied on mode change, not every frame.
    pub themed_for: Option<UiMode>,
}

impl EditorShell {
    pub fn new(core: EditorCore, mode: UiMode) -> Self {
        Self {
            core,
            mode,
            themed_for: None,
        }
    }
}

impl eframe::App for EditorShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        // Apply theme on first frame or after a mode toggle.
        ensure_themed(ctx, self.mode, &mut self.themed_for);

        // Dispatch to the active view.
        let out = match self.mode {
            UiMode::Classic => crate::ui_classic::editor(&mut self.core, ctx),
            UiMode::Hud => crate::ui_hud::editor(&mut self.core, ctx),
        };

        // Toggle: flip mode, invalidate theme cache, request immediate repaint.
        if out.toggle_requested {
            self.mode = self.mode.toggled();
            self.themed_for = None;
            ctx.request_repaint();
        }

        // HUD-only continuous repaint for animations (~30 fps).
        // Classic mode leaves eframe in on-demand mode (MiMalloc fix).
        if self.mode == UiMode::Hud {
            ctx.request_repaint_after(HUD_REPAINT);
        }
    }
}

// ── Browser shell ─────────────────────────────────────────────────────────────

pub struct BrowserShell {
    pub core: BrowserCore,
    pub mode: UiMode,
    /// Same gate as `EditorShell::themed_for`.
    pub themed_for: Option<UiMode>,
}

impl BrowserShell {
    pub fn new(core: BrowserCore, mode: UiMode) -> Self {
        Self {
            core,
            mode,
            themed_for: None,
        }
    }
}

impl eframe::App for BrowserShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) {
        // Apply theme on first frame or after a mode toggle.
        ensure_themed(ctx, self.mode, &mut self.themed_for);

        // Dispatch to the active view.
        let out = match self.mode {
            UiMode::Classic => crate::ui_classic::browser(&mut self.core, ctx),
            UiMode::Hud => crate::ui_hud::browser(&mut self.core, ctx),
        };

        // Toggle: flip mode, invalidate theme cache, request immediate repaint.
        if out.toggle_requested {
            self.mode = self.mode.toggled();
            self.themed_for = None;
            ctx.request_repaint();
        }

        // HUD-only continuous repaint for animations (~30 fps).
        // Classic mode leaves eframe in on-demand mode (MiMalloc fix).
        if self.mode == UiMode::Hud {
            ctx.request_repaint_after(HUD_REPAINT);
        }
    }
}

// ── Entry points ──────────────────────────────────────────────────────────────

/// Launch the keypoint editor for a single session directory.
///
/// Fonts are installed once in the creation callback in this order:
///   1. `ui_util::setup_cjk_fonts` — system CJK font as primary fallback.
///   2. `hud_theme::setup_fonts` — Inter + JetBrains Mono, CJK re-appended.
///
/// Both calls run regardless of `mode` so live toggling requires no font reload.
pub fn run_editor(session_dir: PathBuf, mode: UiMode) -> eframe::Result<()> {
    let dir_name = session_dir
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let title = format!("Keypoint Editor - {dir_name}");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(EDITOR_WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE)
            .with_title(&title),
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            // Install CJK font first (sets up the base FontDefinitions).
            crate::ui_util::setup_cjk_fonts(&cc.egui_ctx);
            // Install Inter + JetBrains Mono; re-appends CJK as fallback.
            crate::hud_theme::setup_fonts(&cc.egui_ctx);
            // Scale and initial visuals (theme will be re-applied in update).
            cc.egui_ctx.set_pixels_per_point(UI_SCALE);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());

            let core = EditorCore::new(session_dir);
            Ok(Box::new(EditorShell::new(core, mode)))
        }),
    )
}

/// Launch the session browser for a collection of session directories.
///
/// Font installation is identical to `run_editor`; see its documentation.
pub fn run_session_browser(
    sessions: Vec<PathBuf>,
    root: PathBuf,
    mode: UiMode,
) -> eframe::Result<()> {
    let root_name = root
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_string();
    let title = format!("Session Browser - {root_name}");

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size(BROWSER_WINDOW_SIZE)
            .with_min_inner_size(MIN_WINDOW_SIZE)
            .with_title(&title),
        ..Default::default()
    };

    eframe::run_native(
        &title,
        options,
        Box::new(move |cc| {
            // Install CJK font first (sets up the base FontDefinitions).
            crate::ui_util::setup_cjk_fonts(&cc.egui_ctx);
            // Install Inter + JetBrains Mono; re-appends CJK as fallback.
            crate::hud_theme::setup_fonts(&cc.egui_ctx);
            // Scale and initial visuals (theme will be re-applied in update).
            cc.egui_ctx.set_pixels_per_point(UI_SCALE);
            cc.egui_ctx.set_visuals(egui::Visuals::dark());

            let core = BrowserCore::new(sessions, root);
            Ok(Box::new(BrowserShell::new(core, mode)))
        }),
    )
}

// ── Unit tests ────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_ui_mode_as_arg() {
        assert_eq!(UiMode::Classic.as_arg(), "classic");
        assert_eq!(UiMode::Hud.as_arg(), "hud");
    }

    #[test]
    fn test_ui_mode_from_arg_lowercase() {
        assert_eq!(UiMode::from_arg("classic"), UiMode::Classic);
        assert_eq!(UiMode::from_arg("hud"), UiMode::Hud);
    }

    #[test]
    fn test_ui_mode_from_arg_uppercase() {
        assert_eq!(UiMode::from_arg("CLASSIC"), UiMode::Classic);
        assert_eq!(UiMode::from_arg("HUD"), UiMode::Hud);
    }

    #[test]
    fn test_ui_mode_from_arg_mixed_case() {
        assert_eq!(UiMode::from_arg("Hud"), UiMode::Hud);
        assert_eq!(UiMode::from_arg("Classic"), UiMode::Classic);
    }

    #[test]
    fn test_ui_mode_from_arg_default_on_unknown() {
        assert_eq!(UiMode::from_arg(""), UiMode::Classic);
        assert_eq!(UiMode::from_arg("foobar"), UiMode::Classic);
        assert_eq!(UiMode::from_arg("dark"), UiMode::Classic);
    }

    #[test]
    fn test_ui_mode_toggled() {
        assert_eq!(UiMode::Classic.toggled(), UiMode::Hud);
        assert_eq!(UiMode::Hud.toggled(), UiMode::Classic);
    }

    #[test]
    fn test_ui_mode_toggle_roundtrip() {
        assert_eq!(UiMode::Classic.toggled().toggled(), UiMode::Classic);
        assert_eq!(UiMode::Hud.toggled().toggled(), UiMode::Hud);
    }

    #[test]
    fn test_ui_mode_default_is_classic() {
        assert_eq!(UiMode::default(), UiMode::Classic);
    }

    #[test]
    fn test_view_output_default_no_toggle() {
        let out = ViewOutput::default();
        assert!(!out.toggle_requested);
    }

    #[test]
    fn test_hud_repaint_duration() {
        // ~30 fps: 33 ms per frame.
        assert_eq!(HUD_REPAINT.as_millis(), 33);
    }
}
