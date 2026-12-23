//! A modern look: soft neutral surfaces, an indigo accent, rounded controls and more air.

use egui::{Color32, CornerRadius, FontData, FontDefinitions, FontFamily, Margin, Shadow, Stroke, Vec2};
use std::sync::Arc;

#[derive(Clone, Copy)]
pub struct Palette {
    pub dark: bool,
    pub bg: Color32,
    pub surface: Color32,
    pub surface2: Color32,
    pub border: Color32,
    pub text: Color32,
    pub weak: Color32,
    pub accent: Color32,
    pub accent_soft: Color32,
    pub hover: Color32,
    pub ok: Color32,
    pub err: Color32,
    pub folder: Color32,
}

pub fn palette(dark: bool) -> Palette {
    if dark {
        Palette {
            dark,
            bg: Color32::from_rgb(22, 24, 30),
            surface: Color32::from_rgb(30, 33, 41),
            surface2: Color32::from_rgb(38, 42, 52),
            border: Color32::from_rgb(52, 57, 70),
            text: Color32::from_rgb(226, 230, 238),
            weak: Color32::from_rgb(140, 148, 166),
            accent: Color32::from_rgb(129, 140, 248),
            accent_soft: Color32::from_rgb(49, 52, 92),
            hover: Color32::from_rgb(44, 48, 60),
            ok: Color32::from_rgb(74, 222, 128),
            err: Color32::from_rgb(248, 113, 113),
            folder: Color32::from_rgb(245, 166, 35),
        }
    } else {
        Palette {
            dark,
            bg: Color32::from_rgb(243, 245, 250),
            surface: Color32::from_rgb(255, 255, 255),
            surface2: Color32::from_rgb(248, 249, 252),
            border: Color32::from_rgb(225, 229, 238),
            text: Color32::from_rgb(28, 32, 44),
            weak: Color32::from_rgb(110, 118, 136),
            accent: Color32::from_rgb(79, 70, 229),
            accent_soft: Color32::from_rgb(232, 234, 253),
            hover: Color32::from_rgb(238, 240, 247),
            ok: Color32::from_rgb(22, 163, 74),
            err: Color32::from_rgb(220, 38, 38),
            folder: Color32::from_rgb(240, 140, 20),
        }
    }
}

pub fn install_fonts(ctx: &egui::Context) {
    let mut fonts = FontDefinitions::default();
    // Use the system's UI font when it's there (nothing is bundled); keep egui's fonts as fallback
    // for symbols.
    // for each role, the first file found: Windows, then macOS, then the usual Linux places
    // (Debian/Ubuntu, Fedora, Arch)
    let candidates: [(&str, &[&str]); 4] = [
        (
            "ui",
            &[
                "C:\\Windows\\Fonts\\segoeui.ttf",
                "/System/Library/Fonts/SFNS.ttf",
                "/System/Library/Fonts/Helvetica.ttc",
                "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
            ],
        ),
        (
            "ui-semibold",
            &[
                "C:\\Windows\\Fonts\\seguisb.ttf",
                "/usr/share/fonts/truetype/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/google-noto/NotoSans-SemiBold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSans-Bold.ttf",
            ],
        ),
        (
            "mono",
            &[
                "C:\\Windows\\Fonts\\consola.ttf",
                "/System/Library/Fonts/Menlo.ttc",
                "/System/Library/Fonts/SFNSMono.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/dejavu-sans-mono-fonts/DejaVuSansMono.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/truetype/noto/NotoSansMono-Regular.ttf",
            ],
        ),
        (
            "symbols",
            &[
                "C:\\Windows\\Fonts\\seguisym.ttf",
                "/System/Library/Fonts/Apple Symbols.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu-sans-fonts/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
            ],
        ),
    ];
    let mut loaded = Vec::new();
    for (name, paths) in candidates {
        if let Some(bytes) = paths.iter().find_map(|p| std::fs::read(p).ok()) {
            fonts.font_data.insert(name.into(), Arc::new(FontData::from_owned(bytes)));
            loaded.push(name);
        }
    }
    if loaded.contains(&"ui") {
        fonts.families.entry(FontFamily::Proportional).or_default().insert(0, "ui".into());
    }
    if loaded.contains(&"symbols") {
        fonts.families.entry(FontFamily::Proportional).or_default().push("symbols".into());
        fonts.families.entry(FontFamily::Monospace).or_default().push("symbols".into());
    }
    if loaded.contains(&"mono") {
        fonts.families.entry(FontFamily::Monospace).or_default().insert(0, "mono".into());
    }
    if loaded.contains(&"ui-semibold") {
        let mut fam = vec!["ui-semibold".to_string()];
        fam.extend(fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default());
        fonts.families.insert(FontFamily::Name("semibold".into()), fam);
    } else {
        let fam = fonts.families.get(&FontFamily::Proportional).cloned().unwrap_or_default();
        fonts.families.insert(FontFamily::Name("semibold".into()), fam);
    }
    ctx.set_fonts(fonts);
}

/// Shortcut text as the system writes it: "Ctrl+S" on Windows and Linux, "Cmd+S" on macOS
/// (the keys themselves already follow the system: egui's COMMAND modifier).
/// The room a window in the middle of Dbnova has for its content: the app window less a margin
/// on every side, so it stays whole also at the smallest size (900×560).
pub fn window_room(ctx: &egui::Context) -> egui::Vec2 {
    let r = ctx.content_rect();
    egui::vec2((r.width() - 48.0).max(300.0), (r.height() - 40.0).max(200.0))
}

pub fn kbd(text: &str) -> String {
    let text = keys_in(crate::i18n::lang(), text);
    if cfg!(target_os = "macos") { text.replace("Ctrl+", "Cmd+").replace("Alt+", "Option+") } else { text }
}

/// The names of the keys as the texts write them (in en.json too) and in English: translated
/// only here.
pub const KEYS: &[(&str, &str)] = &[("Maiusc", "Shift"), ("Invio", "Enter"), ("Canc", "Del"), ("Spazio", "Space")];

fn keys_in(l: crate::i18n::Lang, text: &str) -> String {
    if l != crate::i18n::Lang::En {
        return text.to_string();
    }
    // the menus call the same key "Elimina" next to "Cancella connessione"
    if text == "Elimina" {
        return "Del".into();
    }
    // whole words only: "Canc" isn't in "Cancel"
    text.split_inclusive(|c: char| !c.is_alphanumeric())
        .map(|piece| {
            let word = piece.trim_end_matches(|c: char| !c.is_alphanumeric());
            match KEYS.iter().find(|k| k.0 == word) {
                Some((_, english)) => format!("{english}{}", &piece[word.len()..]),
                None => piece.to_string(),
            }
        })
        .collect()
}

pub fn semibold(size: f32) -> egui::FontId {
    egui::FontId::new(size, FontFamily::Name("semibold".into()))
}

/// The theme setting: "chiaro", "scuro" or "auto" (follow the system).
pub fn preference(mode: &str) -> egui::ThemePreference {
    match mode {
        "chiaro" => egui::ThemePreference::Light,
        "scuro" => egui::ThemePreference::Dark,
        _ => egui::ThemePreference::System,
    }
}

/// Sets up both looks (egui keeps one style per theme) and picks the one to show: with "auto"
/// egui follows the system, also when it changes while the app is open; when the system doesn't
/// say (some Linux desktops), the dark one.
pub fn apply(ctx: &egui::Context, mode: &str) {
    ctx.style_mut_of(egui::Theme::Dark, |s| style(s, true));
    ctx.style_mut_of(egui::Theme::Light, |s| style(s, false));
    ctx.options_mut(|o| o.fallback_theme = egui::Theme::Dark);
    ctx.set_theme(preference(mode));
}

fn style(style: &mut egui::Style, dark: bool) {
    let p = palette(dark);
    {
        use egui::{FontId, TextStyle};
        style.text_styles = [
            (TextStyle::Small, FontId::proportional(11.5)),
            (TextStyle::Body, FontId::proportional(13.5)),
            (TextStyle::Button, FontId::proportional(13.5)),
            (TextStyle::Heading, FontId::new(18.0, FontFamily::Name("semibold".into()))),
            (TextStyle::Monospace, FontId::monospace(13.5)),
        ]
        .into();
        style.spacing.item_spacing = Vec2::new(8.0, 5.0);
        style.spacing.button_padding = Vec2::new(10.0, 4.0);
        style.spacing.interact_size.y = 26.0;
        style.spacing.menu_margin = Margin::same(6);
        style.spacing.window_margin = Margin::same(14);
        style.spacing.indent = 16.0;

        let v = &mut style.visuals;
        *v = if dark { egui::Visuals::dark() } else { egui::Visuals::light() };
        v.panel_fill = p.bg;
        v.window_fill = p.surface;
        v.extreme_bg_color = p.surface;
        v.faint_bg_color = p.surface2;
        v.code_bg_color = p.surface2;
        v.window_stroke = Stroke::new(1.0, p.border);
        v.window_corner_radius = CornerRadius::same(12);
        v.menu_corner_radius = CornerRadius::same(10);
        v.window_shadow = Shadow { offset: [0, 10], blur: 30, spread: 0, color: Color32::from_black_alpha(if dark { 120 } else { 40 }) };
        v.popup_shadow = Shadow { offset: [0, 6], blur: 18, spread: 0, color: Color32::from_black_alpha(if dark { 110 } else { 30 }) };
        v.selection.bg_fill = p.accent_soft;
        v.selection.stroke = Stroke::new(1.0, p.accent);
        v.hyperlink_color = p.accent;
        v.striped = true;
        let r = CornerRadius::same(7);
        v.widgets.noninteractive.bg_fill = p.surface;
        v.widgets.noninteractive.weak_bg_fill = p.surface;
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, p.border);
        v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.noninteractive.corner_radius = r;
        v.widgets.inactive.bg_fill = p.surface2;
        v.widgets.inactive.weak_bg_fill = p.surface2;
        v.widgets.inactive.bg_stroke = Stroke::new(1.0, p.border);
        v.widgets.inactive.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.inactive.corner_radius = r;
        v.widgets.hovered.bg_fill = p.hover;
        v.widgets.hovered.weak_bg_fill = p.hover;
        v.widgets.hovered.bg_stroke = Stroke::new(1.0, p.accent.gamma_multiply(0.6));
        v.widgets.hovered.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.hovered.corner_radius = r;
        v.widgets.active.bg_fill = p.accent_soft;
        v.widgets.active.weak_bg_fill = p.accent_soft;
        v.widgets.active.bg_stroke = Stroke::new(1.0, p.accent);
        v.widgets.active.fg_stroke = Stroke::new(1.0, p.text);
        v.widgets.active.corner_radius = r;
        v.widgets.open.bg_fill = p.accent_soft;
        v.widgets.open.weak_bg_fill = p.accent_soft;
        v.widgets.open.corner_radius = r;
    }
}

#[cfg(test)]
mod key_tests {
    use super::keys_in;
    use crate::i18n::Lang;

    #[test]
    fn keys_have_their_english_names() {
        let en = |t: &str| keys_in(Lang::En, t);
        assert_eq!(en("Ctrl+Maiusc+D"), "Ctrl+Shift+D");
        assert_eq!(en("Run statement (Ctrl+Invio)"), "Run statement (Ctrl+Enter)");
        assert_eq!(en("Maiusc/Ctrl+click · Canc deletes · Cancel"), "Shift/Ctrl+click · Del deletes · Cancel");
        assert_eq!((en("Elimina"), en("Ctrl+Spazio"), en("Ctrl+]"), en("")), ("Del".into(), "Ctrl+Space".into(), "Ctrl+]".into(), String::new()));
        assert_eq!(keys_in(Lang::It, "Ctrl+Maiusc+Invio"), "Ctrl+Maiusc+Invio");
    }
}
