# HUD UI — Reviews

review-agent (+ code-reviewer) findings per module, and correction outcomes.
Rule: unacceptable findings go back to the owning module agent until accepted.

## Summary

| Module | Reviewer | Verdict | Findings | Correction round(s) | Final |
|--------|----------|---------|----------|---------------------|-------|
| M1a editor_core | orchestrator | ✅ accept (after fix) | dropped `canvas_state`/`texture`/`img_size`/`show_close_dialog` from EditorCore → forced M2 `thread_local!`, breaking live-toggle state sharing | 1 (fixed in `f89c30a`) | core now owns shared view state; ui_classic thread_local removed; 144 tests pass |
| M1b browser_core | — | ⬜ pending | — | — | — |
| M2 classic views | — | ⬜ pending | — | — | — |
| M3 shell + toggle | — | ⬜ pending | — | — | — |
| M4 hud_theme | — | ⬜ pending | — | — | — |
| M5 hud_anim | — | ⬜ pending | — | — | — |
| M6 hud_canvas | — | ⬜ pending | — | — | — |
| M7 hud_editor | — | ⬜ pending | — | — | — |
| M8 hud_browser | — | ⬜ pending | — | — | — |
| M9 tests | — | ⬜ pending | — | — | — |

Verdict legend: ⬜ pending · ✅ accept · 🔁 changes-required (sent back) · ❌ blocked

## Details

### Final QA (Phase 3) — holistic, whole feature

- **code-reviewer: APPROVE-WITH-NITS** (no blockers). Explicitly confirmed correct: live-toggle
  repaint scoping (Hud-only `request_repaint_after`; Classic stays on-demand), state sharing via
  `EditorCore` (no `thread_local`), fonts merged with CJK fallback, behavior-preservation in
  `ui_classic`. Found ~35 new-code nits (mostly `collapsible_if`).
- **review-agent: ACCEPT**. All 4 requirements SATISFIED at code level (HUD editor+browser both
  present and wired to the SAME core methods as Classic; old UI intact; live toggle real and
  state-preserving; data semantics preserved; shoulder/elbow/wrist placeholders dropped). Flagged:
  `hud_anim::pulse` not wired; 1 imperceptible token-hex digit; decorative operator widget absent.

**Corrections applied:**
- Wired the confirm-flash `pulse` to the Confirm action (via egui temp data) + drew the expanding ring (`3dfc753`).
- Fixed `draw_reticle` per-frame heap allocations (16/frame → 1 reused Vec) (`3dfc753`).
- `clippy --fix` + `cargo fmt` across the crate; manual `C_TERTIARY` allow; clippy 51 → 18 (remaining are pre-existing in canvas/undo/model/angles).

**Items left for MANUAL GUI verification** (cannot be tested headlessly): toggle feel + state
preservation on-screen, animation rendering fidelity, CJK rendering (女04號), magnifier accuracy,
`--ui hud` child-process launch from the HUD browser, vignette/grid visual parity.

**Final gate: ACCEPT** — feature complete at code level; 147 tests pass; release builds.

### Round 2 — user-tested fixes (`bf84f50`)

review-agent **ACCEPT**. All 5 fixes SATISFIED, no regressions, 147 tests pass, clippy 15 (no new):
1/2 scanline + LIVE badge fully removed; 3 KP table eye/ear/c7 + sidebar ScrollArea; 4 nav chips removed +
baseline `.truncate()` + right_to_left group → no overlap; 5 `user_adjusted` auto-fit (set on scroll/pan,
not keypoint-drag; Home resets in both UIs; no Classic repaint regression). Stale doc comments cleaned post-review.
Manual GUI confirmation still recommended (centering on panel-settle, truncation on narrow window, scroll reachability).
