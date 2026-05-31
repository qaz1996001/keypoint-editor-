/// HUD design-token colors and egui theme application.
///
/// Color constants are derived verbatim from `ref/.../css/tokens.css`.
/// `setup_fonts` registers Inter (Regular/SemiBold/Bold) and JetBrains Mono
/// (Regular/Medium/Bold) via `include_bytes!` and keeps the system CJK font
/// as a fallback so Chinese session names (e.g. 女04號) continue to render.
use eframe::egui;
use egui::{
    CornerRadius, FontData, FontDefinitions, FontFamily, FontId, Margin, Shadow, Stroke, Vec2,
    Visuals,
};
use std::sync::Arc;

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

/// #93d9c8 — tertiary accent. Reserved for future use (part of the token palette).
#[allow(dead_code)]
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
pub const GLOW_PRIMARY: egui::Color32 = egui::Color32::from_rgba_premultiplied(48, 59, 76, 76);

/// Secondary glow overlay (alpha ≈ 76/255 ≈ 30%).
/// Stored as premultiplied RGBA: rgb values scaled by alpha/255.
pub const GLOW_SECONDARY: egui::Color32 = egui::Color32::from_rgba_premultiplied(30, 66, 33, 76);

// ── Font helpers ──────────────────────────────────────────────────────────────

/// Body font: Inter Regular 14pt.
pub fn body_font() -> FontId {
    FontId::new(14.0, FontFamily::Proportional)
}

/// Monospace font: JetBrains Mono Regular 13pt.
pub fn mono_font() -> FontId {
    FontId::new(13.0, FontFamily::Monospace)
}

/// Extra-small monospace label: JetBrains Mono 11pt.
pub fn label_xs_mono() -> FontId {
    FontId::new(11.0, FontFamily::Monospace)
}

// ── Theme application ─────────────────────────────────────────────────────────

/// Apply HUD colors and spacing to the egui context.
///
/// This function is **idempotent** — calling it multiple times has no side
/// effects beyond the first call per mode change. The shell gates calls via
/// `themed_for` to avoid per-frame overhead.
///
/// Does NOT load fonts; call `setup_fonts` once at startup.
pub fn apply_theme(ctx: &egui::Context) {
    let mut visuals = Visuals::dark();

    // ── Window and panel backgrounds ─────────────────────────────────────────
    visuals.window_fill = C_SURFACE_CONTAINER;
    visuals.panel_fill = C_BACKGROUND;

    // ── Text colors ──────────────────────────────────────────────────────────
    visuals.override_text_color = Some(C_ON_SURFACE);

    // ── Hyperlink / selection accent ─────────────────────────────────────────
    visuals.hyperlink_color = C_PRIMARY;
    visuals.selection.bg_fill =
        egui::Color32::from_rgba_unmultiplied(C_PRIMARY.r(), C_PRIMARY.g(), C_PRIMARY.b(), 60);
    visuals.selection.stroke = Stroke::new(1.0, C_PRIMARY);

    // Corner radius helper: tokens.css uses 2px for normal and 4px for lg.
    let cr2 = CornerRadius::same(2);
    let cr4 = CornerRadius::same(4);

    // ── Widget base colors ────────────────────────────────────────────────────
    // Inactive widgets (default resting state)
    visuals.widgets.inactive.bg_fill = C_SURFACE_CONTAINER_HIGH;
    visuals.widgets.inactive.weak_bg_fill = C_SURFACE_CONTAINER_HIGH;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, C_OUTLINE_VARIANT);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, C_ON_SURFACE_VARIANT);
    visuals.widgets.inactive.corner_radius = cr2;
    visuals.widgets.inactive.expansion = 0.0;

    // Hovered widgets
    visuals.widgets.hovered.bg_fill = C_SURFACE_CONTAINER_HIGHEST;
    visuals.widgets.hovered.weak_bg_fill = C_SURFACE_CONTAINER_HIGHEST;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, C_OUTLINE);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.5, C_ON_SURFACE);
    visuals.widgets.hovered.corner_radius = cr2;
    visuals.widgets.hovered.expansion = 1.0;

    // Active / pressed widgets
    visuals.widgets.active.bg_fill = C_PRIMARY_CONTAINER;
    visuals.widgets.active.weak_bg_fill = C_PRIMARY_CONTAINER;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, C_PRIMARY);
    visuals.widgets.active.fg_stroke = Stroke::new(2.0, egui::Color32::from_rgb(0x00, 0x31, 0x5c));
    visuals.widgets.active.corner_radius = cr2;
    visuals.widgets.active.expansion = 1.0;

    // Open (e.g. drop-down open)
    visuals.widgets.open.bg_fill = C_SURFACE_CONTAINER_HIGHEST;
    visuals.widgets.open.weak_bg_fill = C_SURFACE_CONTAINER_HIGHEST;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, C_PRIMARY);
    visuals.widgets.open.fg_stroke = Stroke::new(1.5, C_ON_SURFACE);
    visuals.widgets.open.corner_radius = cr2;
    visuals.widgets.open.expansion = 0.0;

    // Non-interactive (labels, disabled)
    visuals.widgets.noninteractive.bg_fill = C_SURFACE_CONTAINER_LOW;
    visuals.widgets.noninteractive.weak_bg_fill = C_SURFACE_CONTAINER_LOW;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, C_OUTLINE_VARIANT);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, C_ON_SURFACE_VARIANT);
    visuals.widgets.noninteractive.corner_radius = cr2;
    visuals.widgets.noninteractive.expansion = 0.0;

    // ── Window chrome ────────────────────────────────────────────────────────
    // egui 0.31: window_corner_radius / menu_corner_radius (not window_rounding).
    visuals.window_corner_radius = cr4;
    visuals.menu_corner_radius = cr4;
    visuals.window_stroke = Stroke::new(1.0, C_OUTLINE_VARIANT);

    // Shadow uses [i8; 2] offset, u8 blur/spread.
    let shadow = Shadow {
        offset: [2, 4],
        blur: 12,
        spread: 0,
        color: egui::Color32::from_black_alpha(80),
    };
    visuals.window_shadow = shadow;
    visuals.popup_shadow = Shadow {
        offset: [1, 2],
        blur: 8,
        spread: 0,
        color: egui::Color32::from_black_alpha(60),
    };

    // ── Misc ─────────────────────────────────────────────────────────────────
    visuals.clip_rect_margin = 3.0;

    ctx.set_visuals(visuals);

    // ── Spacing / style ───────────────────────────────────────────────────────
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(8.0, 4.0);
    style.spacing.button_padding = Vec2::new(8.0, 4.0);
    // Margin::symmetric takes i8 in egui 0.31.
    style.spacing.window_margin = Margin::symmetric(12, 8);
    style.spacing.menu_margin = Margin::symmetric(8, 4);
    ctx.set_style(style);
}

/// Load Inter and JetBrains Mono TTF bytes into the egui font system.
///
/// Builds a complete `FontDefinitions` from scratch:
/// - Inter at the FRONT of the Proportional family (body text, 14pt).
/// - JetBrains Mono at the FRONT of the Monospace family (code / data labels, 13pt).
/// - System CJK font (Noto Sans TC / Microsoft JhengHei / YaHei) APPENDed as
///   a fallback so Chinese characters (女04號) still render correctly.
///
/// This supersedes any prior `ctx.set_fonts` call (including from
/// `ui_util::setup_cjk_fonts`). The CJK fallback is re-applied here so that
/// a single call correctly incorporates all required glyph coverage.
pub fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();

    // ── 1. Inter — Proportional family ───────────────────────────────────────
    //
    // Inter-Regular: InterVariable.ttf (variable font, defaults to w400).
    // Inter-SemiBold: Inter-Medium.ttf (closest static available from v4 release).
    // Inter-Bold: Inter-Bold.ttf (w700 static).
    fonts.font_data.insert(
        "Inter".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Inter-SemiBold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-SemiBold.ttf"
        ))),
    );
    fonts.font_data.insert(
        "Inter-Bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/Inter-Bold.ttf"
        ))),
    );

    // Put Inter Regular at the front of Proportional (highest priority).
    // SemiBold/Bold are registered for opt-in via FontFamily::Name.
    fonts
        .families
        .entry(FontFamily::Proportional)
        .or_default()
        .insert(0, "Inter".to_owned());

    // ── 2. JetBrains Mono — Monospace family ─────────────────────────────────
    //
    // Regular: JetBrainsMono[wght].ttf (variable, defaults to w400).
    // Medium:  JetBrainsMonoNL-Medium.ttf (w500 static; NL = no ligatures variant,
    //          same glyph shapes as the ligature edition).
    // Bold:    JetBrainsMono-ExtraBold.ttf (heaviest static in v2.304 bundle).
    fonts.font_data.insert(
        "JetBrainsMono".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Regular.ttf"
        ))),
    );
    fonts.font_data.insert(
        "JetBrainsMono-Medium".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Medium.ttf"
        ))),
    );
    fonts.font_data.insert(
        "JetBrainsMono-Bold".to_owned(),
        Arc::new(FontData::from_static(include_bytes!(
            "../assets/fonts/JetBrainsMono-Bold.ttf"
        ))),
    );

    // Put JBMono Regular at the front of Monospace (highest priority).
    fonts
        .families
        .entry(FontFamily::Monospace)
        .or_default()
        .insert(0, "JetBrainsMono".to_owned());

    // ── 3. CJK fallback (system font) ────────────────────────────────────────
    //
    // Appended to the END of both families so CJK glyphs (e.g. 女04號) render
    // when Inter/JBMono don't contain the code-point. Tried in priority order:
    // Noto Sans TC (widest CJK coverage), MS JhengHei (Traditional Chinese),
    // MS YaHei (Simplified Chinese).
    let cjk_candidates: &[&str] = &[
        "C:\\Windows\\Fonts\\NotoSansTC-VF.ttf",
        "C:\\Windows\\Fonts\\msjh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
    ];

    for path in cjk_candidates {
        if let Ok(font_bytes) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_owned(),
                Arc::new(egui::FontData::from_owned(font_bytes)),
            );
            // Append CJK at the END of both families (fallback, not primary).
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("cjk".to_owned());
            fonts
                .families
                .entry(FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());
            break;
        }
    }
    // If no system CJK font is found the build still succeeds. CJK characters
    // render as replacement squares (same as the default egui fallback).

    ctx.set_fonts(fonts);
}
