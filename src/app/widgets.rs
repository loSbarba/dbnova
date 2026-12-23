use super::*;

/// "12,3 s", "2 min 05 s": time since a query started.
pub(super) fn elapsed_label(secs: f64) -> String {
    if secs < 60.0 {
        let s = format!("{secs:.1} s");
        if crate::i18n::lang() == crate::i18n::Lang::En { s } else { s.replace('.', ",") }
    } else {
        let s = secs as u64;
        format!("{} min {:02} s", s / 60, s % 60)
    }
}

#[cfg(test)]
mod tests {
    use super::elapsed_label;
    use crate::i18n::{Lang, with_lang};

    #[test]
    fn seconds_use_the_decimal_sign_of_the_language() {
        assert_eq!([Lang::It, Lang::En].map(|l| with_lang(l, || elapsed_label(12.34))), ["12,3 s", "12.3 s"]);
        assert_eq!([Lang::It, Lang::En].map(|l| with_lang(l, || elapsed_label(125.0))), ["2 min 05 s", "2 min 05 s"]);
    }
}

/// The part of a tall modal window above its buttons: it scrolls when the app window is too
/// short for it, so the window stays inside and the buttons (`footer` points) stay visible.
pub(super) fn modal_body<R>(ui: &mut Ui, footer: f32, add: impl FnOnce(&mut Ui) -> R) -> R {
    let max = (theme::window_room(ui.ctx()).y - footer).max(120.0);
    egui::ScrollArea::vertical().id_salt("modal-body").max_height(max).auto_shrink([false, true]).show(ui, add).inner
}

/// Shown when a screenshot or demo run would change a file of the data folder.
pub(super) const LOOK_ONLY_FILES: &str = tn!("Avviato con --demo o --screenshot: i file della cartella dei dati non vengono modificati");

/// The colour of a connection (its environment's, or the one chosen), if any.
pub(super) fn env_color(c: &ConnectionConfig) -> Option<Color32> {
    c.env_rgb().map(|[r, g, b]| Color32::from_rgb(r, g, b))
}

/// The environment's label text and colour (PROD, STAGING, TEST or the person's own), if any.
pub(super) fn env_badge(c: &ConnectionConfig) -> Option<(Color32, String)> {
    c.env_badge().map(|(t, [r, g, b])| (Color32::from_rgb(r, g, b), t))
}

/// Dark or white text, whichever has the higher contrast on `bg` (WCAG relative luminance).
pub(crate) fn text_on(bg: Color32) -> Color32 {
    let lin = |v: u8| {
        let c = v as f32 / 255.0;
        if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
    };
    let lum = |r: u8, g: u8, b: u8| 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
    let l = lum(bg.r(), bg.g(), bg.b());
    let with_white = 1.05 / (l + 0.05);
    let with_dark = (l + 0.05) / (lum(20, 20, 24) + 0.05);
    if with_dark > with_white { Color32::from_rgb(20, 20, 24) } else { Color32::WHITE }
}

/// Distance from the top of a galley to the baseline of its first line (where the letters sit).
pub(crate) fn baseline(g: &egui::Galley) -> f32 {
    g.rows
        .first()
        .map(|r| r.pos.y + r.row.glyphs.first().map(|gl| gl.pos.y).unwrap_or(r.row.size.y * 0.8))
        .unwrap_or(g.size().y * 0.8)
}

/// Where to draw `g` so that its letters (not its box) sit in the middle of `rect`. A galley's
/// box also holds the room above the capitals and below the baseline, which isn't the same, so
/// centring the box leaves the letters low: here the middle of the capitals (or of the small
/// letters, for a text without capitals or digits) goes on the middle of `rect`.
pub(crate) fn letters_centered(painter: &egui::Painter, rect: egui::Rect, g: &egui::Galley) -> egui::Pos2 {
    let font = g.job.sections.first().map(|s| s.format.font_id.clone()).unwrap_or_default();
    let tall = g.job.text.chars().any(|c| c.is_uppercase() || c.is_ascii_digit());
    let probe = painter.layout_no_wrap(if tall { "H" } else { "x" }.into(), font, Color32::WHITE);
    let mid = if probe.mesh_bounds.is_positive() { probe.mesh_bounds.center().y } else { probe.size().y / 2.0 };
    egui::pos2(rect.center().x - g.size().x / 2.0, rect.center().y - mid)
}

/// A coloured label with the environment's name ("PRODUZIONE"), or the colour alone.
pub(super) fn env_pill(ui: &mut Ui, col: Color32, label: &str) {
    let text = label.to_uppercase();
    let g = (!text.is_empty()).then(|| ui.painter().layout_no_wrap(text, semibold(11.0), Color32::WHITE));
    let w = g.as_ref().map(|g| g.size().x + 14.0).unwrap_or(10.0);
    let (rect, _) = ui.allocate_exact_size(vec2(w, 16.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::same(4), col);
    if let Some(g) = g {
        let pos = letters_centered(ui.painter(), rect, &g);
        ui.painter().galley_with_override_text_color(pos, g, text_on(col));
    }
}

/// The text of an environment label (PROD, STAGING…), laid out once to know its width.
pub(crate) fn pill_galley(ui: &Ui, label: &str) -> Arc<egui::Galley> {
    ui.painter().layout_no_wrap(label.to_uppercase(), semibold(10.0), Color32::WHITE)
}

/// A rounded label in the environment's colour, its text dark or light for contrast.
pub(crate) fn paint_pill(painter: &egui::Painter, rect: egui::Rect, col: Color32, text: Arc<egui::Galley>) {
    painter.rect_filled(rect, CornerRadius::same(8), col);
    let pos = letters_centered(painter, rect, &text);
    painter.galley_with_override_text_color(pos, text, text_on(col));
}

/// A label in its own space of a layout (status bar, lists).
pub(super) fn badge(ui: &mut Ui, col: Color32, label: &str) -> egui::Response {
    let g = pill_galley(ui, label);
    let (rect, resp) = ui.allocate_exact_size(vec2(g.size().x + 12.0, 16.0), Sense::hover());
    paint_pill(ui.painter(), rect, col, g);
    resp
}

/// The dot of a connection's state: green connected, red failed or lost, none otherwise.
pub(super) fn state_dot(p: &Palette, st: ConnState) -> Option<Color32> {
    match st {
        ConnState::Connected => Some(p.ok),
        ConnState::Failed | ConnState::Lost => Some(p.err),
        ConnState::Connecting | ConnState::Disconnected => None,
    }
}

/// test aid: error details shown open (the "error" demo)
pub(super) static DETAILS_OPEN: AtomicBool = AtomicBool::new(false);

/// An error: the plain message, and the driver's own text under "Dettagli" (selectable, with
/// Copia). Texts without details are shown as they are, in monospace (SQL errors).
pub(crate) fn error_body(ui: &mut Ui, p: &Palette, text: &str, id: impl std::hash::Hash + std::fmt::Debug) {
    let (msg, details) = db::split_details(text);
    match details {
        Some(_) => ui.add(egui::Label::new(RichText::new(msg).color(p.text)).wrap().selectable(true)),
        None => ui.add(egui::Label::new(RichText::new(msg).monospace().color(p.text)).wrap().selectable(true)),
    };
    if let Some(d) = details {
        egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak))
            .id_salt(id)
            .default_open(DETAILS_OPEN.load(Ordering::Relaxed))
            .show(ui, |ui| {
                ui.add(egui::Label::new(RichText::new(d).monospace().size(11.5).color(p.weak)).wrap().selectable(true));
                if ui.small_button(t!("Copia")).on_hover_text(t!("Copia il testo tecnico dell'errore")).clicked() {
                    ui.ctx().copy_text(d.to_string());
                }
            });
    }
}

/// "Annulla" next to Esegui while a query runs (greyed once asked).
pub(super) fn cancel_button(ui: &mut Ui, asked: bool) -> egui::Response {
    let red = Color32::from_rgb(200, 30, 30);
    let b = egui::Button::new(RichText::new(if asked { t!("Annullamento…").to_string() } else { format!("■  {}", t!("Annulla")) }).color(Color32::WHITE)).fill(red);
    ui.add_enabled(!asked, b).on_hover_text(t!("Ferma la query sul server (Esc nell'editor)"))
}

pub(super) fn sep(ui: &mut Ui, p: &Palette) {
    ui.add_space(4.0);
    let (rect, _) = ui.allocate_exact_size(vec2(1.0, 20.0), Sense::hover());
    ui.painter().rect_filled(rect, CornerRadius::ZERO, p.border);
    ui.add_space(4.0);
}

pub(super) fn card<R>(ui: &mut Ui, p: &Palette, add: impl FnOnce(&mut Ui) -> R) -> R {
    egui::Frame::new()
        .fill(p.surface)
        .stroke(Stroke::new(1.0, p.border))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(4))
        .show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            add(ui)
        })
        .inner
}

/// Panel title row with tabs; returns the clicked tab index.
pub(super) fn panel_header(ui: &mut Ui, p: &Palette, tabs: &[&str], active: usize, right: impl FnOnce(&mut Ui)) -> Option<usize> {
    let mut clicked = None;
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        for (i, t) in tabs.iter().enumerate() {
            let is_active = i == active;
            let font = if is_active { semibold(13.5) } else { FontId::proportional(13.5) };
            let w = ui.ctx().fonts_mut(|f| f.layout_no_wrap(t.to_string(), font.clone(), p.text).size().x) + 20.0;
            let (rect, resp) = ui.allocate_exact_size(vec2(w, 30.0), Sense::click());
            if is_active {
                ui.painter().line_segment([rect.left_bottom() + vec2(6.0, -2.0), rect.right_bottom() + vec2(-6.0, -2.0)], Stroke::new(2.0, p.accent));
            } else if resp.hovered() {
                ui.painter().rect_filled(rect.shrink(2.0), CornerRadius::same(6), p.hover);
            }
            ui.painter().text(rect.center() - vec2(0.0, 1.0), egui::Align2::CENTER_CENTER, *t, font, if is_active { p.text } else { p.weak });
            if resp.clicked() {
                clicked = Some(i);
            }
        }
        ui.with_layout(Layout::right_to_left(Align::Center), right);
    });
    ui.add(egui::Separator::default().spacing(2.0));
    clicked
}

pub(super) fn make_uuid() -> String {
    use std::time::{SystemTime, UNIX_EPOCH};
    let n = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let mut x = n ^ 0x9E37_79B9_7F4A_7C15_F39C_C060_5CED_C834u128;
    x = x.wrapping_mul(0x2545_F491_4F6C_DD1D_0000_0000_0000_0001);
    let mut b = x.to_le_bytes();
    b[6] = (b[6] & 0x0F) | 0x40;
    b[8] = (b[8] & 0x3F) | 0x80;
    format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7], b[8], b[9], b[10], b[11], b[12], b[13], b[14], b[15]
    )
}
