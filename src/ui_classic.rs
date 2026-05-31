#![allow(dead_code)]

/// Classic (today's) UI layout.
///
/// `editor` = verbatim relocation of `app.rs update()` logic onto `EditorCore`.
/// `browser` = verbatim relocation of `session_browser.rs update()` logic onto `BrowserCore`.
///
/// Both functions are `todo!()` stubs in the Phase-0 skeleton; M2 fills them in.

use eframe::egui;
use crate::editor_core::EditorCore;
use crate::browser_core::BrowserCore;
use crate::shell::ViewOutput;

/// Render the classic editor layout.
///
/// Returns a `ViewOutput` that includes `toggle_requested = true` when the user
/// presses the "Switch to HUD" button.
pub fn editor(core: &mut EditorCore, ctx: &egui::Context) -> ViewOutput { todo!() }

/// Render the classic session-browser layout.
///
/// Returns a `ViewOutput` that includes `toggle_requested = true` when the user
/// presses the "Switch to HUD" button.
pub fn browser(core: &mut BrowserCore, ctx: &egui::Context) -> ViewOutput { todo!() }
