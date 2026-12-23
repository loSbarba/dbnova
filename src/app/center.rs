use super::*;

fn results_area(ui: &mut Ui, p: &Palette, tab: &mut Tab, mongo: bool, max_rows: usize, acts: &mut Vec<Act>, idx: usize) {
    ui.add(egui::Separator::default().spacing(0.0));
    egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
        ui.horizontal(|ui| {
            if tab.results.len() > 1 {
                for i in 0..tab.results.len() {
                    let t = format!("{} {}", i + 1, tab.results[i].title.chars().take(22).collect::<String>());
                    if ui.selectable_label(tab.active_result == i, t).clicked() {
                        tab.active_result = i;
                        tab.grid.selected = None;
                    }
                }
                ui.add_space(8.0);
            }
            if let Some(rs) = tab.results.get(tab.active_result) {
                if rs.columns.is_empty() {
                    if let Some(m) = &rs.message {
                        ui.label(RichText::new(m).color(p.ok));
                    }
                } else {
                    let s = match (rs.rows.len(), rs.truncated) {
                        (1, false) => t!("1 riga").to_string(),
                        (n, false) => tf!("{n} righe", n = n),
                        (1, true) => tf!("1 riga (limite {limite})", limite = max_rows),
                        (n, true) => tf!("{n} righe (limite {limite})", n = n, limite = max_rows),
                    };
                    ui.label(RichText::new(s).font(semibold(13.0)).color(p.text));
                }
                ui.label(RichText::new(format!("· {} ms", tab.last_ms)).color(p.weak));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let has = tab.results.get(tab.active_result).map(|r| !r.columns.is_empty()).unwrap_or(false);
                if icons::tool_button(ui, Icon::Export, "CSV", t!("Esporta in CSV"), p, has).clicked() {
                    acts.push(Act::Export(idx));
                }
                let docs = tab.results.get(tab.active_result).map(|r| r.documents.is_some()).unwrap_or(false);
                if docs || mongo {
                    if docview::view_switch(ui, p, &mut tab.grid.view, docs) {
                        acts.push(Act::DocViewChosen(tab.grid.view, true));
                    }
                }
                ui.add(egui::TextEdit::singleline(&mut tab.grid.search).hint_text(t!("Cerca nei risultati")).desired_width(200.0));
            });
        });
    });
    if let Some(e) = &tab.error {
        egui::Frame::new()
            .fill(p.err.gamma_multiply(0.10))
            .stroke(Stroke::new(1.0, p.err.gamma_multiply(0.6)))
            .corner_radius(CornerRadius::same(8))
            .inner_margin(10)
            .outer_margin(Margin::symmetric(8, 4))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.label(RichText::new(t!("Errore")).font(semibold(13.5)).color(p.err));
                error_body(ui, p, e, ("err", tab.id));
            });
    }
    if tab.results.is_empty() && tab.error.is_none() {
        ui.add_space(30.0);
        ui.vertical_centered(|ui| {
            if tab.running {
                ui.spinner();
            } else {
                let msg = if mongo { t!("Esegui un comando per vedere i documenti qui") } else { t!("Esegui una query per vedere i risultati qui") };
                ui.label(RichText::new(msg).color(p.weak));
            }
        });
        return;
    }
    if let Some(rs) = tab.results.get(tab.active_result) {
        let id = egui::Id::new(("grid", tab.id, tab.active_result));
        if let Some((c, v)) = grid::show(ui, p, rs, &mut tab.grid, id, None, &[], &[]).open_value {
            acts.push(Act::Value(c, v));
        }
    }
}

/// A change made on a SQL row card, turned into grid edits (saved later with Salva / Ctrl+S).
/// `id` is the row number. Only the values that really differ are marked as changed.
pub(super) fn apply_row_op(rs: &ResultSet, edits: &mut Edits, op: db::DocOp) -> Result<(), String> {
    let col = |k: &str| rs.columns.iter().position(|c| c == k);
    let unknown = |vals: &[(String, Option<String>)]| -> Result<(), String> {
        match vals.iter().find(|(k, _)| col(k).is_none()) {
            Some((k, _)) => Err(tf!("La colonna «{nome}» non esiste in questa tabella", nome = k)),
            None => Ok(()),
        }
    };
    match op {
        db::DocOp::Replace { id, doc } => {
            let r: usize = id.parse().map_err(|_| t!("riga non valida").to_string())?;
            let vals = docview::row_values(&doc)?;
            unknown(&vals)?;
            for (k, v) in vals {
                let Some(c) = col(&k) else { continue };
                let cur = edits.value(rs, r, c);
                if db::export::json_value(&cur) != db::export::json_value(&v) {
                    edits.set(rs, r, c, v);
                }
            }
        }
        db::DocOp::Insert { doc } => {
            let vals = docview::row_values(&doc)?;
            unknown(&vals)?;
            let r = edits.add_row(rs);
            for (k, v) in vals {
                if let Some(c) = col(&k) {
                    edits.set(rs, r, c, v);
                }
            }
        }
        db::DocOp::Delete { id } => {
            let r: usize = id.parse().map_err(|_| t!("riga non valida").to_string())?;
            edits.delete_rows(rs, &[r]);
        }
    }
    Ok(())
}

pub(super) fn pk_indexes(tab: &Tab) -> Vec<usize> {
    let (Some(Ok(m)), Some(rs)) = (&tab.meta, tab.results.first()) else { return vec![] };
    rs.columns
        .iter()
        .enumerate()
        .filter(|(_, c)| m.columns.iter().any(|mc| mc.pk && &mc.name == *c))
        .map(|(i, _)| i)
        .collect()
}

impl App {
    pub(super) fn center(&mut self, ui: &mut Ui) {
        let p = self.p;
        if self.tabs.is_empty() {
            self.welcome(ui);
            return;
        }
        if self.active_tab >= self.tabs.len() {
            self.active_tab = self.tabs.len() - 1;
        }
        let mut acts: Vec<Act> = Vec::new();
        // no window open over the editor (Esc then belongs to the editor)
        let modal_free = self.window_free() && self.wizard.is_none();
        // each connection's colour, for the tabs and the strip over the editor
        let env_cols: HashMap<u64, Color32> = self.store.connections.iter().filter_map(|c| env_color(c).map(|col| (c.id, col))).collect();
        // tab strip
        egui::ScrollArea::horizontal().id_salt("tabstrip").show(ui, |ui| {
            ui.horizontal(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for (i, t) in self.tabs.iter().enumerate() {
                    let active = i == self.active_tab;
                    let icon = match t.kind {
                        TabKind::Data { .. } => Icon::Table,
                        TabKind::Structure { .. } => Icon::Column,
                        TabKind::Script => Icon::Script,
                    };
                    let title = if t.dirty { format!("*{}", t.title) } else { t.title.clone() };
                    let font = if active { semibold(13.0) } else { FontId::proportional(13.0) };
                    // long titles stop at 220 px with "…"; the whole title shows on hover
                    let fitted = crate::fit::fit(ui.painter(), &title, font.clone(), if active { p.text } else { p.weak }, 220.0, 1, false);
                    let w = fitted.galley.size().x + 62.0;
                    let (rect, resp) = ui.allocate_exact_size(vec2(w, 32.0), Sense::click());
                    let resp = if fitted.cut { resp.on_hover_text(&title) } else { resp };
                    if active {
                        ui.painter().rect_filled(rect, CornerRadius { nw: 8, ne: 8, sw: 0, se: 0 }, p.surface2);
                        ui.painter().line_segment([rect.left_bottom() + vec2(6.0, -1.0), rect.right_bottom() + vec2(-6.0, -1.0)], Stroke::new(2.0, p.accent));
                    } else if resp.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(8), p.hover);
                    }
                    // the connection's environment: a thin stripe on the left edge of the tab
                    if let Some(col) = t.conn.and_then(|c| env_cols.get(&c)) {
                        let bar = egui::Rect::from_min_max(egui::pos2(rect.left() + 1.0, rect.top() + 5.0), egui::pos2(rect.left() + 4.0, rect.bottom() - 5.0));
                        ui.painter().rect_filled(bar, CornerRadius::same(2), *col);
                    }
                    icons::paint(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), Vec2::splat(14.0)), icon, &p);
                    let gh = fitted.galley.size().y;
                    ui.painter().galley(rect.left_center() + vec2(30.0, -gh / 2.0), fitted.galley, p.text);
                    let close = egui::Rect::from_center_size(rect.right_center() - vec2(14.0, 0.0), Vec2::splat(16.0));
                    let cresp = ui.interact(close, ui.id().with(("close", t.id)), Sense::click());
                    if cresp.hovered() {
                        ui.painter().rect_filled(close, CornerRadius::same(4), p.hover);
                    }
                    icons::paint(ui.painter(), close.shrink(2.0), Icon::Close, &p);
                    if cresp.clicked() || resp.middle_clicked() {
                        acts.push(Act::Close(i));
                    } else if resp.clicked() {
                        self.active_tab = i;
                        if t.restored {
                            acts.push(Act::LoadRestored(i));
                        }
                    }
                }
            });
        });
        ui.add(egui::Separator::default().spacing(0.0));
        // a coloured strip over the editor: which environment this tab works on
        let strip = self.tabs[self.active_tab].conn.and_then(|c| self.conn(c)).and_then(|c| env_badge(c).map(|(col, text)| (col, Some(text), c.name.clone(), c.read_only, c.is_production())));
        if let Some((col, env, name, ro, prod)) = strip {
            ui.add_space(4.0);
            let (rect, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 24.0), Sense::hover());
            ui.painter().rect_filled(rect, CornerRadius::same(5), col);
            let fg = text_on(col);
            let label = match env {
                Some(e) => format!("{}   ·   {name}", e.to_uppercase()),
                None => name.clone(),
            };
            let fitted = crate::fit::fit(ui.painter(), &label, semibold(12.5), fg, (rect.width() - 140.0).max(60.0), 1, false);
            let gh = fitted.galley.size().y;
            ui.painter().galley(rect.left_center() + vec2(10.0, -gh / 2.0), fitted.galley, fg);
            if ro {
                ui.painter().text(rect.right_center() - vec2(10.0, 0.0), egui::Align2::RIGHT_CENTER, t!("SOLA LETTURA"), semibold(11.0), fg);
            }
            if prod {
                resp.on_hover_text(t!("Connessione di produzione: ogni istruzione che modifica i dati chiede conferma"));
            }
        }
        // a click in the editor area: the Delete key no longer belongs to the navigator
        if ui.input(|i| i.pointer.primary_pressed()) && ui.rect_contains_pointer(ui.max_rect()) {
            self.tree_active = false;
        }
        if matches!(self.tabs[self.active_tab].kind, TabKind::Structure { .. }) {
            self.structure_tab(ui, self.active_tab);
            let ctx = ui.ctx().clone();
            self.run_acts(&ctx, acts);
            return;
        }
        let idx = self.active_tab;
        let conns: Vec<(u64, String, DriverKind, &'static model::DriverInfo)> =
            self.store.connections.iter().map(|c| (c.id, c.name.clone(), c.kind, c.driver())).collect();
        let states: HashMap<u64, ConnState> = self.live.iter().map(|(k, v)| (*k, v.state)).collect();
        let max_rows = self.store.max_rows;
        let read_only = self.tabs[idx].conn.and_then(|c| self.conn(c)).map(|c| c.read_only).unwrap_or(false);
        let tab_conn = self.tabs[idx].conn;
        let mut default_db = tab_conn.and_then(|c| self.conn(c)).map(|c| c.database.clone()).unwrap_or_default();
        let tab_titles: Vec<(u64, String)> = self.tabs.iter().map(|t| (t.id, t.title.clone())).collect();
        let empty_names = db::Names::default();
        let names_ref: &db::Names = tab_conn.and_then(|c| self.names.get(&c)).unwrap_or(&empty_names);
        if default_db.is_empty() {
            default_db = names_ref.mongo_dbs.keys().find(|d| !["admin", "local", "config"].contains(&d.as_str())).cloned().unwrap_or_else(|| "test".into());
        }
        let lib = &self.snippets;
        let tab = &mut self.tabs[idx];
        let tab_kind = tab.conn.and_then(|c| conns.iter().find(|x| x.0 == c)).map(|x| x.2);
        let mongo = tab_kind.is_some_and(|k| k.is_mongo());

        // sub-views of a table: Proprietà / Dati / Diagramma
        if matches!(tab.kind, TabKind::Data { .. }) {
            egui::Frame::new().inner_margin(Margin { left: 8, right: 8, top: 6, bottom: 0 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    let views = [(DataView::Properties, Icon::Info, t!("Proprietà")), (DataView::Data, Icon::Table, t!("Dati")), (DataView::Diagram, Icon::Diagram, t!("Diagramma"))];
                    for (v, ic, label) in views {
                        let active = tab.sub == v;
                        let font = if active { semibold(13.0) } else { FontId::proportional(13.0) };
                        let w = ui.ctx().fonts_mut(|f| f.layout_no_wrap(label.to_string(), font.clone(), p.text).size().x) + 40.0;
                        let (rect, resp) = ui.allocate_exact_size(vec2(w, 28.0), Sense::click());
                        if active {
                            ui.painter().rect_filled(rect, CornerRadius::same(7), p.accent_soft);
                        } else if resp.hovered() {
                            ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
                        }
                        icons::paint(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(15.0, 0.0), Vec2::splat(14.0)), ic, &p);
                        ui.painter().text(rect.left_center() + vec2(28.0, 0.0), egui::Align2::LEFT_CENTER, label, font, if active { p.accent } else { p.text });
                        if resp.clicked() {
                            tab.sub = v;
                        }
                    }
                    if let Some((from, title)) = tab.came_from.and_then(|f| tab_titles.iter().find(|t| t.0 == f).cloned()) {
                        ui.add_space(12.0);
                        if ui.button(format!("← {title}")).on_hover_text(t!("Torna alla tabella da cui hai seguito il collegamento")).clicked() {
                            acts.push(Act::GoToTab(from));
                        }
                        if !tab.filter.is_empty() && ui.small_button(t!("Mostra tutto")).on_hover_text(t!("Togli il filtro del collegamento")).clicked() {
                            tab.filter.clear();
                            acts.push(Act::Reload(idx));
                        }
                    }
                    if !tab.edits.is_empty() {
                        // right-aligned in the space left after the sub-view buttons: a shorter
                        // text when the panel is narrow, nothing when even that does not fit
                        // (a right-to-left layout would otherwise paint over the buttons)
                        let n = tab.edits.count();
                        let (full, less) = match n {
                            1 => (t!("● 1 modifica non salvata — Ctrl+S per salvare").to_string(), t!("● 1 non salvata").to_string()),
                            _ => (tf!("● {n} modifiche non salvate — Ctrl+S per salvare", n = n), tf!("● {n} non salvate", n = n)),
                        };
                        let full = theme::kbd(&full);
                        let font = egui::TextStyle::Body.resolve(ui.style());
                        let room = ui.available_width() - 12.0;
                        let fits = |s: &str| ui.ctx().fonts_mut(|f| f.layout_no_wrap(s.to_string(), font.clone(), p.text).size().x) <= room;
                        let shown = [full.clone(), less, format!("● {n}")].into_iter().find(|s| fits(s));
                        if let Some(text) = shown {
                            let short = text != full;
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                let resp = ui.label(RichText::new(text).color(p.folder));
                                if short {
                                    resp.on_hover_text(full);
                                }
                            });
                        }
                    }
                });
            });
        }
        let show_toolbar = matches!(tab.kind, TabKind::Script) || tab.sub == DataView::Data;

        // tab toolbar
        if show_toolbar {
        egui::Frame::new().inner_margin(Margin::symmetric(8, 6)).show(ui, |ui| {
            // wrapped and sized to the panel: a row wider than the panel would widen the whole
            // central area, and the data bar below would wrap past its visible edge
            ui.horizontal_wrapped(|ui| {
                let is_script = matches!(tab.kind, TabKind::Script);
                // room left for the connection list next to what follows it (the run buttons, or
                // "Filtro:" + the filter field + Applica + Ricarica)
                let after = if is_script { 330.0 } else { 230.0 };
                let combo_w = ((ui.available_size_before_wrap().x - after) * if is_script { 1.0 } else { 0.4 }).clamp(110.0, 260.0);
                let current = tab.conn.and_then(|c| conns.iter().find(|x| x.0 == c)).cloned();
                if let Some((_, _, _, driver)) = &current {
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                    crate::logos::db_icon(ui.painter(), rect, driver, &p, false);
                }
                let label = current.as_ref().map(|x| x.1.clone()).unwrap_or_else(|| t!("Nessuna connessione").into());
                ui.add_enabled_ui(is_script, |ui| {
                    egui::ComboBox::from_id_salt(("conn", tab.id)).selected_text(label).width(combo_w).truncate().show_ui(ui, |ui| {
                        for (id, name, ..) in &conns {
                            if ui.selectable_label(tab.conn == Some(*id), name).clicked() {
                                tab.conn = Some(*id);
                            }
                        }
                    });
                });
                if let Some(c) = tab.conn {
                    let st = states.get(&c).copied().unwrap_or(ConnState::Disconnected);
                    if st != ConnState::Connected && st != ConnState::Connecting {
                        ui.label(RichText::new(t!("Non connesso")).small().color(p.weak));
                        if ui.small_button(t!("Connetti")).clicked() {
                            acts.push(Act::Connect(c));
                        }
                    }
                }
                ui.add_space(8.0);
                if is_script {
                    let run = egui::Button::new(RichText::new(format!("▶  {}", t!("Esegui"))).color(Color32::WHITE)).fill(p.accent);
                    if ui.add_enabled(!tab.running, run).on_hover_text(theme::kbd(t!("Ctrl+Invio: esegue l'istruzione sotto il cursore o la selezione"))).clicked() {
                        acts.push(Act::Run(idx, false));
                    }
                    if ui.add_enabled(!tab.running, egui::Button::new(t!("Esegui script"))).on_hover_text(theme::kbd("Alt+X")).clicked() {
                        acts.push(Act::Run(idx, true));
                    }
                    if tab.running && cancel_button(ui, tab.cancel.is_some()).clicked() {
                        acts.push(Act::Cancel(idx));
                    }
                    if ui.button(t!("Salva")).clicked() {
                        acts.push(Act::Save(idx, false));
                    }
                } else {
                    let hint = if mongo { t!("filtro, es. { citta: 'Roma' }") } else { t!("condizione WHERE, es. country = 'Italia'") };
                    // "Filtro:" + a usable field + Applica + Ricarica, or all of them on the next line
                    if ui.available_size_before_wrap().x < 50.0 + 160.0 + 110.0 {
                        ui.end_row();
                    }
                    ui.label(RichText::new(t!("Filtro:")).color(p.weak));
                    let fid = egui::Id::new(("filtertext", tab.id));
                    let mut accept = None;
                    let mut close = false;
                    if ui.memory(|m| m.has_focus(fid)) {
                        if let Some(ac) = &mut tab.filter_ac {
                            match ac_keys(ui, ac) {
                                AcKey::Accept => accept = Some(ac.sel),
                                AcKey::Close => close = true,
                                AcKey::None => {}
                            }
                        }
                    }
                    if close {
                        tab.filter_ac = None;
                    }
                    if let Some(ac) = accept.and_then(|_| tab.filter_ac.take()) {
                        if let Some(s) = ac.items.get(accept.unwrap_or(0)) {
                            let (t, pos) = crate::complete::apply(&tab.filter, ac.start, ac.cursor, s);
                            tab.filter = t;
                            set_cursor(ui.ctx(), fid, pos);
                        }
                    }
                    let out = egui::TextEdit::singleline(&mut tab.filter).id(fid).hint_text(hint).desired_width((ui.available_size_before_wrap().x - 110.0).clamp(60.0, 360.0)).font(egui::TextStyle::Monospace).show(ui);
                    let r = out.response.response.clone();
                    let cursor = out.cursor_range.map(|c| c.primary.index.0).unwrap_or(tab.filter.chars().count());
                    if r.changed() {
                        tab.filter_ac = filter_suggestions(&tab.filter, cursor, mongo, tab.meta.as_ref().and_then(|m| m.as_ref().ok()));
                    } else if !r.has_focus() {
                        tab.filter_ac = None;
                    }
                    let mut picked = None;
                    if let Some(ac) = &tab.filter_ac {
                        if let Some(i) = ac_popup(ui, ac, r.rect.left_bottom(), &p, egui::Id::new(("facpop", tab.id))) {
                            picked = ac.items.get(i).cloned().map(|s| (ac.start, ac.cursor, s));
                        }
                    }
                    if let Some((start, cur, s)) = picked {
                        let (t, pos) = crate::complete::apply(&tab.filter, start, cur, &s);
                        tab.filter = t;
                        tab.filter_ac = None;
                        set_cursor(ui.ctx(), fid, pos);
                        ui.memory_mut(|m| m.request_focus(fid));
                    }
                    if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) && accept.is_none() {
                        acts.push(Act::Reload(idx));
                    }
                    if ui.button(t!("Applica")).clicked() {
                        acts.push(Act::Reload(idx));
                    }
                    if icons::tool_button(ui, Icon::Refresh, "", t!("Ricarica"), &p, !tab.running).clicked() {
                        acts.push(Act::Reload(idx));
                    }
                }
                if tab.running || tab.saving {
                    if !is_script && tab.running && cancel_button(ui, tab.cancel.is_some()).clicked() {
                        acts.push(Act::Cancel(idx));
                    }
                    ui.spinner();
                    let text = if tab.saving {
                        t!("salvataggio…").to_string()
                    } else {
                        let time = tab.run_started.map(|t0| elapsed_label(t0.elapsed().as_secs_f64()));
                        let mut s = match (time, tab.run_limit) {
                            (Some(t), 0) => tf!("in esecuzione · {tempo}", tempo = t),
                            (Some(t), limit) => tf!("in esecuzione · {tempo} (limite {limite} s)", tempo = t, limite = limit),
                            (None, 0) => t!("in esecuzione…").to_string(),
                            (None, limit) => tf!("in esecuzione… (limite {limite} s)", limite = limit),
                        };
                        if tab.cancel.is_some() {
                            s = format!("{s} · {}", t!("annullamento in corso…"));
                        }
                        s
                    };
                    ui.label(RichText::new(text).color(p.weak));
                }
            });
        });
        }

        let results_id = egui::Id::new(("results", tab.id));
        let editor_h = ui.available_height();
        if matches!(tab.kind, TabKind::Script) {
            egui::Panel::bottom(results_id)
                .resizable(true)
                .default_size(editor_h * 0.55)
                .min_size(120.0)
                .frame(egui::Frame::new())
                .show(ui, |ui| {
                    results_area(ui, &p, tab, mongo, max_rows, &mut acts, idx);
                });
            egui::CentralPanel::no_frame().show(ui, |ui| {
                let font = FontId::monospace(14.0);
                let pal = p;
                let mut layouter = |ui: &Ui, buf: &dyn egui::TextBuffer, wrap: f32| {
                    let mut job = crate::highlight::highlight(buf.as_str(), mongo, &pal, font.clone());
                    job.wrap.max_width = wrap;
                    ui.ctx().fonts_mut(|f| f.layout_job(job))
                };
                let te_id = egui::Id::new(("sqltext", tab.id));
                // keys for an open suggestion list are taken before the editor sees them
                let mut accept: Option<usize> = None;
                let mut force = false;
                // Esc stops the running query, only from the editor and with nothing else open
                // (a suggestion list, a menu or a window keep their own Esc)
                if tab.running
                    && tab.ac.is_none()
                    && tab.snip.is_none()
                    && modal_free
                    && !egui::Popup::is_any_open(ui.ctx())
                    && ui.memory(|m| m.has_focus(te_id))
                    && ui.input_mut(|i| i.consume_key(Modifiers::NONE, Key::Escape))
                {
                    acts.push(Act::Cancel(idx));
                }
                if ui.memory(|m| m.has_focus(te_id)) {
                    force = ui.input_mut(|i| i.consume_key(Modifiers::CTRL, Key::Space));
                    if let Some(ac) = &mut tab.ac {
                        match ac_keys(ui, ac) {
                            AcKey::Accept => accept = Some(ac.sel),
                            AcKey::Close => tab.ac = None,
                            AcKey::None => {}
                        }
                    } else if tab.snip.is_some() {
                        super::snippets::snippet_keys(ui, tab);
                    } else if modal_free {
                        super::snippets::expand_abbrev(ui, tab, lib, tab_kind);
                    }
                }
                if let Some(ac) = accept.and_then(|_| tab.ac.take()) {
                    if let Some(s) = ac.items.get(accept.unwrap_or(0)) {
                        match s.snippet.and_then(|id| lib.get(id)) {
                            Some(sn) => super::snippets::insert_snippet(ui.ctx(), tab, ac.start, tab.cursor, &sn.clone()),
                            None => {
                                let (t, pos) = crate::complete::apply(&tab.text, ac.start, tab.cursor, s);
                                tab.text = t;
                                tab.cursor = pos;
                                tab.dirty = true;
                                set_cursor(ui.ctx(), te_id, pos);
                            }
                        }
                    }
                }
                // a right click moves egui's cursor: the selection is put back for "Salva come snippet"
                let right_press = ui.input(|i| i.pointer.secondary_pressed());
                let sel_before = tab.selection;
                egui::ScrollArea::vertical().id_salt(("editor", tab.id)).auto_shrink(false).show(ui, |ui| {
                    let rows = ((ui.available_height() - 16.0) / 18.0).max(4.0) as usize;
                    let hint = if mongo {
                        t!("db.raccolta.find({ campo: \"valore\" })   ·   show collections   ·   Ctrl+Invio per eseguire   ·   Ctrl+Spazio suggerimenti")
                    } else {
                        t!("SELECT * FROM tabella;   ·   Ctrl+Invio esegue l'istruzione, Alt+X tutto lo script   ·   Ctrl+Spazio suggerimenti")
                    };
                    let out = egui::TextEdit::multiline(&mut tab.text)
                        .id(te_id)
                        .code_editor()
                        .hint_text(theme::kbd(hint))
                        .desired_width(f32::INFINITY)
                        .desired_rows(rows)
                        .margin(Margin::same(12))
                        .frame(egui::Frame::new().fill(p.surface))
                        .layouter(&mut layouter)
                        .show(ui);
                    let changed = out.response.response.changed();
                    if changed {
                        tab.dirty = true;
                    }
                    // reopened from the last session: the cursor goes back where it was
                    if let Some(pos) = tab.restore_cursor.take() {
                        set_cursor(ui.ctx(), te_id, pos);
                    }
                    let prev_cursor = tab.cursor;
                    if out.response.response.has_focus() {
                        if let Some(cr) = out.cursor_range {
                            tab.cursor = cr.primary.index.0;
                            tab.selection = Some((cr.primary.index.0, cr.secondary.index.0));
                        }
                    }
                    if right_press && out.response.response.hovered() {
                        if let Some((a, b)) = sel_before.filter(|(a, b)| a != b) {
                            let r = egui::text::CCursorRange::two(egui::text::CCursor::new(b), egui::text::CCursor::new(a));
                            if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), te_id) {
                                st.cursor.set_char_range(Some(r));
                                st.store(ui.ctx(), te_id);
                            }
                            tab.selection = Some((a, b));
                            tab.cursor = a;
                        }
                    }
                    let sel_text: String = match tab.selection {
                        Some((a, b)) if a != b => tab.text.chars().skip(a.min(b)).take(a.max(b) - a.min(b)).collect(),
                        _ => String::new(),
                    };
                    out.response.response.context_menu(|ui| {
                        if ui.add_enabled(!sel_text.trim().is_empty(), egui::Button::new(t!("Salva come snippet…"))).on_disabled_hover_text(t!("Seleziona prima il testo da salvare")).clicked() {
                            acts.push(Act::SaveSnippet(sel_text.clone()));
                            ui.close();
                        }
                        let label = if sel_text.is_empty() { t!("Formatta") } else { t!("Formatta la selezione") };
                        if ui.add(egui::Button::new(label).shortcut_text(theme::kbd("Ctrl+Maiusc+F"))).clicked() {
                            acts.push(Act::Format);
                            ui.close();
                        }
                    });
                    // a snippet's placeholders: each change counts as typed in the current one
                    if let Some(se) = &mut tab.snip {
                        if !se.track(tab.text.chars().count(), tab.cursor) {
                            tab.snip = None;
                        }
                    }
                    super::snippets::paint_stops(ui, tab, &out.galley, out.galley_pos, &p);
                    if changed || force {
                        let base = crate::complete::suggest(&tab.text, tab.cursor, mongo, names_ref, &default_db, force);
                        tab.ac = crate::complete::with_snippets(&tab.text, tab.cursor, base, lib, tab_kind, force)
                            .map(|(start, items)| Ac { start, cursor: tab.cursor, items, sel: 0 });
                    } else if tab.cursor != prev_cursor || out.response.response.lost_focus() {
                        tab.ac = None;
                    }
                    let mut picked = None;
                    if let Some(ac) = &mut tab.ac {
                        let r = out.galley.pos_from_cursor(egui::text::CCursor::new(tab.cursor));
                        let anchor = out.galley_pos + r.left_bottom().to_vec2();
                        if let Some(i) = ac_popup(ui, ac, anchor, &p, egui::Id::new(("acpop", tab.id))) {
                            picked = ac.items.get(i).cloned().map(|s| (ac.start, s));
                        }
                    }
                    if let Some((start, s)) = picked {
                        match s.snippet.and_then(|id| lib.get(id)) {
                            Some(sn) => super::snippets::insert_snippet(ui.ctx(), tab, start, tab.cursor, &sn.clone()),
                            None => {
                                let (t, pos) = crate::complete::apply(&tab.text, start, tab.cursor, &s);
                                tab.text = t;
                                tab.cursor = pos;
                                tab.dirty = true;
                                set_cursor(ui.ctx(), te_id, pos);
                            }
                        }
                        tab.ac = None;
                        ui.memory_mut(|m| m.request_focus(te_id));
                    }
                });
            });
        } else if tab.restored {
            // reopened from the last session: nothing is loaded until the person asks
            ui.add_space((ui.available_height() * 0.4 - 40.0).max(20.0));
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("Non connesso")).font(semibold(15.0)).color(p.weak));
                ui.label(RichText::new(t!("Scheda riaperta dall'ultima sessione: i dati si caricano quando la apri.")).color(p.weak));
                ui.add_space(8.0);
                if ui.add(egui::Button::new(RichText::new(t!("Connetti e carica i dati")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(190.0, 30.0))).clicked() {
                    acts.push(Act::LoadRestored(idx));
                }
            });
        } else {
            match tab.sub {
                DataView::Data => data_view(ui, &p, tab, mongo, read_only, &mut acts, idx),
                DataView::Properties => properties_view(ui, &p, tab),
                DataView::Diagram => diagram_view(ui, &p, tab, mongo),
            }
        }

        let ctx = ui.ctx().clone();
        self.run_acts(&ctx, acts);
    }

    fn run_acts(&mut self, ctx: &egui::Context, acts: Vec<Act>) {
        let ctx = ctx.clone();
        for a in acts {
            match a {
                Act::Run(i, all) => self.run_tab(&ctx, i, all),
                // a table editor with changes not saved asks first
                Act::Close(i) if self.tabs.get(i).is_some_and(|t| matches!(t.kind, TabKind::Structure { .. }) && t.dirty) => {
                    self.close_ask = Some(self.tabs[i].id);
                }
                Act::Close(i) => {
                    if i < self.tabs.len() {
                        self.tabs.remove(i);
                        if self.active_tab >= i && self.active_tab > 0 {
                            self.active_tab -= 1;
                        }
                    }
                }
                Act::Save(i, ask) => self.save_tab(&ctx, i, ask),
                Act::Export(i) => self.export_tab(&ctx, i),
                Act::Value(c, v) => self.value_view = Some((c, v)),
                Act::Reload(i) => self.reload_tab(&ctx, i),
                Act::Connect(c) => {
                    self.ensure_worker(&ctx, c);
                }
                Act::SaveEdits(i) => self.save_edits(&ctx, i),
                Act::Undo(i, redo) => self.undo_tab(i, redo),
                Act::SaveSnippet(text) => self.snippet_from_text(text),
                Act::Format => self.format_active(&ctx),
                Act::Follow(i, col, val) => self.follow_link(&ctx, i, &col, &val),
                Act::GoToTab(id) => {
                    if let Some(i) = self.tabs.iter().position(|t| t.id == id) {
                        self.active_tab = i;
                    }
                }
                Act::Docs(i, op) => self.write_doc(&ctx, i, op),
                Act::Import(i) => {
                    if let Some((Some(conn), TabKind::Data { path })) = self.tabs.get(i).map(|t| (t.conn, t.kind.clone())) {
                        if let Some(kind) = self.conn(conn).map(|c| c.kind) {
                            let name = path.last().map(|s| s.name.clone()).unwrap_or_default();
                            self.start_import(&ctx, conn, path, kind, &name, false);
                        }
                    }
                }
                Act::LoadRestored(i) => self.load_restored(&ctx, i),
                Act::Cancel(i) => self.cancel_run(&ctx, i, CancelWhy::User),
                // MongoDB: the view picked becomes the one new collections open in. SQL tables
                // always open as a table: a view picked stays with its own tab (and its session)
                Act::DocViewChosen(v, mongo) => {
                    if mongo {
                        self.store.mongo_view = v.key().to_string();
                        self.store.save();
                    }
                }
                Act::ValuePanel(open) => {
                    self.store.show_value_panel = open;
                    for t in &mut self.tabs {
                        t.show_value = open;
                    }
                    self.store.save();
                }
                Act::More(i) => {
                    let step = self.store.max_rows.max(1);
                    if let Some(t) = self.tabs.get_mut(i) {
                        t.limit += step;
                    }
                    self.reload_tab(&ctx, i);
                }
            }
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let p = self.p;
        ui.add_space((ui.available_height() * 0.5 - 90.0).max(20.0));
        ui.vertical_centered(|ui| {
            let hints = [
                (t!("Nuova connessione"), "Ctrl+Maiusc+N"),
                (t!("Script SQL recente"), "Ctrl+Invio"),
                (t!("Nuovo script"), "Ctrl+]"),
                (t!("Trova file con nome…"), "Ctrl+O"),
                (t!("Filtra connessioni"), "Ctrl+Maiusc+D"),
            ];
            let col_w = 180.0;
            for (a, b) in hints {
                ui.horizontal(|ui| {
                    ui.add_space(((ui.available_width() - 2.0 * col_w - 12.0) / 2.0).max(0.0));
                    ui.allocate_ui_with_layout(vec2(col_w, 20.0), Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(a).color(p.weak));
                    });
                    ui.add_space(12.0);
                    ui.allocate_ui_with_layout(vec2(col_w, 20.0), Layout::left_to_right(Align::Center), |ui| {
                        ui.label(RichText::new(theme::kbd(b)).color(p.weak.gamma_multiply(0.85)));
                    });
                });
            }
            ui.add_space(18.0);
            ui.horizontal(|ui| {
                let total = 2.0 * 170.0 + 10.0;
                ui.add_space(((ui.available_width() - total) / 2.0).max(0.0));
                if ui.add(egui::Button::new(RichText::new(format!("+  {}", t!("Nuova connessione"))).color(Color32::WHITE)).fill(p.accent).min_size(vec2(170.0, 34.0))).clicked() {
                    self.wizard = Some(Wizard::new());
                }
                if ui.add(egui::Button::new(t!("Apri editor SQL")).min_size(vec2(170.0, 34.0))).on_hover_text(theme::kbd(t!("F3: riapre l'ultimo script salvato della connessione selezionata, o ne crea uno nuovo"))).clicked() {
                    self.open_editor(None);
                }
            });
        });
    }
}

#[cfg(test)]
mod row_card_tests {
    use super::*;

    #[test]
    fn row_cards_edit_the_pending_grid_edits() {
        let rs = ResultSet {
            columns: vec!["id".into(), "price".into(), "zip".into(), "note".into()],
            rows: vec![vec![Some("1".into()), Some("1.50".into()), Some("00123".into()), Some("x".into())]],
            ..Default::default()
        };
        let text = docview::row_json(&rs.columns, rs.rows[0].iter().cloned());
        assert!(text.contains("\"zip\": \"00123\"") && text.contains("\"price\": 1.5"), "{text}");
        let mut e = Edits::default();
        // only the note changes (1.50 shown as 1.5 is not a change)
        let edited = text.replace("\"x\"", "null");
        apply_row_op(&rs, &mut e, db::DocOp::Replace { id: "0".into(), doc: edited }).unwrap();
        assert_eq!(e.cells.len(), 1);
        assert_eq!(e.cells.get(&(0, 3)), Some(&None));
        // a new row typed in shell style; an unknown column is refused
        apply_row_op(&rs, &mut e, db::DocOp::Insert { doc: "{price: 2, note: 'y'}".into() }).unwrap();
        assert_eq!(e.new_rows, vec![vec![None, Some("2".into()), None, Some("y".into())]]);
        assert!(apply_row_op(&rs, &mut e, db::DocOp::Insert { doc: "{nope: 1}".into() }).is_err());
        // delete marks, a second time restores
        apply_row_op(&rs, &mut e, db::DocOp::Delete { id: "0".into() }).unwrap();
        assert!(e.deleted.contains(&0));
        apply_row_op(&rs, &mut e, db::DocOp::Delete { id: "0".into() }).unwrap();
        assert!(e.deleted.is_empty());
    }
}
