/// UI utilities shared across windows (editor and session browser).

use eframe::egui;

/// Load a CJK font into egui so Chinese characters render correctly.
/// Tries system fonts in order: Noto Sans TC, Microsoft JhengHei, Microsoft YaHei.
pub fn setup_cjk_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();

    // Try system CJK fonts in priority order
    let candidates: &[&str] = &[
        "C:\\Windows\\Fonts\\NotoSansTC-VF.ttf",
        "C:\\Windows\\Fonts\\msjh.ttc",
        "C:\\Windows\\Fonts\\msyh.ttc",
    ];

    for path in candidates {
        if let Ok(font_data) = std::fs::read(path) {
            fonts.font_data.insert(
                "cjk".to_owned(),
                std::sync::Arc::new(egui::FontData::from_owned(font_data)),
            );
            // Prepend CJK font to proportional and monospace families
            // so Chinese glyphs are found before falling back to the default
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .insert(0, "cjk".to_owned());
            fonts
                .families
                .entry(egui::FontFamily::Monospace)
                .or_default()
                .push("cjk".to_owned());

            ctx.set_fonts(fonts);
            return;
        }
    }
    // No CJK font found — fall through with defaults (squares for CJK)
    eprintln!("Warning: no CJK font found, Chinese characters will display as squares");
}
