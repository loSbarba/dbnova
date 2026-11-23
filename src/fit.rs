//! Text that has to stay inside a given width: laid out on up to `rows` lines, cut with "…" when
//! it still doesn't fit. Callers show the whole text in a tooltip when `cut` is true.

use egui::text::{LayoutJob, TextFormat, TextWrapping};
use egui::{Align, Color32, FontId, Galley, Painter};
use std::sync::Arc;

pub struct Fitted {
    pub galley: Arc<Galley>,
    /// the text didn't fit and ends with "…"
    pub cut: bool,
}

/// `text` within `max_width`, on at most `rows` lines; `center` centres every line (the galley
/// is then drawn with its x at the centre of the space).
pub fn fit(painter: &Painter, text: &str, font: FontId, color: Color32, max_width: f32, rows: usize, center: bool) -> Fitted {
    let mut job = LayoutJob::single_section(text.to_string(), TextFormat::simple(font, color));
    job.wrap = TextWrapping { max_width: max_width.max(1.0), max_rows: rows.max(1), break_anywhere: false, overflow_character: Some('…') };
    if center {
        job.halign = Align::Center;
    }
    let galley = painter.ctx().fonts_mut(|f| f.layout_job(job));
    let cut = galley.elided;
    Fitted { galley, cut }
}
