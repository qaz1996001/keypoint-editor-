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
cargo test                   # 41 tests
```

- `cargo fmt --all -- --check` is the non-mutating form used to verify formatting.
- Clippy lints are configured via the `[lints]` table in `Cargo.toml`. Fix warnings rather
  than `#[allow(...)]`-ing them unless there's a clear reason (and note it).

## Module layout

`src/` is split by responsibility (declared in `main.rs`):

| Module | Responsibility |
|--------|----------------|
| `main.rs` | CLI parsing (clap), entry point, Windows UTF-8 console setup |
| `app.rs` | Single-session editor app + event loop |
| `canvas.rs` | Image canvas: rendering, zoom/pan, keypoint hit-testing & drag |
| `session.rs` | Session model (frames, current state, navigation) |
| `session_browser.rs` | Multi-session browser: filter, sort, progress, export |
| `data.rs` | Session discovery (`find_sessions`), shared data types |
| `model.rs` | Core domain types (keypoints, frames, classification) |
| `angles.rs` | CVA / HTA / FHD angle math (CM03 paper definitions) |
| `csv_io.rs` | Read/write `CVA_HTA_report.csv` and `hybrid_report.csv` |
| `export.rs` | YOLO Pose dataset export (80/20 split, `data.yaml`, `manifest.json`) |
| `undo.rs` | Undo/redo stack |
| `ui_util.rs` | Shared egui widgets / helpers |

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
