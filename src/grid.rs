use crate::db::ResultSet;
use crate::theme::Palette;
use egui::{Color32, CornerRadius, FontId, Key, RichText, Sense, Stroke, StrokeKind, Ui};
use egui_extras::{Column, TableBuilder};
use std::collections::{BTreeSet, HashMap};

#[derive(Default)]
pub struct GridState {
    pub selected: Option<(usize, usize)>,
    /// MongoDB results: table, list of documents or JSON.
    pub view: crate::docview::DocView,
    pub docs: crate::docview::DocState,
    pub search: String,
    /// Cell being edited in place, and its text.
    pub editing: Option<(usize, usize)>,
    pub edit_buf: String,
    pub edit_started: bool,
    pub scroll_to: Option<usize>,
    /// Selected rows (click, Ctrl+click, Shift+click, Ctrl+A) and where a Shift range starts.
    pub rows: BTreeSet<usize>,
    pub anchor: Option<usize>,
}

impl GridState {
    /// Click on a row: plain = only this row, Ctrl/⌘ = add or remove, Shift = range from the anchor.
    pub fn click_row(&mut self, r: usize, c: usize, m: egui::Modifiers) {
        if m.command {
            if !self.rows.remove(&r) {
                self.rows.insert(r);
            }
            self.anchor = Some(r);
        } else if m.shift {
            let a = self.anchor.unwrap_or(r);
            self.rows = (a.min(r)..=a.max(r)).collect();
        } else {
            self.rows = [r].into_iter().collect();
            self.anchor = Some(r);
        }
        self.selected = Some((r, c));
    }

    /// The rows an action applies to: the selected ones, or the row of the selected cell.
    pub fn target_rows(&self) -> Vec<usize> {
        if !self.rows.is_empty() {
            self.rows.iter().copied().collect()
        } else {
            self.selected.map(|s| vec![s.0]).unwrap_or_default()
        }
    }
}

/// Changes made in the grid that aren't saved to the database yet.
#[derive(Default, Clone, PartialEq)]
pub struct Edits {
    pub cells: HashMap<(usize, usize), Option<String>>,
    pub new_rows: Vec<Vec<Option<String>>>,
    pub deleted: BTreeSet<usize>,
}

impl Edits {
    pub fn is_empty(&self) -> bool {
        self.cells.is_empty() && self.new_rows.is_empty() && self.deleted.is_empty()
    }
    pub fn count(&self) -> usize {
        let rows: BTreeSet<usize> = self.cells.keys().map(|k| k.0).collect();
        rows.len() + self.new_rows.len() + self.deleted.len()
    }
    pub fn clear(&mut self) {
        *self = Edits::default();
    }
    /// The value shown for a cell: edited, new or as read.
    pub fn value(&self, rs: &ResultSet, r: usize, c: usize) -> Option<String> {
        let n = rs.rows.len();
        if r < n {
            match self.cells.get(&(r, c)) {
                Some(v) => v.clone(),
                None => rs.rows[r].get(c).cloned().flatten(),
            }
        } else {
            self.new_rows.get(r - n).and_then(|row| row.get(c).cloned()).flatten()
        }
    }
    pub fn set(&mut self, rs: &ResultSet, r: usize, c: usize, v: Option<String>) {
        let n = rs.rows.len();
        if r < n {
            if rs.rows[r].get(c).cloned().flatten() == v {
                self.cells.remove(&(r, c));
            } else {
                self.cells.insert((r, c), v);
            }
        } else if let Some(row) = self.new_rows.get_mut(r - n) {
            if c < row.len() {
                row[c] = v;
            }
        }
    }
    pub fn add_row(&mut self, rs: &ResultSet) -> usize {
        self.new_rows.push(vec![None; rs.columns.len()]);
        rs.rows.len() + self.new_rows.len() - 1
    }
    pub fn duplicate_row(&mut self, rs: &ResultSet, r: usize, skip_cols: &[usize]) -> usize {
        let row: Vec<Option<String>> =
            (0..rs.columns.len()).map(|c| if skip_cols.contains(&c) { None } else { self.value(rs, r, c) }).collect();
        self.new_rows.push(row);
        rs.rows.len() + self.new_rows.len() - 1
    }
    /// Deleting a new row drops it; deleting a loaded row marks it (again: unmarks it).
    /// Delete key on several rows: marks them all, or unmarks them if all were marked already.
    /// New (unsaved) rows among them are simply dropped.
    pub fn delete_rows(&mut self, rs: &ResultSet, rows: &[usize]) {
        let n = rs.rows.len();
        let loaded: Vec<usize> = rows.iter().copied().filter(|&r| r < n).collect();
        let all_marked = !loaded.is_empty() && loaded.iter().all(|r| self.deleted.contains(r));
        for &r in &loaded {
            if all_marked {
                self.deleted.remove(&r);
            } else {
                self.deleted.insert(r);
            }
        }
        let mut new: Vec<usize> = rows.iter().copied().filter(|&r| r >= n && r - n < self.new_rows.len()).map(|r| r - n).collect();
        new.sort_unstable_by(|a, b| b.cmp(a));
        for i in new {
            self.new_rows.remove(i);
        }
    }

    pub fn toggle_delete(&mut self, rs: &ResultSet, r: usize) {
        let n = rs.rows.len();
        if r >= n {
            if r - n < self.new_rows.len() {
                self.new_rows.remove(r - n);
            }
        } else if !self.deleted.remove(&r) {
            self.deleted.insert(r);
        }
    }
    pub fn revert_cell(&mut self, rs: &ResultSet, r: usize, c: usize) {
        if r < rs.rows.len() {
            self.cells.remove(&(r, c));
        }
    }
}

pub fn to_csv(rs: &ResultSet) -> String {
    let esc = |s: &str| {
        if s.contains([',', '"', '\n', ';']) { format!("\"{}\"", s.replace('"', "\"\"")) } else { s.to_string() }
    };
    let mut out = rs.columns.iter().map(|c| esc(c)).collect::<Vec<_>>().join(",");
    out.push('\n');
    for r in &rs.rows {
        out.push_str(&r.iter().map(|v| v.as_deref().map(esc).unwrap_or_default()).collect::<Vec<_>>().join(","));
        out.push('\n');
    }
    out
}

fn col_width(rs: &ResultSet, c: usize) -> f32 {
    let mut chars = rs.columns[c].chars().count() + 2;
    for r in rs.rows.iter().take(50) {
        if let Some(Some(v)) = r.get(c) {
            chars = chars.max(v.chars().count().min(60));
        }
    }
    (chars as f32 * 7.6 + 24.0).clamp(70.0, 420.0)
}

pub struct GridOut {
    /// (column, value) to show in the value window.
    pub open_value: Option<(String, String)>,
    /// (column, value) of a foreign-key cell whose arrow was clicked: open the linked record.
    pub follow: Option<(usize, String)>,
}

/// A column holding a foreign key: (column index, "table.column" it points to).
pub type Link = (usize, String);

/// Draws a result set. With `edits`, cells can be changed in place (double-click, F2 or Enter).
/// Foreign-key cells (`links`) are shown as links with an arrow that opens the linked record.
#[allow(clippy::too_many_arguments)]
pub fn show(ui: &mut Ui, p: &Palette, rs: &ResultSet, st: &mut GridState, id: egui::Id, mut edits: Option<&mut Edits>, pk_cols: &[usize], links: &[Link]) -> GridOut {
    let mut out = GridOut { open_value: None, follow: None };
    if rs.columns.is_empty() {
        egui::Frame::new().inner_margin(16).show(ui, |ui| {
            if let Some(m) = &rs.message {
                ui.label(RichText::new(m).color(p.text));
            } else {
                ui.label(RichText::new(t!("Nessun risultato")).color(p.weak));
            }
        });
        return out;
    }
    if st.view != crate::docview::DocView::Table && rs.documents.is_some() && edits.is_none() {
        // documents from a shell command: read-only list / JSON
        let raw = rs.documents.clone().unwrap_or_default();
        let o = crate::docview::Opts { writable: false, busy: false, rows: None };
        crate::docview::show(ui, p, &raw, st.view, &st.search, &mut st.docs, id, &o);
        return out;
    }

    let editable = edits.is_some();
    let n_orig = rs.rows.len();
    let total = n_orig + edits.as_ref().map(|e| e.new_rows.len()).unwrap_or(0);
    let value_of = |edits: &Option<&mut Edits>, r: usize, c: usize| -> Option<String> {
        match edits {
            Some(e) => e.value(rs, r, c),
            None => rs.rows[r].get(c).cloned().flatten(),
        }
    };

    // keyboard on the selected cell (only when no text field has focus)
    let no_focus = ui.ctx().memory(|m| m.focused().is_none());
    if editable && st.editing.is_none() && no_focus {
        if let Some((r, c)) = st.selected {
            let start = ui.input(|i| i.key_pressed(Key::F2) || i.key_pressed(Key::Enter));
            if start && r < total {
                st.editing = Some((r, c));
                st.edit_buf = value_of(&edits, r, c).unwrap_or_default();
                st.edit_started = false;
            }
        }
    }
    if st.editing.is_none() && no_focus && ui.ui_contains_pointer() | st.selected.is_some() {
        // Ctrl+A: every row · Delete/Backspace: mark the selected rows for deletion · Ctrl+C: copy them
        if ui.input_mut(|i| i.consume_key(egui::Modifiers::COMMAND, Key::A)) {
            st.rows = (0..total).collect();
            if st.selected.is_none() && total > 0 {
                st.selected = Some((0, 0));
            }
        }
        if editable && ui.input(|i| i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace)) {
            let rows = st.target_rows();
            if let Some(e) = edits.as_deref_mut() {
                e.delete_rows(rs, &rows);
            }
            let n_now = n_orig + edits.as_ref().map(|e| e.new_rows.len()).unwrap_or(0);
            st.rows.retain(|r| *r < n_now);
        }
        let copy = ui.input(|i| i.events.iter().any(|e| matches!(e, egui::Event::Copy)));
        if copy && st.selected.is_some() {
            let rows = st.target_rows();
            let text = if rows.len() > 1 || !st.rows.is_empty() {
                let mut t = rs.columns.join("\t");
                for r in rows {
                    t.push('\n');
                    t.push_str(&(0..rs.columns.len()).map(|c| value_of(&edits, r, c).unwrap_or_default()).collect::<Vec<_>>().join("\t"));
                }
                t
            } else {
                let (r, c) = st.selected.unwrap();
                value_of(&edits, r, c).unwrap_or_default()
            };
            ui.ctx().copy_text(text);
        }
    }
    let total = n_orig + edits.as_ref().map(|e| e.new_rows.len()).unwrap_or(0);
    if st.editing.is_none() && no_focus {
        if let Some((r, c)) = st.selected {
            let (up, down, left, right) = ui.input(|i| {
                (i.key_pressed(Key::ArrowUp), i.key_pressed(Key::ArrowDown), i.key_pressed(Key::ArrowLeft), i.key_pressed(Key::ArrowRight))
            });
            let shift = ui.input(|i| i.modifiers.shift);
            let r = r.min(total.saturating_sub(1));
            let mut nr = r;
            let mut nc = c;
            if up && r > 0 {
                nr -= 1;
            }
            if down && r + 1 < total {
                nr += 1;
            }
            if left && c > 0 {
                nc -= 1;
            }
            if right && c + 1 < rs.columns.len() {
                nc += 1;
            }
            if (nr, nc) != (r, c) {
                if nr != r {
                    let m = egui::Modifiers { shift, ..Default::default() };
                    st.click_row(nr, nc, m);
                }
                st.selected = Some((nr, nc));
                st.scroll_to = Some(nr);
            }
        }
    }

    let needle = st.search.to_lowercase();
    let visible: Vec<usize> = (0..total)
        .filter(|&i| {
            needle.is_empty() || i >= n_orig || (0..rs.columns.len()).any(|c| value_of(&edits, i, c).unwrap_or_default().to_lowercase().contains(&needle))
        })
        .collect();

    // the table sits in a horizontal scroll area: wide tables scroll sideways instead of squeezing
    egui::ScrollArea::horizontal().id_salt(id.with("hscroll")).auto_shrink(false).show(ui, |ui| {
    let mut table = TableBuilder::new(ui)
        .id_salt(id)
        .striped(true)
        .resizable(true)
        .auto_shrink(false)
        .max_scroll_height(f32::INFINITY)
        .cell_layout(egui::Layout::left_to_right(egui::Align::Center))
        .column(Column::exact(50.0));
    if let Some(r) = st.scroll_to.take() {
        if let Some(pos) = visible.iter().position(|&x| x == r) {
            table = table.scroll_to_row(pos, None);
        }
    }
    for c in 0..rs.columns.len() {
        table = table.column(Column::initial(col_width(rs, c)).at_least(48.0).clip(true).resizable(true));
    }
    let changed_bg = if p.dark { Color32::from_rgb(92, 74, 20) } else { Color32::from_rgb(255, 243, 199) };
    let new_bg = if p.dark { Color32::from_rgb(20, 70, 40) } else { Color32::from_rgb(220, 252, 231) };
    let del_bg = if p.dark { Color32::from_rgb(90, 30, 30) } else { Color32::from_rgb(254, 226, 226) };
    table
        .header(28.0, |mut header| {
            header.col(|ui| {
                ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, p.surface2);
                ui.label(RichText::new("#").color(p.weak));
            });
            for (ci, name) in rs.columns.iter().enumerate() {
                header.col(|ui| {
                    ui.painter().rect_filled(ui.max_rect(), CornerRadius::ZERO, p.surface2);
                    if pk_cols.contains(&ci) {
                        ui.label(RichText::new("🔑").size(11.0).color(p.folder)).on_hover_text(t!("Chiave primaria"));
                    }
                    ui.label(RichText::new(name).font(crate::theme::semibold(13.0)).color(p.text));
                });
            }
        })
        .body(|body| {
            body.rows(24.0, visible.len(), |mut row| {
                let ri = visible[row.index()];
                let is_new = ri >= n_orig;
                let is_deleted = edits.as_ref().map(|e| e.deleted.contains(&ri)).unwrap_or(false);
                let row_selected = st.rows.contains(&ri);
                row.col(|ui| {
                    let rect = ui.max_rect();
                    let num = ui.interact(rect, id.with(("rownum", ri)), Sense::click());
                    if num.clicked() {
                        let m = ui.input(|i| i.modifiers);
                        st.click_row(ri, st.selected.map(|s| s.1).unwrap_or(0), m);
                    }
                    if row_selected {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, p.accent);
                        ui.label(RichText::new((ri + 1).to_string()).color(Color32::WHITE).font(FontId::proportional(11.5)));
                        return;
                    }
                    if is_new {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, new_bg);
                        ui.label(RichText::new("+").color(p.ok).font(crate::theme::semibold(13.0)));
                    } else if is_deleted {
                        ui.painter().rect_filled(rect, CornerRadius::ZERO, del_bg);
                        ui.label(RichText::new("✖").color(p.err).size(11.0));
                    } else {
                        let sel_row = st.selected.map(|s| s.0) == Some(ri);
                        if sel_row {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.accent_soft);
                        }
                        ui.label(RichText::new((ri + 1).to_string()).color(if sel_row { p.accent } else { p.weak }).font(FontId::proportional(11.5)));
                    }
                });
                for ci in 0..rs.columns.len() {
                    let v = value_of(&edits, ri, ci);
                    let changed = !is_new && edits.as_ref().map(|e| e.cells.contains_key(&(ri, ci))).unwrap_or(false);
                    row.col(|ui| {
                        let rect = ui.max_rect();
                        if st.editing == Some((ri, ci)) {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.surface);
                            let te = egui::TextEdit::singleline(&mut st.edit_buf)
                                .desired_width(rect.width() - 6.0)
                                .margin(egui::Margin::symmetric(4, 2));
                            let resp = ui.add(te);
                            if !st.edit_started {
                                resp.request_focus();
                                st.edit_started = true;
                            }
                            let cancel = ui.input(|i| i.key_pressed(Key::Escape));
                            if cancel {
                                st.editing = None;
                            } else if resp.lost_focus() {
                                if let Some(e) = edits.as_deref_mut() {
                                    e.set(rs, ri, ci, Some(st.edit_buf.clone()));
                                }
                                st.editing = None;
                                // Enter moves to the cell below, like a spreadsheet
                                if ui.input(|i| i.key_pressed(Key::Enter)) && ri + 1 < total {
                                    st.selected = Some((ri + 1, ci));
                                }
                            }
                            return;
                        }
                        let cell = ui.interact(rect, id.with((ri, ci)), Sense::click());
                        let selected = st.selected == Some((ri, ci));
                        if is_deleted {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, del_bg);
                        } else if is_new {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, new_bg);
                        } else if changed {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, changed_bg);
                        } else if row_selected {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.accent_soft);
                        }
                        if selected {
                            if !(is_new || changed || is_deleted) {
                                ui.painter().rect_filled(rect, CornerRadius::ZERO, p.accent_soft);
                            }
                            ui.painter().rect_stroke(rect.shrink(0.5), CornerRadius::ZERO, Stroke::new(1.5, p.accent), StrokeKind::Inside);
                        } else if cell.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.hover.gamma_multiply(0.7));
                        }
                        match &v {
                            None => {
                                // not selectable: clicks and double-clicks on the text reach the cell
                                ui.add(egui::Label::new(RichText::new("[NULL]").italics().color(p.weak)).selectable(false).sense(Sense::hover()));
                            }
                            Some(s) => {
                                let one_line: String = s.lines().next().unwrap_or("").chars().take(300).collect();
                                let link = links.iter().find(|l| l.0 == ci);
                                let numeric = !s.is_empty() && s.parse::<f64>().is_ok();
                                let color = if link.is_some() {
                                    p.accent
                                } else if numeric {
                                    if p.dark { Color32::from_rgb(147, 197, 253) } else { Color32::from_rgb(29, 78, 216) }
                                } else {
                                    p.text
                                };
                                let mut t = RichText::new(one_line).color(color);
                                if link.is_some() {
                                    t = t.underline();
                                }
                                if is_deleted {
                                    t = t.strikethrough();
                                }
                                // not selectable: clicks and double-clicks on the text reach the cell
                                ui.add(egui::Label::new(t).selectable(false).sense(Sense::hover()));
                                // the arrow that follows the link, always visible so it's clear it can be clicked
                                if let (Some((_, target)), false) = (link, is_new) {
                                    let arrow = egui::Rect::from_center_size(rect.right_center() - egui::vec2(12.0, 0.0), egui::vec2(18.0, 18.0));
                                    let a = ui.interact(arrow, id.with((ri, ci, "fk")), Sense::click());
                                    let fill = if a.hovered() { p.accent } else { p.accent_soft };
                                    ui.painter().rect_filled(arrow, CornerRadius::same(5), fill);
                                    ui.painter().text(arrow.center(), egui::Align2::CENTER_CENTER, "→", FontId::proportional(12.0), if a.hovered() { Color32::WHITE } else { p.accent });
                                    let a = a.on_hover_cursor(egui::CursorIcon::PointingHand).on_hover_text(tf!("Apri {dove} = {valore}", dove = target, valore = s));
                                    if a.clicked() {
                                        out.follow = Some((ci, s.clone()));
                                    }
                                }
                            }
                        }
                        if cell.clicked() && ui.input(|i| i.modifiers.command) && links.iter().any(|l| l.0 == ci) && v.is_some() && !is_new {
                            // Ctrl+click on a link also follows it
                            out.follow = Some((ci, v.clone().unwrap_or_default()));
                        } else if cell.clicked() {
                            let m = ui.input(|i| i.modifiers);
                            st.click_row(ri, ci, m);
                        }
                        if cell.double_clicked() {
                            st.selected = Some((ri, ci));
                            if editable && !is_deleted {
                                st.editing = Some((ri, ci));
                                st.edit_buf = v.clone().unwrap_or_default();
                                st.edit_started = false;
                            } else {
                                out.open_value = Some((rs.columns[ci].clone(), v.clone().unwrap_or_else(|| "[NULL]".into())));
                            }
                        }
                        cell.context_menu(|ui| {
                            st.selected = Some((ri, ci));
                            if let Some(e) = edits.as_deref_mut() {
                                if ui.button(t!("Modifica cella")).clicked() {
                                    st.editing = Some((ri, ci));
                                    st.edit_buf = v.clone().unwrap_or_default();
                                    st.edit_started = false;
                                    ui.close();
                                }
                                if ui.button(t!("Imposta a NULL")).clicked() {
                                    e.set(rs, ri, ci, None);
                                    ui.close();
                                }
                                if changed && ui.button(t!("Annulla modifica della cella")).clicked() {
                                    e.revert_cell(rs, ri, ci);
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button(t!("Aggiungi riga")).clicked() {
                                    let r = e.add_row(rs);
                                    st.selected = Some((r, 0));
                                    st.scroll_to = Some(r);
                                    ui.close();
                                }
                                if ui.button(t!("Duplica riga")).clicked() {
                                    let r = e.duplicate_row(rs, ri, pk_cols);
                                    st.selected = Some((r, ci));
                                    st.scroll_to = Some(r);
                                    ui.close();
                                }
                                let many = st.rows.len() > 1 && st.rows.contains(&ri);
                                let label = match (is_deleted, many) {
                                    (true, _) => t!("Ripristina riga").to_string(),
                                    (false, true) => tf!("Elimina {n} righe selezionate", n = st.rows.len()),
                                    (false, false) => t!("Elimina riga").to_string(),
                                };
                                if ui.button(label).clicked() {
                                    if many {
                                        let rows: Vec<usize> = st.rows.iter().copied().collect();
                                        e.delete_rows(rs, &rows);
                                    } else {
                                        e.toggle_delete(rs, ri);
                                    }
                                    ui.close();
                                }
                                ui.separator();
                            }
                            if let (Some((_, target)), Some(val)) = (links.iter().find(|l| l.0 == ci), &v) {
                                if ui.button(tf!("Vai al record collegato ({dove})", dove = target)).clicked() {
                                    out.follow = Some((ci, val.clone()));
                                    ui.close();
                                }
                                ui.separator();
                            }
                            if ui.button(t!("Copia valore")).clicked() {
                                ui.ctx().copy_text(v.clone().unwrap_or_default());
                                ui.close();
                            }
                            if ui.button(t!("Mostra valore…")).clicked() {
                                out.open_value = Some((rs.columns[ci].clone(), v.clone().unwrap_or_else(|| "[NULL]".into())));
                                ui.close();
                            }
                        });
                    });
                }
            });
        });
    });
    out
}
