use super::*;
use crate::snippets::{self as sn, Snippet};

/// A snippet's abbreviation (monospace) and its name on one line, both on the same baseline
/// (two labels side by side are centred on their boxes, and the fonts' boxes differ). The name
/// is cut with "…" when it doesn't fit, and shows whole on hover.
fn abbrev_and_name(ui: &mut Ui, p: &Palette, abbrev: &str, name: &str) {
    let mono = ui.painter().layout_no_wrap(abbrev.to_string(), FontId::monospace(13.5), p.text);
    let gap = 8.0;
    let room = (ui.available_width() - mono.size().x - gap).max(20.0);
    let fitted = crate::fit::fit(ui.painter(), name, FontId::proportional(13.5), p.text, room, 1, false);
    let (ba, bn) = (baseline(&mono), baseline(&fitted.galley));
    let base = ba.max(bn);
    let h = (base - ba + mono.size().y).max(base - bn + fitted.galley.size().y);
    let (rect, resp) = ui.allocate_exact_size(vec2(mono.size().x + gap + fitted.galley.size().x, h), Sense::hover());
    let name_x = mono.size().x + gap;
    ui.painter().galley(rect.min + vec2(0.0, base - ba), mono, p.text);
    ui.painter().galley(rect.min + vec2(name_x, base - bn), fitted.galley, p.text);
    if fitted.cut {
        resp.on_hover_text(name);
    }
}

/// Replaces the editor's text with `new` (selection / cursor at `range`) keeping Ctrl+Z: one undo
/// point for the text before, one for the text after.
pub(super) fn set_text_undoable(ctx: &egui::Context, tab: &mut Tab, new: String, range: egui::text::CCursorRange) {
    let id = egui::Id::new(("sqltext", tab.id));
    let len = tab.text.chars().count();
    let mut st = egui::TextEdit::load_state(ctx, id).unwrap_or_default();
    let before = st.cursor.char_range().unwrap_or(egui::text::CCursorRange::one(egui::text::CCursor::new(tab.cursor.min(len))));
    let mut u = st.undoer();
    u.add_undo(&(before, tab.text.clone()));
    u.add_undo(&(range, new.clone()));
    st.set_undoer(u);
    st.cursor.set_char_range(Some(range));
    st.store(ctx, id);
    tab.text = new;
    tab.cursor = range.primary.index.0;
    tab.selection = Some((range.primary.index.0, range.secondary.index.0));
    tab.dirty = true;
    tab.ac = None;
}

fn select(ctx: &egui::Context, tab: &mut Tab, (s, e): (usize, usize)) {
    let range = egui::text::CCursorRange::two(egui::text::CCursor::new(s), egui::text::CCursor::new(e));
    let id = egui::Id::new(("sqltext", tab.id));
    if let Some(mut st) = egui::TextEdit::load_state(ctx, id) {
        st.cursor.set_char_range(Some(range));
        st.store(ctx, id);
    }
    tab.cursor = e;
    tab.selection = Some((e, s));
}

/// Writes a snippet in place of the characters `start..end` of the editor; its first
/// placeholder is selected (Tab goes to the next one).
pub(super) fn insert_snippet(ctx: &egui::Context, tab: &mut Tab, start: usize, end: usize, s: &Snippet) {
    let chars: Vec<char> = tab.text.chars().collect();
    let (start, end) = (start.min(chars.len()), end.min(chars.len()).max(start.min(chars.len())));
    let e = sn::expand(&s.text, &sn::line_indent(&tab.text, start));
    let new: String = chars[..start].iter().chain(e.text.chars().collect::<Vec<_>>().iter()).chain(chars[end..].iter()).collect();
    let total = new.chars().count();
    let session = sn::Session::new(start, &e, total);
    let range = match &session {
        Some(se) => egui::text::CCursorRange::two(egui::text::CCursor::new(se.current().0), egui::text::CCursor::new(se.current().1)),
        None => egui::text::CCursorRange::one(egui::text::CCursor::new(start + e.end.unwrap_or(e.text.chars().count()))),
    };
    set_text_undoable(ctx, tab, new, range);
    tab.snip = session;
    ctx.memory_mut(|m| m.request_focus(egui::Id::new(("sqltext", tab.id))));
}

/// Keys of the editor with a snippet's placeholders active: Tab next, Maiusc+Tab previous,
/// Esc ends (the text stays). Called before the editor so it doesn't get them.
pub(super) fn snippet_keys(ui: &Ui, tab: &mut Tab) {
    let Some(se) = tab.snip.as_mut() else { return };
    let ctx = ui.ctx().clone();
    if ui.input_mut(|i| i.consume_key(Modifiers::SHIFT, Key::Tab)) {
        let r = se.prev();
        select(&ctx, tab, r);
    } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab)) {
        match se.next() {
            Some(r) => select(&ctx, tab, r),
            None => {
                let end = se.end.min(tab.text.chars().count());
                tab.snip = None;
                select(&ctx, tab, (end, end));
            }
        }
    } else if ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape)) {
        tab.snip = None;
    }
}

/// Abbreviation + Tab: the snippet, when the word before the cursor is one.
pub(super) fn expand_abbrev(ui: &Ui, tab: &mut Tab, lib: &sn::Library, kind: Option<DriverKind>) {
    if !ui.input(|i| i.key_pressed(Key::Tab) && i.modifiers.is_none()) {
        return;
    }
    let Some((start, word)) = sn::word_before(&tab.text, tab.cursor) else { return };
    // only with nothing selected
    if tab.selection.is_some_and(|(a, b)| a != b) {
        return;
    }
    let Some(s) = lib.find_abbrev(&word, kind).cloned() else { return };
    ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Tab));
    insert_snippet(ui.ctx(), tab, start, tab.cursor, &s);
}

/// The placeholders still to fill, framed in the editor (the current one in the accent colour).
pub(super) fn paint_stops(ui: &Ui, tab: &Tab, galley: &egui::Galley, origin: egui::Pos2, p: &Palette) {
    let Some(se) = &tab.snip else { return };
    for (k, &(s, e)) in se.stops.iter().enumerate() {
        let a = galley.pos_from_cursor(egui::text::CCursor::new(s));
        let b = galley.pos_from_cursor(egui::text::CCursor::new(e));
        if (a.min.y - b.min.y).abs() > 1.0 {
            continue;
        }
        let r = egui::Rect::from_min_max(a.min, egui::pos2(b.max.x.max(a.min.x + 4.0), b.max.y)).translate(origin.to_vec2()).expand(1.5);
        let col = if k == se.cur { p.accent } else { p.weak.gamma_multiply(0.7) };
        ui.painter().rect_stroke(r, CornerRadius::same(3), Stroke::new(1.0, col), StrokeKind::Outside);
    }
}

impl App {
    /// Finestra > Snippet: search, list, new / edit / delete, insert in the editor.
    pub(super) fn snippets_view(&mut self, ui: &mut Ui) {
        let p = self.p;
        let ctx = ui.ctx().clone();
        let kind = self.tabs.get(self.active_tab).and_then(|t| t.conn).and_then(|c| self.conn(c)).map(|c| c.kind);
        let script = self.tabs.get(self.active_tab).is_some_and(|t| matches!(t.kind, TabKind::Script));
        ui.horizontal(|ui| {
            ui.add(egui::TextEdit::singleline(&mut self.snip_search).hint_text(t!("Cerca negli snippet")).desired_width(ui.available_width() - 80.0));
            if ui.button(t!("Nuovo…")).on_hover_text(t!("Crea uno snippet")).clicked() {
                let scope = kind.map(sn::scope_of).unwrap_or("sql").to_string();
                self.snip_dlg = Some(SnipDlg { s: Snippet { scope, ..Default::default() }, error: None });
            }
        });
        ui.label(RichText::new(theme::kbd(t!("Nell'editor: abbreviazione + Tab, oppure dai suggerimenti (Ctrl+Spazio). Tab passa al segnaposto successivo, Esc esce."))).small().color(p.weak));
        ui.add_space(6.0);
        // the ones for this editor's database first
        let mut list: Vec<Snippet> = self.snippets.search(&self.snip_search).into_iter().cloned().collect();
        list.sort_by_key(|s| !s.applies(kind));
        if list.is_empty() {
            ui.label(RichText::new(if self.snippets.snippets.is_empty() { t!("Nessuno snippet.") } else { t!("Nessuno snippet trovato.") }).color(p.weak));
        }
        let mut insert: Option<Snippet> = None;
        for s in &list {
            let usable = s.applies(kind);
            egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    icons::paint(ui.painter(), rect, Icon::Snippet, &p);
                    abbrev_and_name(ui, &p, &s.abbrev, &s.name);
                });
                ui.horizontal(|ui| {
                    ui.label(RichText::new(sn::scope_label(&s.scope)).small().color(if usable { p.accent } else { p.weak }));
                    if !s.description.is_empty() {
                        ui.add(egui::Label::new(RichText::new(format!("· {}", s.description)).small().color(p.weak)).truncate());
                    }
                });
                let preview: String = s.text.lines().take(3).collect::<Vec<_>>().join("\n");
                ui.add(egui::Label::new(RichText::new(preview).monospace().size(11.5).color(p.weak)).wrap()).on_hover_text(RichText::new(&s.text).monospace());
                ui.horizontal(|ui| {
                    if self.snip_delete == Some(s.id) {
                        ui.label(RichText::new(t!("Eliminare?")).color(p.err));
                        if ui.small_button(t!("Elimina")).clicked() {
                            self.snippets.remove(s.id);
                            self.snippets.save();
                            self.snip_delete = None;
                        }
                        if ui.small_button(t!("Annulla")).clicked() {
                            self.snip_delete = None;
                        }
                        return;
                    }
                    let tip = if !script {
                        t!("Apri un editor SQL per inserirlo")
                    } else if !usable {
                        t!("Non è per il database di questo editor")
                    } else {
                        t!("Lo scrive nell'editor, dove si trova il cursore")
                    };
                    if ui.add_enabled(script, egui::Button::new(t!("Inserisci")).small()).on_hover_text(tip).clicked() {
                        insert = Some(s.clone());
                    }
                    if ui.small_button(t!("Modifica…")).clicked() {
                        self.snip_dlg = Some(SnipDlg { s: s.clone(), error: None });
                    }
                    if ui.small_button(t!("Duplica")).clicked() {
                        let mut c = Snippet { id: 0, name: tf!("{nome} (copia)", nome = s.name), ..s.clone() };
                        let mut k = 2;
                        while self.snippets.clash(&c).is_some() {
                            c.abbrev = format!("{}{k}", s.abbrev);
                            k += 1;
                        }
                        self.snip_dlg = Some(SnipDlg { s: c, error: None });
                    }
                    if ui.small_button(t!("Elimina")).clicked() {
                        self.snip_delete = Some(s.id);
                    }
                });
            });
            ui.add_space(4.0);
        }
        ui.add_space(6.0);
        if ui.small_button(t!("Ripristina i predefiniti mancanti")).on_hover_text(t!("Aggiunge gli snippet predefiniti che sono stati eliminati (quelli modificati restano)")).clicked() {
            let added = self.snippets.restore_defaults();
            self.snippets.save();
            self.toast(&ctx, tf!("Snippet predefiniti aggiunti: {n}", n = added), true);
        }
        if let Some(s) = insert {
            let idx = self.active_tab;
            if let Some(tab) = self.tabs.get_mut(idx) {
                let (a, b) = tab.selection.map(|(x, y)| (x.min(y), x.max(y))).unwrap_or((tab.cursor, tab.cursor));
                insert_snippet(&ctx, tab, a, b, &s);
            }
        }
    }

    /// "Salva come snippet…" on the selected text of the editor.
    pub(super) fn snippet_from_text(&mut self, text: String) {
        let kind = self.tabs.get(self.active_tab).and_then(|t| t.conn).and_then(|c| self.conn(c)).map(|c| c.kind);
        let scope = kind.map(sn::scope_of).unwrap_or("sql").to_string();
        self.snip_dlg = Some(SnipDlg { s: Snippet { text, scope, ..Default::default() }, error: None });
    }

    /// "Nuovo snippet" / "Modifica snippet".
    pub(super) fn dialog_snippet(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(d) = &mut self.snip_dlg else { return };
        let (mut save, mut close) = (false, false);
        let title = if d.s.id == 0 { t!("Nuovo snippet") } else { t!("Modifica snippet") };
        egui::Modal::new(egui::Id::new("snippet-edit")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.label(RichText::new(title).font(semibold(16.0)));
            ui.add_space(6.0);
            egui::Grid::new("snippet-grid").num_columns(2).spacing([10.0, 8.0]).show(ui, |ui| {
                ui.label(t!("Nome"));
                ui.add(egui::TextEdit::singleline(&mut d.s.name).hint_text(t!("es. Ordini aperti")).desired_width(f32::INFINITY));
                ui.end_row();
                ui.label(t!("Abbreviazione"));
                ui.horizontal(|ui| {
                    ui.add(egui::TextEdit::singleline(&mut d.s.abbrev).hint_text(t!("es. ordap")).font(egui::TextStyle::Monospace).desired_width(140.0));
                    ui.label(RichText::new(t!("lettere, cifre e _ · si scrive nell'editor seguita da Tab")).small().color(p.weak));
                });
                ui.end_row();
                ui.label(t!("Descrizione"));
                ui.add(egui::TextEdit::singleline(&mut d.s.description).hint_text(t!("facoltativa")).desired_width(f32::INFINITY));
                ui.end_row();
                ui.label(t!("Ambito"));
                egui::ComboBox::from_id_salt("snippet-scope").selected_text(sn::scope_label(&d.s.scope).to_string()).width(240.0).show_ui(ui, |ui| {
                    for (v, label) in sn::SCOPES {
                        ui.selectable_value(&mut d.s.scope, v.to_string(), crate::i18n::tr(label));
                    }
                });
                ui.end_row();
            });
            ui.add_space(4.0);
            ui.label(t!("Testo"));
            egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                ui.add(egui::TextEdit::multiline(&mut d.s.text).code_editor().desired_rows(8).desired_width(f32::INFINITY));
            });
            ui.label(RichText::new(t!("Segnaposto: ${tabella}, ${condizione}… (dopo l'inserimento Tab passa al successivo) · ${cursore}: dove finisce il cursore")).small().color(p.weak));
            if let Some(e) = &d.error {
                ui.label(RichText::new(e).color(p.err));
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Salva")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    save = true;
                }
                if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if save {
            d.s.abbrev = d.s.abbrev.trim().to_string();
            d.s.name = d.s.name.trim().to_string();
            let err = if !sn::valid_abbrev(&d.s.abbrev) {
                Some(t!("L'abbreviazione deve contenere solo lettere, cifre e _ (senza spazi)").to_string())
            } else if d.s.text.trim().is_empty() {
                Some(t!("Scrivi il testo dello snippet").to_string())
            } else {
                self.snippets.clash(&d.s).map(|o| tf!("L'abbreviazione «{abbreviazione}» è già usata da «{nome}» con lo stesso ambito", abbreviazione = o.abbrev, nome = o.name))
            };
            match err {
                Some(e) => d.error = Some(e),
                None => {
                    if d.s.name.is_empty() {
                        d.s.name = d.s.abbrev.clone();
                    }
                    let s = d.s.clone();
                    self.snippets.put(s);
                    self.snippets.save();
                    self.snip_dlg = None;
                    self.show_right = true;
                    self.right_tab = RightTab::Snippets;
                }
            }
        } else if close {
            self.snip_dlg = None;
        }
    }
}
