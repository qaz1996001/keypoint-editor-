#![allow(dead_code)]

/// HUD design-token colors and egui theme application.
///
/// Color constants are derived verbatim from `ref/.../css/tokens.css`.
/// `setup_fonts`, `apply_theme`, and the font-id helpers are Phase-0 stubs
/// (`todo!()`); M4 provides real TTF bytes via `include_bytes!`.
///
/// **Important:** `setup_fonts` MUST run AFTER `ui_util::setup_cjk_fonts` and
/// must MERGE its font definitions so that CJK characters still render.

use eframe::egui;

// ── Surface tokens ────────────────────────────────────────────────────────────

/// #0f141b — primary application background.
pub const C_BACKGROUND: egui::Color32 = egui::Color32::from_rgb(0x0f, 0x14, 0x1b);

/// #343941 — bright surface (cards, panels).
pub const C_SURFACE_BRIGHT: egui::Color32 = egui::Color32::from_rgb(0x34, 0x39, 0x41);

/// #090f15 — darkest surface container.
pub const C_SURFACE_CONTAINER_LOWEST: egui::Color32 = egui::Color32::from_rgb(0x09, 0x0f, 0x15);

/// #111720 — low surface container.
pub const C_SURFACE_CONTAINER_LOW: egui::Color32 = egui::Color32::from_rgb(0x11, 0x17, 0x20);

/// #1b2029 — default surface container.
pub const C_SURFACE_CONTAINER: egui::Color32 = egui::Color32::from_rgb(0x1b, 0x20, 0x29);

/// #252b33 — high surface container.
pub const C_SURFACE_CONTAINER_HIGH: egui::Color32 = egui::Color32::from_rgb(0x25, 0x2b, 0x33);

/// #30353d — highest surface container.
pub const C_SURFACE_CONTAINER_HIGHEST: egui::Color32 = egui::Color32::from_rgb(0x30, 0x35, 0x3d);

// ── Accent tokens ─────────────────────────────────────────────────────────────

/// #a2c9ff — primary accent (active indicators, selected items).
pub const C_PRIMARY: egui::Color32 = egui::Color32::from_rgb(0xa2, 0xc9, 0xff);

/// #58a6ff — primary container fill (buttons, badges).
pub const C_PRIMARY_CONTAINER: egui::Color32 = egui::Color32::from_rgb(0x58, 0xa6, 0xff);

/// #67df70 — secondary accent (confirmed / ok).
pub const C_SECONDARY: egui::Color32 = egui::Color32::from_rgb(0x67, 0xdf, 0x70);

/// #93d9c8 — tertiary accent.
pub const C_TERTIARY: egui::Color32 = egui::Color32::from_rgb(0x93, 0xd9, 0xc8);

/// #ffb4ab — error / danger.
pub const C_ERROR: egui::Color32 = egui::Color32::from_rgb(0xff, 0xb4, 0xab);

/// #facc15 — warning (unchecked frames, dirty indicator).
pub const C_WARN: egui::Color32 = egui::Color32::from_rgb(0xfa, 0xcc, 0x15);

// ── Text tokens ───────────────────────────────────────────────────────────────

/// #dee2ec — primary on-surface text.
pub const C_ON_SURFACE: egui::Color32 = egui::Color32::from_rgb(0xde, 0xe2, 0xec);

/// #c0c7d4 — secondary on-surface text (labels, hints).
pub const C_ON_SURFACE_VARIANT: egui::Color32 = egui::Color32::from_rgb(0xc0, 0xc7, 0xd4);

/// #8b919d — outline / divider.
pub const C_OUTLINE: egui::Color32 = egui::Color32::from_rgb(0x8b, 0x91, 0x9d);

/// #414752 — subtle outline / variant divider.
pub const C_OUTLINE_VARIANT: egui::Color32 = egui::Color32::from_rgb(0x41, 0x47, 0x52);

// ── Glow tokens (alpha ~76 ≈ 0x4c) ───────────────────────────────────────────

/// Primary glow overlay (alpha ≈ 76/255 ≈ 30%).
/// Stored as premultiplied RGBA: rgb values scaled by alpha/255.
pub const GLOW_PRIMARY: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(48, 59, 76, 76);

/// Secondary glow overlay (alpha ≈ 76/255 ≈ 30%).
/// Stored as premultiplied RGBA: rgb values scaled by alpha/255.
pub const GLOW_SECONDARY: egui::Color32 =
    egui::Color32::from_rgba_premultiplied(30, 66, 33, 76);

// ── Font helpers ──────────────────────────────────────────────────────────────

/// Body font: Inter Regular 14pt.
pub fn body_font() -> egui::FontId { todo!() }

/// Monospace font: JetBrains Mono Regular 13pt.
pub fn mono_font() -> egui::FontId { todo!() }

/// Extra-small monospace label: JetBrains Mono 11pt.
pub fn label_xs_mono() -> egui::FontId { todo!() }

// ── Theme application ─────────────────────────────────────────────────────────

/// Apply HUD colors and spacing to the egui context.
///
/// This function is **idempotent** — calling it multiple times has no side
/// effects beyond the first call per mode change. The shell gates calls via
/// `themed_for` to avoid per-frame overhead.
///
/// Does NOT load fonts; call `setup_fonts` once at startup.
pub fn apply_theme(ctx: &egui::Context) { todo!() }

/// Load Inter and JetBrains Mono TTF bytes into the egui font system.
///
/// **Must** be called after `ui_util::setup_cjk_fonts` so that CJK glyphs
/// remain available as a fallback. Uses font merging, not replacement.
///
/// Phase-0 stub — M4 provides the `include_bytes!` calls and real font data.
pub fn setup_fonts(ctx: &egui::Context) { todo!() }
