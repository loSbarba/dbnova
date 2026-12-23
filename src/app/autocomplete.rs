use super::*;
use crate::complete::Kind;

/// An open suggestion list: the word being replaced starts at `start`, the cursor is at `cursor`.
pub(super) struct Ac {
    pub(super) start: usize,
    pub(super) cursor: usize,
    pub(super) items: Vec<crate::complete::Suggestion>,
    pub(super) sel: usize,
}

/// Suggestions for the table filter: the filter is read as the end of a query on this table.
pub(super) fn filter_suggestions(filter: &str, cursor: usize, mongo: bool, meta: Option<&TableMeta>) -> Option<Ac> {
    let m = meta?;
    let cols: Vec<String> = m.columns.iter().map(|c| c.name.clone()).collect();
    let mut n = db::Names::default();
    n.tables = vec![m.name.clone()];
    n.columns.insert(m.name.to_lowercase(), cols.clone());
    n.mongo_fields.insert(m.name.clone(), cols);
    let pre = if mongo { format!("db.{}.find(", m.name) } else { format!("SELECT * FROM {} WHERE ", m.name) };
    let off = pre.chars().count();
    let full = format!("{pre}{filter}");
    let (start, items) = crate::complete::suggest(&full, off + cursor, mongo, &n, "", false)?;
    if start < off {
        return None;
    }
    Some(Ac { start: start - off, cursor, items, sel: 0 })
}

pub(super) enum AcKey {
    None,
    Accept,
    Close,
}

/// Arrow keys move in the list, Tab / Enter insert, Esc closes. Called before the text field so
/// it doesn't get these keys.
pub(super) fn ac_keys(ui: &Ui, ac: &mut Ac) -> AcKey {
    let n = ac.items.len().max(1);
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowDown)) {
        ac.sel = (ac.sel + 1) % n;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::ArrowUp)) {
        ac.sel = (ac.sel + n - 1) % n;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab) || i.consume_key(Modifiers::NONE, Key::Enter)) {
        return AcKey::Accept;
    }
    if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        return AcKey::Close;
    }
    AcKey::None
}

/// Suggestion rows: where the name starts (after the coloured dot), the space between name and
/// kind, the room right of the kind.
const AC_NAME_X: f32 = 22.0;

const AC_GAP: f32 = 16.0;

const AC_PAD_R: f32 = 8.0;

/// The suggestion list under the cursor; returns the clicked item.
pub(super) fn ac_popup(ui: &Ui, ac: &Ac, anchor: egui::Pos2, p: &Palette, id: egui::Id) -> Option<usize> {
    let mut clicked = None;
    // as wide as the longest name shown (plus the kind column), at most 60% of the window and
    // never past its right edge: then moved left as far as needed
    let screen = ui.ctx().content_rect();
    let measure = |t: &str, font: FontId| ui.ctx().fonts_mut(|f| f.layout_no_wrap(t.to_string(), font, p.text).size().x);
    let name_w = ac
        .items
        .iter()
        .map(|s| measure(&s.text, FontId::monospace(13.0)) + if s.detail.is_empty() { 0.0 } else { measure(&s.detail, FontId::proportional(12.0)) + 10.0 })
        .fold(0.0_f32, f32::max);
    let kind_w = ac.items.iter().map(|s| measure(s.kind.label(), FontId::proportional(11.0))).fold(0.0_f32, f32::max);
    let hint = theme::kbd(t!("Tab o Invio per inserire · ↑↓ per scegliere · Esc chiude"));
    let hint_w = measure(&hint, FontId::proportional(11.0));
    let max_w = (screen.width() * 0.6).min(screen.width() - 24.0).max(200.0);
    let row_w = (AC_NAME_X + name_w + AC_GAP + kind_w + AC_PAD_R).max(hint_w + 8.0).max(280.0).min(max_w).ceil();
    let x = anchor.x.min(screen.right() - row_w - 20.0).max(screen.left() + 4.0);
    egui::Area::new(id).order(egui::Order::Foreground).fixed_pos(egui::pos2(x, anchor.y + 4.0)).show(ui.ctx(), |ui| {
        egui::Frame::new()
            .fill(p.surface)
            .stroke(Stroke::new(1.0, p.border))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(4)
            .shadow(egui::Shadow { offset: [0, 4], blur: 14, spread: 0, color: Color32::from_black_alpha(45) })
            .show(ui, |ui| {
                ui.set_min_width(row_w);
                ui.set_max_width(row_w);
                for (i, s) in ac.items.iter().enumerate() {
                    let (rect, resp) = ui.allocate_exact_size(vec2(row_w, 24.0), Sense::click());
                    if i == ac.sel {
                        ui.painter().rect_filled(rect, CornerRadius::same(5), p.accent_soft);
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(5), p.hover);
                    }
                    let col = match s.kind {
                        Kind::Table | Kind::Collection => Color32::from_rgb(59, 130, 246),
                        Kind::Column | Kind::Field => Color32::from_rgb(20, 184, 166),
                        Kind::Method => Color32::from_rgb(168, 85, 247),
                        Kind::Operator => Color32::from_rgb(217, 119, 6),
                        Kind::Database | Kind::Schema => Color32::from_rgb(14, 116, 230),
                        _ => p.weak,
                    };
                    if s.snippet.is_some() {
                        icons::paint(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(10.0, 0.0), Vec2::splat(14.0)), Icon::Snippet, p);
                    } else {
                        ui.painter().circle_filled(rect.left_center() + vec2(10.0, 0.0), 4.0, col);
                    }
                    // the kind in its own column on the right, the name in the space left of it
                    let kind = ui.painter().layout_no_wrap(s.kind.label().to_string(), FontId::proportional(11.0), p.weak);
                    let kpos = egui::pos2(rect.right() - AC_PAD_R - kind.size().x, rect.center().y - kind.size().y / 2.0);
                    let room = (rect.width() - AC_NAME_X - AC_GAP - kind_w - AC_PAD_R).max(40.0);
                    let name = crate::fit::fit(ui.painter(), &s.text, FontId::monospace(13.0), p.text, room, 1, false);
                    let npos = egui::pos2(rect.left() + AC_NAME_X, rect.center().y - name.galley.size().y / 2.0);
                    let cut = name.cut;
                    let name_w = name.galley.size().x;
                    ui.painter().galley(npos, name.galley, p.text);
                    // a snippet: its name after the abbreviation, if there is room
                    if !s.detail.is_empty() && room - name_w > 40.0 {
                        let d = crate::fit::fit(ui.painter(), &s.detail, FontId::proportional(12.0), p.weak, room - name_w - 10.0, 1, false);
                        let dpos = egui::pos2(npos.x + name_w + 10.0, rect.center().y - d.galley.size().y / 2.0);
                        ui.painter().galley(dpos, d.galley, p.weak);
                    }
                    ui.painter().galley(kpos, kind, p.weak);
                    // a name cut with "…": the whole name next to the chosen (or pointed) item
                    if cut && (i == ac.sel || resp.hovered()) {
                        egui::Tooltip::always_open(ui.ctx().clone(), ui.layer_id(), id.with(("ac-full", i)), egui::PopupAnchor::ParentRect(rect))
                            .gap(4.0)
                            .show(|ui| {
                                ui.label(RichText::new(&s.text).monospace());
                            });
                    }
                    if resp.clicked() {
                        clicked = Some(i);
                    }
                }
                ui.add(egui::Label::new(RichText::new(hint).small().color(p.weak)).wrap());
            });
    });
    clicked
}

pub(super) fn set_cursor(ctx: &egui::Context, id: egui::Id, pos: usize) {
    if let Some(mut state) = egui::TextEdit::load_state(ctx, id) {
        let c = egui::text::CCursor::new(pos);
        state.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
        state.store(ctx, id);
    }
}
