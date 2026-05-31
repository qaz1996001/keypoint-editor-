# Plan: HUD egui UI for keypoint-editor (Classic ↔ HUD live toggle)

> Approved plan, copied from the plan-mode plan file. Source of truth for this feature.
> Branch: `feat/hud-ui`. Docs maintained in `keypoint-editor/claudedocs/`.

## Context

The keypoint-editor (Rust/egui) currently has one functional-but-plain UI (Editor + Session
Browser). The user has a polished "tactical HUD" design mockup at
`keypoint-editor/ref/keypoint-editor/` (HTML/CSS/vanilla-JS: `keypoint-editor.html`,
`css/tokens.css`, `css/app.css`, `js/app.js`). The goal is to reimplement that design in egui
as a **new UI**, **keep the existing UI intact**, and let the user **switch between them live
(in-app button)**. Both the Editor and the Session Browser get HUD versions, at **full visual
fidelity** (scanline sweep, rotating reticle, REC blink, neon glow, HUD corner brackets,
floating confidence labels, inspector magnifier).

Locked decisions (from user):
- Scope: **Editor + Session Browser** both get HUD versions.
- Switching: **in-app live toggle** (Classic ↔ HUD), not a CLI flag.
- Fidelity: **full HUD** including all animations and glow.

Constraint: HUD animations force continuous repaint, so repaint is **scoped to the HUD view
only** via `ctx.request_repaint_after(...)`; Classic view stays on-demand (protects the
MiMalloc frame-rate fix).

## Architecture: shared core + two views + live toggle

1. **Extract cores** (no behavior change): `EditorCore` (data+logic from `EditorApp`),
   `BrowserCore` (from `SessionBrowserApp`). No egui-layout code.
2. **Two render fns per core** borrowing `&mut Core`:
   - `ui_classic::editor(core, ctx)` = today's exact layout → **old UI preserved**.
   - `ui_hud::editor(core, ctx)` = new HUD layout. Same pair for the browser.
3. **Shell apps** own core + `UiMode { Classic, Hud }`, dispatch in `update()`; a toggle button
   in both layouts flips mode; only `Hud` calls `request_repaint_after(~33ms)`.
4. `main.rs` keeps CLI dispatch; spawned editor inherits mode via `--ui` arg (default Classic).

Reused unchanged: `canvas.rs`, `model.rs`, `data.rs`, `csv_io.rs`, `session.rs`, `export.rs`,
`undo.rs`, `angles.rs`, `ui_util.rs`.

## Module breakdown (one agent per module, Sonnet)

| # | Module | What | Agent |
|---|--------|------|-------|
| M1 | `editor_core.rs`, `browser_core.rs` (refactor app.rs/session_browser.rs) | Split state+logic out; no behavior change | rust-expert |
| M2 | `ui_classic.rs` | Relocate current layout verbatim; verify identical | rust-expert |
| M3 | `shell.rs` + main.rs | `UiMode`, shells, dispatch, toggle button, scoped repaint, `--ui` | architect-review + rust-expert |
| M4 | `hud_theme.rs` + `assets/fonts/` | tokens.css → Visuals/Style; Inter + JetBrains Mono; keep CJK fallback | code-reviewer |
| M5 | `hud_anim.rs` | time-based scanline/reticle/blink/pulse helpers | performance-engineer |
| M6 | `hud_canvas.rs` | HUD viewport: glow overlay, rotating reticle, scanline, corners, vignette, floating labels, magnifier (Mesh+uv subrect) | performance-engineer |
| M7 | `hud_editor.rs` | HUD editor layout (top bar / viewport / sidebar / control bar) | rust-expert |
| M8 | `hud_browser.rs` | HUD session browser | rust-expert |
| M9 | tests | M1 behavior-preservation + M5 anim-math tests | test-automator |

Adaptations: drop ref's shoulder/elbow/wrist placeholders (show real eye/ear/c7 + optional
ViTPose extra refs); wire HUD nav to real `annotations`/`current_idx`; keep all real semantics.

## Parallelism (worktree-maximized, contract-first)

- **Phase 0 — Contract skeleton (serial):** architect-review designs + rust-expert commits a
  stub skeleton defining every shared public API (core structs/methods, `UiMode`/shells,
  hud_theme/hud_anim/hud_canvas signatures, mod decls, Cargo.toml font deps). Compiles with
  `todo!()`. All worktrees branch from this commit.
- **Phase 1 — Wide fan-out (~8–10 worktrees):** each module implemented against the contract in
  its own worktree, concurrently. Peak ≈ 8–10 agents. review-agent reviews each as it lands.
- **Phase 2 — Ordered merges (serial):** merge in dependency order (cores → classic →
  theme/anim → canvas → views → shell → tests); reconcile main.rs/Cargo.toml; build+test each.
- **Phase 3 — QA + correction loop:** review-agent/code-reviewer on integrated branch.

Costs (accepted): contract-design risk; 8–10 parallel cargo builds (CPU/disk); serial merge.

## Execution method

- Worktree per module via `create-worktrees`, off `feat/hud-ui`. `master` stays clean.
- `task-decomposition-expert` formalizes tasks + contract; `context-manager` tracks progress.
- review-agent (+ code-reviewer) QA; unacceptable → back to owning agent until accepted.
- Docs in `claudedocs/`: `hud-ui-plan.md`, `hud-ui-progress.md`, `hud-ui-reviews.md`.

## Assets / dependencies

- `assets/fonts/Inter-*.ttf` + `JetBrainsMono-*.ttf` (OFL); `include_bytes!`. Keep CJK fallback.
- Optional Material-Symbols subset or egui-shape icons. No new runtime crates beyond fonts.

## Verification

- `cargo fmt --all -- --check`, `cargo clippy --all-targets` clean, `cargo test` (≥44).
- `cargo build --release` (GNU target).
- Classic == current master behavior; HUD toggles live at ~60fps; state preserved across toggle;
  visual diff vs `ref/`; browser HUD filters/sort/export work.

## Risks

- Core extraction without behavior change (mitigate: tests + diff vs master).
- Full-HUD continuous repaint vs frame-rate (scope repaint to HUD; re-profile).
- Fonts: keep CJK fallback or Chinese session names break.
