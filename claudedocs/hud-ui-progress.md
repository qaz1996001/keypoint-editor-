# HUD UI — Progress

Branch: `feat/hud-ui` · Maintained by the orchestrator (context-manager role). Updated each phase.

## Phase status

| Phase | Description | Status |
|-------|-------------|--------|
| Setup | claudedocs scaffold + `feat/hud-ui` base commit | ✅ done |
| Decompose | task-decomposition-expert: formal M1–M9 tasks + shared contract | ✅ done → `claudedocs/hud-ui-contract.md` |
| Phase 0 | Contract skeleton commit (compiles with stubs) | ⏳ in progress |
| Phase 1 | Wide parallel fan-out (per-module worktrees) | ✅ done (wave1: cores/theme/anim; wave2: classic/canvas/browser/shell; wave3: hud_editor) |
| Phase 2 | Ordered integration merges into `feat/hud-ui` | ✅ done (per-file checkout; 147 tests pass) |
| Phase 3 | QA + correction loop | ✅ done (code-reviewer APPROVE-WITH-NITS, review-agent ACCEPT; pulse+reticle fixed; clippy 51→18) |

Legend: ⬜ pending · ⏳ in progress · ✅ done · ❌ blocked

## Module tasks

| Module | Owner agent | Worktree | Status | Notes |
|--------|-------------|----------|--------|-------|
| M1a editor_core | rust-expert | wt (wave1) | ✅ | +26 behavior tests; integrated |
| M1b browser_core | rust-expert | wt (wave1) | ✅ | +13 tests; integrated |
| M4 hud_theme + fonts | code-reviewer | wt (wave1) | ✅ | tokens palette + Inter/JBMono + CJK fallback; integrated |
| M5 hud_anim | performance-engineer | wt (wave1) | ✅ | +41 tests (cubic-bezier scanline); integrated |
| M2a classic editor view | rust-expert | wave2 | ⏳ | relocate verbatim |
| M2b classic browser view | rust-expert | wave2 | ⏳ | relocate verbatim |
| M6 hud_canvas | performance-engineer | wave2 | ⏳ | overlay/glow/reticle/scanline/magnifier |
| M7 hud_editor | rust-expert | wave2 | ⬜ | full HUD editor layout |
| M8 hud_browser | rust-expert | wave2 | ⬜ | HUD browser layout |
| M3 shell + toggle | architect-review + rust-expert | wave2 | ⬜ | UiMode, dispatch, --ui |
| M9 tests | test-automator | wave2 | ⬜ | M1 behavior + M5 math (mostly done in M1a/M5) |

Wave 1 integrated at: cores + theme + anim. Build green, 124 tests pass.

## Log

- (setup) claudedocs created; plan copied to `hud-ui-plan.md`.

## Round 2 — user-tested UI fixes (✅ done, `bf84f50` + doc cleanup)

User tested HUD and reported 5 issues; all fixed in one rust-expert pass, review-agent ACCEPT:
1. ✅ Removed the scanline sweep.
2. ✅ Removed the "LIVE" badge.
3. ✅ Classification buttons visible — KP table is eye/ear/c7 only (already was) + sidebar wrapped in `ScrollArea`.
4. ✅ Top bar declutter — removed 4 decorative nav chips; baseline label `.truncate()`; no overlap.
5. ✅ Auto-center on open — `CanvasState.user_adjusted`: `draw_canvas` fits every frame until the user
   zooms/pans (not on keypoint drag); Home/reset re-centers. Fixes Classic too. No manual Reset needed.

147 tests pass; clippy 15 (no new). Pending: user visual confirmation in the running app.
