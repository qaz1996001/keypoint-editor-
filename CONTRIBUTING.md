# Contributing

Guidelines for working on **keypoint-editor**, the Rust/egui neck-posture annotation tool
for the AIAA pipeline.

## Prerequisites

- Rust stable toolchain. On Windows, use the **GNU** target:

  ```bash
  rustup default stable-x86_64-pc-windows-gnu
  ```

## Build & run

```bash
cargo build              # debug
cargo build --release    # optimized single exe (~3-5 MB)

cargo run -- --recursive inference_results/yolo26_v3   # run with args
```

See `README.md` for full CLI usage and keyboard shortcuts.

## Before you commit

All three must pass:

```bash
cargo fmt --all              # format (config: rustfmt.toml)
cargo clippy --all-targets   # lint (config: [lints] in Cargo.toml)
cargo test                   # 149 tests
```

- `cargo fmt --all -- --check` is the non-mutating form used to verify formatting.
- Clippy lints are configured via the `[lints]` table in `Cargo.toml`. Fix warnings rather
  than `#[allow(...)]`-ing them unless there's a clear reason (and note it).
- There is no CI. This local gate is the only thing between a bad commit and `master`.

## Module layout

`src/` is split by responsibility. All 19 modules below are declared in `main.rs`.

| Module | Responsibility |
|--------|----------------|
| `main.rs` | CLI parsing (clap, incl. `--ui classic\|hud`), MiMalloc global allocator, Windows UTF-8 console, entry point |
| `shell.rs` | `UiMode` / `ViewOutput` plus the `EditorShell` / `BrowserShell` `eframe::App`s that dispatch to the Classic or HUD view; owns the live toggle and per-transition theming |
| `editor_core.rs` | `EditorCore` — all editor state and logic with no layout code (frames, edits, dirty flag, classification, cached counts). Also holds the view-shared canvas / texture / close-dialog state so Classic↔HUD toggling loses nothing |
| `browser_core.rs` | `BrowserCore` — UI-independent session-browser state and logic: filter, sort, mtime refresh, background export worker + progress channel |
| `ui_classic.rs` | Classic skin: editor and browser layouts, rendered from the cores |
| `ui_hud.rs` | HUD skin facade — thin delegation to `hud_editor` / `hud_browser` |
| `hud_editor.rs` | HUD editor layout: top bar / central viewport / sidebar (KP table, metrics, classification, inspector) / control bar |
| `hud_browser.rs` | HUD session-browser layout: filter top bar, sortable table, action bottom panel |
| `hud_canvas.rs` | HUD viewport chrome painted over `canvas::draw_canvas`: corner brackets, vignette, rotating reticle, glow halos, confidence labels |
| `hud_theme.rs` | HUD design tokens + egui theme; registers the bundled Inter / JetBrains Mono faces, keeping the system CJK font as fallback |
| `hud_anim.rs` | Pure, deterministic time-based animation math for the HUD — no egui types, so it is unit-testable off-thread |
| `canvas.rs` | Image canvas: rendering, zoom/pan, keypoint hit-testing, drag / place / Ctrl+click remove; on-demand repaint |
| `model.rs` | Core domain types (`KeypointData`, `Status`, `Classification`, `FrameAnnotation`, `KP_NAMES`) |
| `angles.rs` | CVA / HTA / FHD angle math (CM03 paper definitions) |
| `csv_io.rs` | Read/write `CVA_HTA_report.csv` and `hybrid_report.csv` (UTF-8 BOM, `Status` column, baselines) |
| `session.rs` | Session discovery on disk (`find_sessions`, `SessionInfo`) |
| `data.rs` | Backward-compat re-export facade over `model` / `csv_io` / `session` |
| `export.rs` | YOLO Pose dataset export (80/20 split, `data.yaml`, `manifest.json`, rayon copy, hard-link mode) |
| `undo.rs` | Undo/redo stack (command pattern, forked history) |
| `ui_util.rs` | Shared egui helpers (system CJK font loading) |

**Not compiled**: `src/app.rs` and `src/session_browser.rs` are the pre-refactor editor and
browser windows, kept on disk as reference only — `main.rs` has no `mod` declaration for them.
Editing them will not change behavior.

Tests live inline in `#[cfg(test)]` modules within each source file.

## Conventions

- Keep modules focused; put cross-cutting helpers in `ui_util.rs` or `data.rs`.
- Match existing error handling and CSV quirks documented in the project `CLAUDE.md`
  (UTF-8 BOM via `utf-8-sig`, the `Status` column, non-ASCII paths, etc.).
- Commit messages: short imperative subject line (e.g. `Add ΔCVA auto-classify threshold`).

## Relationship to the Python pipeline

This crate is a Rust rewrite of `keypoint_editor.py`. Behavior (CSV schema, `Status` values
`unchecked`/`confirmed`/`corrected`, export format) must stay compatible with the rest of the
neck pipeline so corrected frames feed back into training. See the parent project's `CLAUDE.md`.

`keypoint_editor.py` in this directory is a **frozen April 2026 snapshot**, kept for reference
only — it is not run, not tested, and not kept in sync. The authoritative editor is the parent
repo's root `keypoint_editor.py`, which has since been refactored onto the `neck_common` module
(`from neck_common import compute_cva, compute_fhd, compute_hta, imread_unicode, ...`) and so
cannot be dropped in here as-is: its imports would not resolve in this standalone crate. When
checking behavior parity, read the parent copy, not this one.

