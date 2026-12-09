//! Small icons drawn with shapes (own artwork). Database icons are in `logos.rs`.

use crate::theme::Palette;
use egui::{Color32, CornerRadius, FontId, Pos2, Rect, Response, Sense, Stroke, StrokeKind, Ui, Vec2, pos2, vec2};

#[derive(Clone, Copy, PartialEq)]
pub enum Icon {
    Folder,
    Table,
    View,
    Column,
    Index,
    Trigger,
    Sequence,
    Collection,
    Schema,
    Database,
    Info,
    Script,
    Dashboard,
    Diagram,
    Play,
    PlayAll,
    Plug,
    Unplug,
    Refresh,
    Plus,
    Save,
    Search,
    Gear,
    Moon,
    Sun,
    Close,
    Export,
    Lock,
    Chat,
    Edit,
    Copy,
    Delete,
    /// a snippet (suggestions, Finestra > Snippet)
    Snippet,
    /// a window with a panel on its right ("Pannello valore")
    SidePanel,
}

pub fn paint(painter: &egui::Painter, rect: Rect, icon: Icon, p: &Palette) {
    let c = rect.center();
    let s = rect.width().min(rect.height());
    let u = s / 16.0;
    let at = |x: f32, y: f32| pos2(rect.left() + x * u, rect.top() + y * u);
    let line = |w: f32, col: Color32| Stroke::new(w * u.max(0.8), col);
    match icon {
        Icon::Folder => {
            let col = p.folder;
            painter.rect_filled(Rect::from_min_max(at(1.0, 3.0), at(7.0, 6.0)), CornerRadius::same(1), col.gamma_multiply(0.8));
            painter.rect_filled(Rect::from_min_max(at(1.0, 4.5), at(15.0, 13.5)), CornerRadius::same(2), col);
        }
        Icon::Table => {
            let col = Color32::from_rgb(59, 130, 246);
            let r = Rect::from_min_max(at(1.5, 2.5), at(14.5, 13.5));
            painter.rect_filled(r, CornerRadius::same(2), col.gamma_multiply(0.18));
            painter.rect_filled(Rect::from_min_max(at(1.5, 2.5), at(14.5, 5.5)), CornerRadius::same(2), col);
            painter.rect_stroke(r, CornerRadius::same(2), line(1.0, col), StrokeKind::Inside);
            painter.line_segment([at(1.5, 9.5), at(14.5, 9.5)], line(0.8, col));
            painter.line_segment([at(6.0, 5.5), at(6.0, 13.5)], line(0.8, col));
        }
        Icon::View => {
            let col = Color32::from_rgb(20, 184, 166);
            let r = Rect::from_min_max(at(1.5, 2.5), at(14.5, 13.5));
            painter.rect_filled(r, CornerRadius::same(2), col.gamma_multiply(0.18));
            painter.rect_stroke(r, CornerRadius::same(2), line(1.0, col), StrokeKind::Inside);
            painter.circle_stroke(at(8.0, 8.0), 3.0 * u, line(1.2, col));
            painter.circle_filled(at(8.0, 8.0), 1.2 * u, col);
        }
        Icon::Column => {
            let col = p.weak;
            painter.rect_filled(Rect::from_center_size(c, vec2(9.0 * u, 3.0 * u)), CornerRadius::same(1), col);
            painter.rect_stroke(Rect::from_center_size(c, vec2(11.0 * u, 9.0 * u)), CornerRadius::same(2), line(1.0, col.gamma_multiply(0.6)), StrokeKind::Inside);
        }
        Icon::Index => {
            let col = Color32::from_rgb(168, 85, 247);
            for (i, w) in [10.0, 7.0, 4.0].iter().enumerate() {
                let y = 4.0 + i as f32 * 3.5;
                painter.rect_filled(Rect::from_min_size(at(2.0, y), vec2(w * u, 2.2 * u)), CornerRadius::same(1), col);
            }
        }
        Icon::Trigger => {
            let col = Color32::from_rgb(234, 179, 8);
            let pts = vec![at(9.0, 1.5), at(3.5, 9.0), at(7.5, 9.0), at(6.5, 14.5), at(12.5, 6.5), at(8.5, 6.5)];
            painter.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
        Icon::Sequence => {
            let col = Color32::from_rgb(236, 72, 153);
            painter.text(c, egui::Align2::CENTER_CENTER, "123", FontId::proportional(7.5 * u), col);
        }
        Icon::Collection => {
            let col = Color32::from_rgb(34, 160, 80);
            for i in 0..3 {
                let o = i as f32 * 2.0;
                let r = Rect::from_min_max(at(2.0 + o, 2.0 + o), at(10.0 + o, 10.0 + o));
                painter.rect_filled(r, CornerRadius::same(2), if i == 2 { col } else { col.gamma_multiply(0.35 + 0.2 * i as f32) });
            }
        }
        Icon::Schema => {
            let col = Color32::from_rgb(99, 102, 241);
            painter.rect_stroke(Rect::from_min_max(at(2.0, 2.0), at(14.0, 14.0)), CornerRadius::same(3), line(1.3, col), StrokeKind::Inside);
            painter.circle_filled(at(6.0, 6.0), 1.5 * u, col);
            painter.circle_filled(at(10.0, 10.0), 1.5 * u, col);
            painter.line_segment([at(6.0, 6.0), at(10.0, 10.0)], line(1.0, col));
        }
        Icon::Database => {
            let col = Color32::from_rgb(14, 116, 230);
            let r = Rect::from_min_max(at(3.0, 3.0), at(13.0, 13.5));
            painter.rect_filled(r, CornerRadius::same(2), col.gamma_multiply(0.25));
            for y in [3.5, 8.0, 12.5] {
                painter.add(egui::Shape::ellipse_filled(at(8.0, y), vec2(5.0 * u, 1.7 * u), col));
            }
        }
        Icon::Info => {
            painter.circle_stroke(c, 6.0 * u, line(1.2, p.weak));
            painter.text(c, egui::Align2::CENTER_CENTER, "i", FontId::proportional(9.0 * u), p.weak);
        }
        Icon::Script => {
            let col = Color32::from_rgb(234, 88, 12);
            painter.rect_filled(Rect::from_min_max(at(3.0, 1.5), at(13.0, 14.5)), CornerRadius::same(2), col.gamma_multiply(0.2));
            painter.rect_stroke(Rect::from_min_max(at(3.0, 1.5), at(13.0, 14.5)), CornerRadius::same(2), line(1.0, col), StrokeKind::Inside);
            for y in [5.0, 8.0, 11.0] {
                painter.line_segment([at(5.0, y), at(11.0, y)], line(1.0, col));
            }
        }
        Icon::Dashboard => {
            let col = Color32::from_rgb(14, 165, 233);
            for (x, h) in [(3.0, 5.0), (7.0, 9.0), (11.0, 7.0)] {
                painter.rect_filled(Rect::from_min_max(at(x, 14.0 - h), at(x + 2.6, 14.0)), CornerRadius::same(1), col);
            }
        }
        Icon::Diagram => {
            let col = Color32::from_rgb(132, 204, 22);
            painter.rect_filled(Rect::from_min_max(at(1.5, 2.0), at(7.0, 6.5)), CornerRadius::same(1), col);
            painter.rect_filled(Rect::from_min_max(at(9.0, 9.5), at(14.5, 14.0)), CornerRadius::same(1), col);
            painter.line_segment([at(4.0, 6.5), at(4.0, 11.5)], line(1.0, col));
            painter.line_segment([at(4.0, 11.5), at(9.0, 11.5)], line(1.0, col));
        }
        Icon::Play | Icon::PlayAll => {
            let col = p.ok;
            let pts = vec![at(4.0, 2.5), at(13.0, 8.0), at(4.0, 13.5)];
            painter.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
            if icon == Icon::PlayAll {
                painter.line_segment([at(14.5, 2.5), at(14.5, 13.5)], line(1.6, col));
            }
        }
        Icon::Plug | Icon::Unplug => {
            let col = if icon == Icon::Plug { p.ok } else { p.err };
            painter.rect_filled(Rect::from_min_max(at(4.0, 5.0), at(12.0, 10.0)), CornerRadius::same(2), col);
            painter.line_segment([at(6.0, 2.0), at(6.0, 5.0)], line(1.4, col));
            painter.line_segment([at(10.0, 2.0), at(10.0, 5.0)], line(1.4, col));
            painter.line_segment([at(8.0, 10.0), at(8.0, 14.5)], line(1.4, col));
            if icon == Icon::Unplug {
                painter.line_segment([at(2.0, 14.0), at(14.0, 2.0)], line(1.4, p.err));
            }
        }
        Icon::Refresh => {
            let col = p.accent;
            let n = 14;
            let pts: Vec<Pos2> = (0..=n)
                .map(|i| {
                    let a = 0.6 + i as f32 / n as f32 * 4.7;
                    c + Vec2::angled(a) * 5.2 * u
                })
                .collect();
            painter.add(egui::Shape::line(pts.clone(), line(1.4, col)));
            let tip = *pts.last().unwrap();
            painter.circle_filled(tip, 1.6 * u, col);
        }
        Icon::Plus => {
            painter.line_segment([at(8.0, 2.5), at(8.0, 13.5)], line(1.8, p.ok));
            painter.line_segment([at(2.5, 8.0), at(13.5, 8.0)], line(1.8, p.ok));
        }
        Icon::Save => {
            let col = p.accent;
            painter.rect_stroke(Rect::from_min_max(at(2.0, 2.0), at(14.0, 14.0)), CornerRadius::same(2), line(1.3, col), StrokeKind::Inside);
            painter.rect_filled(Rect::from_min_max(at(5.0, 2.0), at(11.0, 6.0)), CornerRadius::ZERO, col);
            painter.rect_filled(Rect::from_min_max(at(4.5, 9.0), at(11.5, 14.0)), CornerRadius::same(1), col.gamma_multiply(0.4));
        }
        Icon::Search => {
            painter.circle_stroke(at(7.0, 7.0), 4.3 * u, line(1.5, p.weak));
            painter.line_segment([at(10.2, 10.2), at(14.0, 14.0)], line(1.8, p.weak));
        }
        Icon::Gear => {
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                painter.line_segment([c + Vec2::angled(a) * 3.5 * u, c + Vec2::angled(a) * 6.5 * u], line(2.0, p.weak));
            }
            painter.circle_filled(c, 4.5 * u, p.weak);
            painter.circle_filled(c, 2.0 * u, p.surface);
        }
        Icon::Moon => {
            painter.circle_filled(c, 6.0 * u, p.weak);
            painter.circle_filled(c + vec2(3.0 * u, -2.5 * u), 5.0 * u, p.surface);
        }
        Icon::Sun => {
            let col = Color32::from_rgb(245, 158, 11);
            painter.circle_filled(c, 3.5 * u, col);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                painter.line_segment([c + Vec2::angled(a) * 5.0 * u, c + Vec2::angled(a) * 7.0 * u], line(1.4, col));
            }
        }
        Icon::Close => {
            painter.line_segment([at(4.0, 4.0), at(12.0, 12.0)], line(1.4, p.weak));
            painter.line_segment([at(12.0, 4.0), at(4.0, 12.0)], line(1.4, p.weak));
        }
        Icon::Export => {
            let col = p.accent;
            painter.rect_stroke(Rect::from_min_max(at(2.5, 6.0), at(13.5, 14.0)), CornerRadius::same(2), line(1.2, col), StrokeKind::Inside);
            painter.line_segment([at(8.0, 1.5), at(8.0, 10.0)], line(1.4, col));
            painter.line_segment([at(8.0, 1.5), at(5.0, 4.5)], line(1.4, col));
            painter.line_segment([at(8.0, 1.5), at(11.0, 4.5)], line(1.4, col));
        }
        Icon::Lock => {
            let col = p.weak;
            painter.rect_filled(Rect::from_min_max(at(3.5, 7.0), at(12.5, 14.0)), CornerRadius::same(2), col);
            painter.circle_stroke(at(8.0, 6.5), 3.0 * u, line(1.4, col));
        }
        Icon::SidePanel => {
            let col = p.accent;
            let r = Rect::from_min_max(at(1.5, 2.5), at(14.5, 13.5));
            painter.rect_filled(Rect::from_min_max(at(9.5, 2.5), at(14.5, 13.5)), CornerRadius { nw: 0, sw: 0, ne: 2, se: 2 }, col.gamma_multiply(0.25));
            painter.rect_stroke(r, CornerRadius::same(2), line(1.2, col), StrokeKind::Inside);
            painter.line_segment([at(9.5, 2.5), at(9.5, 13.5)], line(1.0, col));
            painter.line_segment([at(11.0, 6.0), at(13.0, 6.0)], line(0.9, col));
            painter.line_segment([at(11.0, 8.5), at(13.0, 8.5)], line(0.9, col));
        }
        Icon::Edit => {
            let col = p.accent;
            painter.line_segment([at(3.5, 12.5), at(12.0, 4.0)], line(2.6, col));
            painter.line_segment([at(12.0, 4.0), at(13.0, 3.0)], line(2.6, p.folder));
            let tip = vec![at(2.5, 13.5), at(3.0, 11.0), at(5.0, 13.0)];
            painter.add(egui::Shape::convex_polygon(tip, col, Stroke::NONE));
            painter.line_segment([at(8.0, 14.0), at(14.0, 14.0)], line(1.0, p.weak));
        }
        Icon::Copy => {
            let col = p.accent;
            painter.rect_stroke(Rect::from_min_max(at(2.0, 2.0), at(10.0, 10.0)), CornerRadius::same(2), line(1.2, col.gamma_multiply(0.6)), StrokeKind::Inside);
            painter.rect_filled(Rect::from_min_max(at(6.0, 6.0), at(14.0, 14.0)), CornerRadius::same(2), col.gamma_multiply(0.25));
            painter.rect_stroke(Rect::from_min_max(at(6.0, 6.0), at(14.0, 14.0)), CornerRadius::same(2), line(1.2, col), StrokeKind::Inside);
        }
        Icon::Delete => {
            let col = p.err;
            painter.line_segment([at(2.5, 4.0), at(13.5, 4.0)], line(1.4, col));
            painter.line_segment([at(6.0, 2.0), at(10.0, 2.0)], line(1.4, col));
            painter.rect_stroke(Rect::from_min_max(at(4.0, 4.5), at(12.0, 14.5)), CornerRadius::same(2), line(1.3, col), StrokeKind::Inside);
            for x in [6.5, 9.5] {
                painter.line_segment([at(x, 7.0), at(x, 12.0)], line(1.0, col));
            }
        }
        Icon::Snippet => {
            let col = Color32::from_rgb(16, 185, 129);
            let r = Rect::from_min_max(at(1.5, 2.5), at(14.5, 13.5));
            painter.rect_filled(r, CornerRadius::same(3), col.gamma_multiply(0.18));
            painter.rect_stroke(r, CornerRadius::same(3), line(1.0, col), StrokeKind::Inside);
            // "< >"
            painter.line_segment([at(6.5, 5.5), at(4.2, 8.0)], line(1.3, col));
            painter.line_segment([at(4.2, 8.0), at(6.5, 10.5)], line(1.3, col));
            painter.line_segment([at(9.5, 5.5), at(11.8, 8.0)], line(1.3, col));
            painter.line_segment([at(11.8, 8.0), at(9.5, 10.5)], line(1.3, col));
        }
        Icon::Chat => {
            let col = p.accent;
            painter.rect_filled(Rect::from_min_max(at(1.5, 2.5), at(14.5, 11.0)), CornerRadius::same(3), col);
            let pts = vec![at(4.0, 10.0), at(8.0, 10.0), at(4.0, 14.0)];
            painter.add(egui::Shape::convex_polygon(pts, col, Stroke::NONE));
        }
    }
}

pub fn icon(ui: &mut Ui, icon: Icon, p: &Palette, size: f32) -> Response {
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    paint(ui.painter(), rect, icon, p);
    resp
}

/// A flat toolbar button with a painted icon and optional text.
pub fn tool_button(ui: &mut Ui, ic: Icon, text: &str, tip: &str, p: &Palette, enabled: bool) -> Response {
    tool_button_on(ui, ic, text, tip, p, enabled, false)
}

/// A toolbar button that stays pressed while `on` (the look of the active tab: soft accent
/// background, accent text); a click flips `on`.
pub fn tool_toggle(ui: &mut Ui, ic: Icon, text: &str, tip: &str, p: &Palette, on: &mut bool) -> Response {
    let resp = tool_button_on(ui, ic, text, tip, p, true, *on);
    if resp.clicked() {
        *on = !*on;
    }
    resp
}

fn tool_button_on(ui: &mut Ui, ic: Icon, text: &str, tip: &str, p: &Palette, enabled: bool, on: bool) -> Response {
    let font = FontId::proportional(13.0);
    let text_w = if text.is_empty() {
        0.0
    } else {
        ui.ctx().fonts_mut(|f| f.layout_no_wrap(text.to_string(), font.clone(), p.text).size().x) + 6.0
    };
    let size = vec2(28.0 + text_w, 28.0);
    let sense = if enabled { Sense::click() } else { Sense::hover() };
    let (rect, resp) = ui.allocate_exact_size(size, sense);
    if on {
        ui.painter().rect_filled(rect, CornerRadius::same(7), p.accent_soft);
    } else if resp.hovered() && enabled {
        ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
    }
    let icon_rect = Rect::from_center_size(pos2(rect.left() + 14.0, rect.center().y), Vec2::splat(16.0));
    if enabled {
        paint(ui.painter(), icon_rect, ic, p);
    } else {
        let mut dim = *p;
        dim.ok = p.weak.gamma_multiply(0.6);
        dim.err = p.weak.gamma_multiply(0.6);
        dim.accent = p.weak.gamma_multiply(0.6);
        paint(ui.painter(), icon_rect, ic, &dim);
    }
    if !text.is_empty() {
        ui.painter().text(
            pos2(rect.left() + 26.0, rect.center().y),
            egui::Align2::LEFT_CENTER,
            text,
            font,
            if on { p.accent } else if enabled { p.text } else { p.weak },
        );
    }
    resp.on_hover_text(crate::theme::kbd(tip))
}
