# Keypoint Editor (Rust/egui)

Neck posture 3-keypoint annotation editor for the AIAA pipeline. Rust rewrite of `keypoint_editor.py`.

## Features

- **3 keypoints**: eye, ear, C7 with drag, place, delete, undo/redo
- **Angles**: CVA, HTA, FHD (CM03 paper definitions)
- **Classification**: Natural / Flexion / Extension with auto-classify (ΔCVA ±5° threshold)
- **Session Browser**: filter, sort, double-click to open, progress tracking
- **Export**: YOLO Pose dataset (80/20 split, data.yaml, manifest.json)
- **Hybrid CSV**: supports both legacy CVA_HTA_report.csv and hybrid_report.csv (ViTPose)
- **Two UI skins**: Classic and a tactical HUD, switchable live via the in-app toggle or at launch with `--ui classic|hud`
- **Single exe**: ~3-5MB release binary, no runtime dependencies

## Build

Requires Rust toolchain (GNU target on Windows):

```bash
# Windows with MinGW
rustup default stable-x86_64-pc-windows-gnu
cd keypoint-editor
cargo build --release
```

## Usage

```bash
# File dialog (auto recursive mode)
keypoint-editor

# Session browser (recursive)
keypoint-editor inference_results/yolo26_v3 --recursive

# Single session
keypoint-editor "inference_results/yolo26_v3/女04號/側機/坐"

# Launch straight into the HUD skin
keypoint-editor inference_results/yolo26_v3 --recursive --ui hud
```

## Keyboard Shortcuts

| Key | Action |
|-----|--------|
| Space | Confirm + next frame |
| Left/Right | Previous/next frame |
| Tab | Next keypoint + reposition mode |
| Delete | Delete selected keypoint |
| Home | Reset view |
| Ctrl+Z/Y | Undo/Redo |
| Ctrl+S | Save |
| 1/2/3 | Classify Natural/Flexion/Extension |
| 0 | Clear classification |

## Tests

```bash
cargo test    # 149 tests
```

## License

Code is licensed under the [MIT License](LICENSE).

The fonts bundled in `assets/fonts/` are **not** covered by that license: Inter and
JetBrains Mono are both distributed under the SIL Open Font License, whose full text ships
alongside them (`Inter-OFL.txt`, `JetBrainsMono-OFL.txt`).
