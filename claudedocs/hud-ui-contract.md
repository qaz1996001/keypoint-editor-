# HUD UI Build Contract (Phase-0 skeleton API)

Source of truth for the worktree-based parallel build. The Phase-0 skeleton is written verbatim
from Section A. All Phase-1 module agents implement against these signatures. Toggle is routed
via a returned `ViewOutput { toggle_requested }` (accepted design).

Reused **unchanged**, never re-declared: `angles.rs`, `csv_io.rs`, `session.rs`, `model.rs`,
`data.rs`, `export.rs`, `undo.rs`, `canvas.rs`, `ui_util.rs`.

Key rule: views live in other modules now, so **every method/field a view uses must be `pub`**.

---

## A. CONTRACT — Phase-0 skeleton API (write verbatim)

### A.1 `src/editor_core.rs` — `EditorCore` (from `EditorApp`)

```rust
use eframe::egui;
use std::path::PathBuf;
use crate::canvas::CanvasState;
use crate::data::{Classification, FrameAnnotation};
use crate::undo::UndoStack;

pub const AUTO_CLASSIFY_THRESHOLD: f64 = 5.0;
pub const UI_SCALE: f32 = 1.35;
pub const WINDOW_SIZE: [f32; 2] = [1100.0, 750.0];
pub const CONTROLS_MIN_HEIGHT: f32 = 175.0;
pub const BTN_H: f32 = 28.0;
pub const BIG_BTN_H: f32 = 34.0;

pub struct EditorCore {
    pub session_dir: PathBuf,
    pub annotations: Vec<FrameAnnotation>,
    pub current_idx: usize,
    pub dirty: bool,
    pub canvas_state: CanvasState,
    pub undo_stack: UndoStack,
    pub texture: Option<egui::TextureHandle>,
    pub img_size: Option<[f32; 2]>,
    pub loaded_frame_idx: Option<usize>,
    pub baseline_cva: Option<f64>,
    pub baseline_hta: Option<f64>,
    pub status_message: Option<(String, std::time::Instant)>,
    pub show_close_dialog: bool,
}

impl EditorCore {
    pub fn new(session_dir: PathBuf) -> Self { todo!() }
    pub fn load_current_image(&mut self, ctx: &egui::Context) { todo!() }
    pub fn goto_frame(&mut self, idx: usize) { todo!() }
    pub fn goto_next_unchecked(&mut self) { todo!() }
    pub fn goto_prev_unchecked(&mut self) { todo!() }
    pub fn confirm_current(&mut self) { todo!() }
    pub fn save(&mut self) { todo!() }
    pub fn do_undo(&mut self) { todo!() }
    pub fn do_redo(&mut self) { todo!() }
    pub fn delete_selected_kp(&mut self) { todo!() }
    pub fn update_baseline(&mut self) { todo!() }
    pub fn set_classification(&mut self, cls: Classification) { todo!() }
    pub fn auto_classify(&mut self) { todo!() }
    pub fn current_fhd_str(&self) -> String { todo!() }
    pub fn natural_count(&self) -> usize { todo!() }
    pub fn progress_counts(&self) -> (usize, usize) { todo!() }
    pub fn unchecked_count(&self) -> usize { todo!() }
    pub fn active_status_message(&self) -> Option<&str> { todo!() }
}
```
Bodies = verbatim logic from `app.rs:69-290`. The accessors factor out inline `update()`
expressions so Classic and HUD render identical text. Close-dialog *state* on core; dialog
*rendering* moves into each view.

### A.2 `src/browser_core.rs` — `BrowserCore` (from `SessionBrowserApp`)

```rust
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
    pub fn poll_export(&mut self) -> bool { todo!() }            // true while exporting; no repaint here
    pub fn filtered_sorted_indices(&self) -> Vec<usize> { todo!() }
    pub fn apply_sort_click(&mut self, col: usize) { todo!() }
    pub fn open_selected(&self, ui_mode: crate::shell::UiMode) { todo!() } // child gets --ui
    pub fn run_export(&mut self) { todo!() }
}
```

### A.3 `src/shell.rs` — `UiMode`, `ViewOutput`, shells, dispatch

```rust
use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum UiMode { #[default] Classic, Hud }
impl UiMode {
    pub fn as_arg(self) -> &'static str { todo!() }   // "classic"|"hud"
    pub fn from_arg(s: &str) -> Self { todo!() }
    pub fn toggled(self) -> Self { todo!() }
}

#[derive(Default)]
pub struct ViewOutput { pub toggle_requested: bool }

pub const HUD_REPAINT: std::time::Duration = std::time::Duration::from_millis(33);

pub struct EditorShell { pub core: EditorCore, pub mode: UiMode, pub themed_for: Option<UiMode> }
impl EditorShell { pub fn new(core: EditorCore, mode: UiMode) -> Self { todo!() } }
impl eframe::App for EditorShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) { todo!() }
}
pub struct BrowserShell { pub core: BrowserCore, pub mode: UiMode, pub themed_for: Option<UiMode> }
impl BrowserShell { pub fn new(core: BrowserCore, mode: UiMode) -> Self { todo!() } }
impl eframe::App for BrowserShell {
    fn update(&mut self, ctx: &egui::Context, _f: &mut eframe::Frame) { todo!() }
}

pub fn run_editor(session_dir: PathBuf, mode: UiMode) -> eframe::Result<()> { todo!() }
pub fn run_session_browser(sessions: Vec<PathBuf>, root: PathBuf, mode: UiMode) -> eframe::Result<()> { todo!() }
```
Shell dispatch: `match mode { Classic => ui_classic::editor(core,ctx), Hud => ui_hud::editor(core,ctx) }`;
if `out.toggle_requested { self.mode = self.mode.toggled(); ctx.request_repaint(); }`; if
`mode==Hud { ctx.request_repaint_after(HUD_REPAINT); }` (Classic never schedules timed repaint).
`themed_for` gates apply_theme/Visuals re-apply to mode-change only (no per-frame).
(`use std::path::PathBuf;` needed in shell.rs for run fns.)

### A.4 `src/ui_classic.rs` — verbatim relocation of today's layout
```rust
use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;
use crate::shell::ViewOutput;
pub fn editor(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput { todo!() }
pub fn browser(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput { todo!() }
```
`editor` body = `app.rs update()` 296-723 on `core`, returns ViewOutput, + one toggle button.
`browser` body = `session_browser.rs update()` 133-485 on `core`, using `poll_export`,
`filtered_sorted_indices`, `apply_sort_click`, `open_selected(UiMode::Classic)`, `run_export`.
Preserve the deferred-action/local-collection borrow pattern verbatim.

### A.5 `ui_hud.rs` (facade, FULLY committed in skeleton — no todo!()) + `hud_editor.rs` + `hud_browser.rs`
```rust
// src/ui_hud.rs  (committed complete in skeleton; trivial delegation)
use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;
use crate::shell::ViewOutput;
pub fn editor(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput { crate::hud_editor::show(core, ctx) }
pub fn browser(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput { crate::hud_browser::show(core, ctx) }

// src/hud_editor.rs
pub fn show(core: &mut crate::editor_core::EditorCore, ctx: &eframe::egui::Context) -> crate::shell::ViewOutput { todo!() }
// src/hud_browser.rs
pub fn show(core: &mut crate::browser_core::BrowserCore, ctx: &eframe::egui::Context) -> crate::shell::ViewOutput { todo!() }
```

### A.6 `src/hud_theme.rs` — tokens.css → Visuals/Style + fonts
Color consts (exact from `ref/.../css/tokens.css`): surfaces `C_BACKGROUND=#0f141b`,
`C_SURFACE_BRIGHT=#343941`, `C_SURFACE_CONTAINER*` (#090f15→#30353d); `C_PRIMARY=#a2c9ff`,
`C_PRIMARY_CONTAINER=#58a6ff`, `C_SECONDARY=#67df70`, `C_TERTIARY/ C_ERROR=#ffb4ab`,
`C_WARN=#facc15`; text `C_ON_SURFACE=#dee2ec`, `C_ON_SURFACE_VARIANT=#c0c7d4`,
`C_OUTLINE=#8b919d`, `C_OUTLINE_VARIANT=#414752`; `GLOW_PRIMARY`/`GLOW_SECONDARY` (alpha ~76).
```rust
pub fn body_font() -> egui::FontId { todo!() }      // Inter 14
pub fn mono_font() -> egui::FontId { todo!() }      // JetBrains Mono 13
pub fn label_xs_mono() -> egui::FontId { todo!() }  // mono 11
pub fn apply_theme(ctx: &egui::Context) { todo!() } // colors/spacing only, idempotent
pub fn setup_fonts(ctx: &egui::Context) { todo!() } // Inter+JBMono via include_bytes!, MERGE, keep CJK fallback
```
`setup_fonts` MUST run after `ui_util::setup_cjk_fonts` and preserve CJK as fallback.

### A.7 `src/hud_anim.rs` — pure time helpers (no egui types)
```rust
pub fn scanline_offset(time: f64) -> f32 { todo!() }  // frac of height [-1.2,1.2], 4.5s
pub fn scanline_alpha(time: f64) -> f32 { todo!() }   // [0,0.55], ~0 at ends
pub fn reticle_angle(time: f64) -> f32 { todo!() }    // radians, 2π/6s, linear
pub fn blink_alpha(time: f64) -> f32 { todo!() }      // 1.0 then 0.2, 1.3s
pub fn pulse(time: f64, start: f64, dur: f64) -> Option<f32> { todo!() } // [0,1] then None
```

### A.8 `src/hud_canvas.rs` — HUD viewport draw
```rust
use eframe::egui;
use crate::canvas::CanvasState;
use crate::data::FrameAnnotation;
use crate::undo::UndoStack;
pub struct HudViewportParams<'a> {
    pub texture: Option<&'a egui::TextureHandle>,
    pub img_size: Option<[f32; 2]>,
    pub frame_idx: usize,
    pub time: f64,
    pub selected_kp: &'a str,
}
pub fn draw_hud_viewport(ui: &mut egui::Ui, state: &mut CanvasState, ann: Option<&mut FrameAnnotation>,
    undo_stack: &mut UndoStack, params: &HudViewportParams<'_>) -> crate::canvas::CanvasAction { todo!() }
pub fn draw_magnifier(ui: &mut egui::Ui, state: &CanvasState, texture: Option<&egui::TextureHandle>,
    img_size: Option<[f32; 2]>, ann: Option<&FrameAnnotation>, selected_kp: &str) { todo!() }
pub fn draw_corner_brackets(painter: &egui::Painter, rect: egui::Rect, color: egui::Color32) { todo!() }
pub fn draw_scanline(painter: &egui::Painter, rect: egui::Rect, time: f64) { todo!() }
pub fn draw_vignette(painter: &egui::Painter, rect: egui::Rect) { todo!() }
```
Reuse default: call `canvas::draw_canvas` for base image+keypoints+interaction, overlay HUD chrome
after. Reticle uses `hud_anim::reticle_angle`; scanline `scanline_offset/alpha`; badge `blink_alpha`.
Magnifier = `Mesh::with_texture` + `add_rect_with_uv` (uv subrect, 3× zoom) + crosshair.

### A.9 `src/main.rs` — mod decls, `--ui`, dispatch
Add mods: `editor_core, browser_core, shell, ui_classic, ui_hud, hud_editor, hud_browser,
hud_theme, hud_anim, hud_canvas`. **Delete** `mod app; mod session_browser;` and the files
(run_* move to `shell.rs`). CLI gains `--ui <classic|hud>` (clap ValueEnum, default classic) →
`shell::UiMode`. Dispatch calls `shell::run_session_browser(.., mode)` / `shell::run_editor(.., mode)`.
`run_*` call `setup_cjk_fonts` then `hud_theme::setup_fonts` (both always, at startup).

### A.10 `Cargo.toml` + assets
No new crates. `assets/fonts/{Inter-Regular,Inter-SemiBold,Inter-Bold,JetBrainsMono-Regular,
JetBrainsMono-Medium,JetBrainsMono-Bold}.ttf` (OFL) loaded via `include_bytes!`. Skeleton may use
placeholder font files; M4 commits real OFL fonts + license.

---

## B. TASK GRAPH

| Task | Files | Agent | Phase-1? |
|------|-------|-------|----------|
| M1a EditorCore | `editor_core.rs`; delete app.rs logic | rust-expert | yes |
| M1b BrowserCore | `browser_core.rs`; delete session_browser.rs logic | rust-expert | yes |
| M2a/M2b Classic | `ui_classic.rs` (both fns, one owner) | rust-expert | yes |
| M3 Shell+main | `shell.rs`, `main.rs` | architect-review + rust-expert | yes |
| M4 Theme+fonts | `hud_theme.rs`, `assets/fonts/*` | code-reviewer | yes |
| M5 Anim | `hud_anim.rs` | performance-engineer | yes |
| M6 HUD canvas | `hud_canvas.rs` | performance-engineer | yes |
| M7 HUD editor | `hud_editor.rs` | rust-expert | yes |
| M8 HUD browser | `hud_browser.rs` | rust-expert | yes |
| M9 Tests | core tests + anim tests | test-automator | author yes / run Phase 2 |

## C. WAVE / WORKTREE MAP + conflict mitigations
- Phase-0 skeleton committed first; all worktrees branch from it. `ui_hud.rs` facade + all
  `mod` lines committed in skeleton → M7/M8/M3 never touch `ui_hud.rs`/`main.rs` mod list.
- `ui_classic.rs` owned by ONE worktree (M2a+M2b together) to avoid same-file conflict.
- Only M3 edits `main.rs` (CLI/dispatch); only M4 edits `Cargo.toml` (likely no change).
- Phase-2 merge order: M1a,M1b → M5 → M4 → M2(Classic, regression gate) → M6 → M7,M8 → M3 → M9.

## D. ACCEPTANCE (crisp)
Per module per the decomposition — cores build with no layout code + behavior tests; Classic ==
master; M3 `--ui` + live toggle preserves state + repaint scoped to Hud; M4 token colors + CJK
still renders; M5 pure deterministic anim math; M6 overlay/magnifier + identical interaction; M7/M8
all actions call same core methods; M9 ≥44 tests + fmt/clippy clean.

## E. RISKS
Core extraction: preserve the deferred-action borrow pattern verbatim; `loaded_frame_idx`
reload invariant; post-canvas baseline ordering. Live toggle: scope timed repaint to Hud only
(protect MiMalloc fix); restore `Visuals::dark()` on HUD→Classic via `themed_for`; install all
fonts at startup (not tied to apply_theme); **merge** fonts to keep CJK fallback (or 女04號 →
tofu); toggle must not reconstruct core (state preserved).
