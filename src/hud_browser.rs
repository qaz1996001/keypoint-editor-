#![allow(dead_code)]

/// HUD session-browser view — sci-fi / heads-up-display skin for the session browser.
///
/// Phase-0 stub. M8 implements this against `BrowserCore`.

/// Render the HUD browser for one frame. Called from `ui_hud::browser`.
pub fn show(
    core: &mut crate::browser_core::BrowserCore,
    ctx: &eframe::egui::Context,
) -> crate::shell::ViewOutput {
    todo!()
}
