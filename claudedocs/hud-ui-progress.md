# HUD UI — Progress

Branch: `feat/hud-ui` · Maintained by the orchestrator (context-manager role). Updated each phase.

## Phase status

| Phase | Description | Status |
|-------|-------------|--------|
| Setup | claudedocs scaffold + `feat/hud-ui` base commit | ✅ done |
| Decompose | task-decomposition-expert: formal M1–M9 tasks + shared contract | ✅ done → `claudedocs/hud-ui-contract.md` |
| Phase 0 | Contract skeleton commit (compiles with stubs) | ⏳ in progress |
| Phase 1 | Wide parallel fan-out (per-module worktrees) | ⬜ pending |
| Phase 2 | Ordered integration merges into `feat/hud-ui` | ⬜ pending |
| Phase 3 | QA + correction loop | ⬜ pending |

Legend: ⬜ pending · ⏳ in progress · ✅ done · ❌ blocked

## Module tasks

| Module | Owner agent | Worktree | Status | Notes |
|--------|-------------|----------|--------|-------|
| M1a editor_core | rust-expert | — | ⬜ | refactor app.rs → core |
| M1b browser_core | rust-expert | — | ⬜ | refactor session_browser.rs → core |
| M2a classic editor view | rust-expert | — | ⬜ | relocate verbatim |
| M2b classic browser view | rust-expert | — | ⬜ | relocate verbatim |
| M3 shell + toggle | architect-review + rust-expert | — | ⬜ | UiMode, dispatch, --ui |
| M4 hud_theme + fonts | code-reviewer | — | ⬜ | tokens.css palette, Inter/JBMono, CJK fallback |
| M5 hud_anim | performance-engineer | — | ⬜ | time-based helpers |
| M6 hud_canvas | performance-engineer | — | ⬜ | overlay/glow/reticle/scanline/magnifier |
| M7 hud_editor | rust-expert | — | ⬜ | full HUD editor layout |
| M8 hud_browser | rust-expert | — | ⬜ | HUD browser layout |
| M9 tests | test-automator | — | ⬜ | M1 behavior + M5 math |

## Log

- (setup) claudedocs created; plan copied to `hud-ui-plan.md`.
