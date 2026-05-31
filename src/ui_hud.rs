/// HUD UI facade — trivial delegation to `hud_editor` / `hud_browser`.
///
/// This file is FULLY committed in the Phase-0 skeleton (no `todo!()`).
/// M7 and M8 implement the real logic in `hud_editor.rs` and `hud_browser.rs`
/// respectively; this file never needs to change.

use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;
use crate::shell::ViewOutput;

/// Render the HUD editor. Delegates to `hud_editor::show`.
pub fn editor(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput {
    crate::hud_editor::show(core, ctx)
}

/// Render the HUD session browser. Delegates to `hud_browser::show`.
pub fn browser(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput {
    crate::hud_browser::show(core, ctx)
}
