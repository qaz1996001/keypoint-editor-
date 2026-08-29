# Changelog

## [0.4.1] - 2026-08-29

Performance pass. No behavior, CLI, or output changes.

### Added
- 2 count-cache tests for `EditorCore` (147 → 149 total).

### Changed
- **O(1) progress counts**: `EditorCore` caches the checked / natural-frame counts instead of rescanning the whole frame list on every repaint. The cache is recomputed at each status- and classification-mutation point, including the canvas and visibility-checkbox paths in both the Classic and HUD views, so the accessors are now O(1).
- **Coalesced per-frame input**: `ui_classic` and `hud_editor` take a single `ctx.input()` lock per frame instead of ~13 separate acquisitions.
- **Per-session export dimension cache**: `export` reads each image's dimensions once per session (N reads → S). The cache is populated single-threaded and read immutably inside the rayon region, so export output stays byte-identical.

## [0.4.0] - 2026-06-01

HUD UI — a second "tactical HUD" interface alongside the original, switchable live.

### Added
- **HUD UI for the editor and the session browser** (ported from the `ref/` design): top bar, image viewport with keypoint overlay + glow + a rotating reticle on the active keypoint + HUD corner brackets + an inspector magnifier (zoomed sub-region via a UV-mapped mesh), right sidebar (keypoint table, CVA/HTA/FHD/ΔCVA/ΔHTA metrics, classification panel), and control bar. Dark "tactical" theme with bundled Inter + JetBrains Mono fonts (`assets/fonts/`), CJK fallback preserved so Chinese session names still render.
- **Live Classic↔HUD toggle**: an in-app button switches the UI at runtime with no state loss — current frame, edits, dirty flag, zoom/pan, selected keypoint, and undo stack are all preserved. Continuous repaint is scoped to the HUD view only (Classic stays on-demand, protecting the frame-rate fix). A `--ui classic|hud` CLI flag picks the startup skin; the browser forwards it to the editor it launches.
- **Confirm-flash pulse** animation on the HUD viewport.
- New tests for the extracted cores (behavior preservation) and HUD animation math (44 → 147 total).

### Changed
- **Architecture refactor**: editor/browser split into shared state+logic cores (`EditorCore`/`BrowserCore`) plus two render views, so Classic and HUD draw from the same state. New modules: `editor_core`, `browser_core`, `shell`, `ui_classic`, `ui_hud`, `hud_editor`, `hud_browser`, `hud_theme`, `hud_anim`, `hud_canvas`. The original `app.rs`/`session_browser.rs` are retained on disk as reference (no longer compiled).
- **Minimum window size** is now 1200×800 (default 1280×860).

### Fixed
- Image now auto-centers on open (auto-fits until the user zooms/pans; no manual Reset needed) — fixes Classic too.
- KP visibility checkbox toggles reliably (row-selection moved to the keypoint-name label so it no longer swallows checkbox clicks).
- Classic control-bar button rows wrap so Reset/Auto are never clipped in a narrow column.
- HUD polish from testing: removed the scanline sweep and "LIVE" badge; keypoint table limited to eye/ear/c7 with a scrollable sidebar so the classification buttons are always reachable; classification buttons on a single row (wider sidebar); decluttered top bar (no text overlap); wrapped the keyboard-hint line; status messages moved to a dedicated line so they no longer overlap other widgets.

## [0.3.0] - 2026-06-01

Async export — the UI no longer freezes during dataset export.

### Added
- **Non-blocking export**: the Session Browser "Export Done" button now runs on a background thread with a live progress bar; the window stays responsive during large exports (previously the entire copy loop blocked egui's update thread).
- **Hard-link export mode**: optional "Hard-link (faster, same disk)" checkbox uses `fs::hard_link` with an automatic copy fallback (cross-volume / destination-exists). Near-zero cost when source and output are on the same volume.
- **Parallel export copy**: image copying is rayon-parallelized. Deterministic — the seeded train/val shuffle and split stay single-threaded before the parallel region, so output is byte-identical to the serial version.
- **Project scaffolding**: `rustfmt.toml`, `CONTRIBUTING.md`, clippy `[lints]` config, expanded `.gitignore`.
- 3 new export tests (41 → 44 total): progress reaches total, hard-link label-equivalence, hard-link destination-exists fallback.

### Changed
- **`export_yolo_pose` signature**: now takes `copy_mode: CopyMode` and `progress: Option<&std::sync::mpsc::Sender<(usize, usize)>>`.
- **`SessionInfo`**: derives `Debug, Clone, PartialEq` (enables moving an owned snapshot into the export worker thread).
- **Release profile**: dependencies built at `opt-level = 3` (faster image decode) while the binary stays size-optimized (`[profile.release.package."*"]`).

### Fixed
- **UI scrubbing lag on Windows**: switched the global allocator to MiMalloc (`src/main.rs`). egui allocates heavily every frame (tessellation/shape buffers); the default Windows system allocator couldn't keep up and capped the frame rate, making slider scrubbing feel laggy. MiMalloc restores a steady 60 FPS. Root-caused by frame profiling — JPEG decode was only ~8 ms, so the bottleneck was per-frame allocation, not image loading. (See egui discussions #5587 / #5199.)

### Dependencies Added
- `rayon = "1"` (parallel export copy)
- `mimalloc = "0.1"` (faster global allocator — fixes Windows UI frame-rate)

## [0.2.0] - 2026-04-05

Full Python parity release. All 20 feature gaps closed. Architecture refactored.

### Added
- **Export YOLO Pose dataset** (H1): Session Browser "Export Done" button. 80/20 train/val split (seed 42), 80px bbox padding, data.yaml + manifest.json output.
- **Hybrid CSV support** (H2): Auto-detects hybrid_report.csv vs CVA_HTA_report.csv. Loads ViTPose extra keypoints. Round-trip preserves unmanaged columns.
- **Tab reposition mode** (H3): Tab enters placement mode. Table row click also enters placement mode. Status message shows which keypoint to place.
- **DCVA/DHTA column compatibility** (H4): Reads both Unicode (ΔCVA) and ASCII (DCVA) column names.
- **Save success message** (M1): "Saved!" status message on Ctrl+S.
- **Reset View button** (M2): In bottom panel next to Undo/Redo.
- **Unchecked count label** (M3): Orange label showing remaining unchecked frames.
- **Cursor changes** (M4): Crosshair (placing), Grabbing (dragging/panning), PointingHand (hovering keypoint).
- **Session browser table sorting** (M6): Click column headers to sort ascending/descending.
- **Selected session info** (M7): Shows subject/camera/position/frames when a session is selected.
- **ViTPose extra keypoints rendering** (L1): Semi-transparent circles + skeleton lines for hybrid CSV reference points.
- **FHD computation and display** (L2): Forehead-Horizontal Distance in info bar.
- **Session browser button styles** (L4): Green Open Editor, blue Export Done.
- **Close confirmation dialog**: Warns on unsaved changes with Save & Close / Discard / Cancel.
- **Classification system**: Keys 1/2/3/0, auto-classify (ΔCVA threshold ±5°), baseline from Natural frames.
- **Keypoint table**: Bottom panel with checkbox visibility, coords, confidence per keypoint.
- 13 new tests (28 → 41 total).

### Fixed
- **CVA formula** (CRITICAL): Added abs() to match Python CM03 definition. Result always [0°, 90°].
- **HTA formula** (CRITICAL): Changed from dot-product triangle angle to eye-ear vs vertical (CM03 definition). No longer uses C7.
- **Delta computation direction**: Changed from baseline-current to current-baseline (matching Python).
- **Auto-classify thresholds**: Corrected Flexion/Extension swap (< -5 = Flexion, > 5 = Extension).
- **Visibility checkbox**: No longer clears x/y coordinates. Re-enabling restores original position.
- **Visibility toggle**: Now marks frame as Corrected when hiding a keypoint.
- **find_nearest_kp**: Changed `?` to `else { continue }` to avoid premature function return.
- **Middle mouse pan**: Changed from `middle_clicked()` to `drag_started_by(Middle)`.
- **Session browser row selection**: Added click-to-select and double-click-to-open.
- **CSV save header**: Legacy format now writes DCVA/DHTA (ASCII) matching Python output.
- **Scroll zoom**: Reduced from 15% to 5% per step for finer control.

### Changed
- **Architecture**: Split 891-line data.rs into model.rs (types), csv_io.rs (I/O), session.rs (discovery).
- **setup_cjk_fonts**: Moved to ui_util.rs, removing session_browser → app dependency.
- **Session browser refresh**: Uses file mtime checking, only re-reads changed CSVs (was re-reading all every 5s).
- **UI scale**: Set pixels_per_point to 1.35 for larger buttons and text.
- **Bottom panel**: Two-column layout matching Python (left: slider+progress+unchecked, right: nav+actions+classification+keypoint table).

### Dependencies Added
- `rand = "0.8"` (export train/val split)
- `chrono = "0.4"` (export manifest timestamp)

## [0.1.0] - 2026-04-05

Initial Rust/egui keypoint editor.

### Added
- Editor window: image canvas with zoom/pan, keypoint drag/place/delete
- Session browser: filter by source/subject/camera/status, table with 8 columns
- CSV I/O: read/write CVA_HTA_report.csv with UTF-8 BOM
- Undo/redo: command pattern with forked history support
- Keyboard shortcuts: Space, Left/Right, Tab, Delete, Home, Ctrl+Z/Y/S
- CJK font support: loads system fonts (Noto Sans TC / JhengHei / YaHei)
- 28 unit tests
