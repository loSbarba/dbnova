use super::*;

/// "Dati": the editable grid, the value panel and the bar with Aggiorna / Salva / Annulla /
/// Modifica cella / Aggiungi / Duplica / Elimina / navigation / export / rows.
pub(super) fn data_view(ui: &mut Ui, p: &Palette, tab: &mut Tab, mongo: bool, read_only: bool, acts: &mut Vec<Act>, idx: usize) {
    let before = tab.edits.clone();
    data_view_inner(ui, p, tab, mongo, read_only, acts, idx);
    // every change to the edits becomes one Ctrl+Z step
    if tab.edits != before {
        tab.undo.push(before);
        if tab.undo.len() > 200 {
            tab.undo.remove(0);
        }
        tab.redo.clear();
    }
}

fn data_view_inner(ui: &mut Ui, p: &Palette, tab: &mut Tab, mongo: bool, read_only: bool, acts: &mut Vec<Act>, idx: usize) {
    let editable_meta = match &tab.meta {
        Some(Ok(m)) => m.editable(),
        _ => true,
    };
    let has_rows = tab.results.first().map(|r| !r.columns.is_empty()).unwrap_or(false);
    let doc_view = tab.grid.view != DocView::Table && (!mongo || tab.results.first().map(|r| r.documents.is_some()).unwrap_or(true));
    let can_edit = !read_only && editable_meta && has_rows && !tab.saving && !doc_view;
    let pk = pk_indexes(tab);
    let id = tab.id;
    let total = tab.results.first().map(|r| r.rows.len() + tab.edits.new_rows.len()).unwrap_or(0);
    let why_not = if read_only {
        t!("Connessione in sola lettura")
    } else if !editable_meta {
        t!("Le viste non si possono modificare")
    } else if doc_view {
        if mongo { t!("Nella vista Elenco o JSON usa i pulsanti su ogni documento") } else { t!("Nella vista Elenco o JSON usa i pulsanti su ogni riga") }
    } else {
        ""
    };

    egui::Panel::bottom(egui::Id::new(("databar", id)))
        .frame(egui::Frame::new().inner_margin(Margin::symmetric(8, 5)).fill(p.surface2))
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 2.0;
                if icons::tool_button(ui, Icon::Refresh, t!("Aggiorna"), t!("Ricarica i dati (le modifiche non salvate si perdono)"), p, !tab.running).clicked() {
                    acts.push(Act::Reload(idx));
                }
                sep(ui, p);
                let dirty = !tab.edits.is_empty();
                if icons::tool_button(ui, Icon::Save, t!("Salva"), t!("Scrivi le modifiche nel database (Ctrl+S)"), p, dirty && !tab.saving).clicked() {
                    acts.push(Act::SaveEdits(idx));
                }
                if icons::tool_button(ui, Icon::Close, tc!("modifiche", "Annulla"), t!("Scarta tutte le modifiche non salvate"), p, dirty).clicked() {
                    tab.edits.clear();
                    tab.grid.editing = None;
                }
                if ui.add_enabled(!tab.undo.is_empty(), egui::Button::new("↶").frame_when_inactive(false)).on_hover_text(theme::kbd(t!("Indietro (Ctrl+Z)"))).clicked() {
                    acts.push(Act::Undo(idx, false));
                }
                if ui.add_enabled(!tab.redo.is_empty(), egui::Button::new("↷").frame_when_inactive(false)).on_hover_text(theme::kbd(t!("Avanti (Ctrl+Y)"))).clicked() {
                    acts.push(Act::Undo(idx, true));
                }
                sep(ui, p);
                let sel = tab.grid.selected.filter(|(r, _)| *r < total);
                let tip = |t: &str| if why_not.is_empty() { t.to_string() } else { why_not.to_string() };
                if icons::tool_button(ui, Icon::Edit, t!("Modifica cella"), &tip(t!("Modifica la cella selezionata (doppio clic, F2 o Invio)")), p, can_edit && sel.is_some()).clicked() {
                    if let (Some((r, c)), Some(rs)) = (sel, tab.results.first()) {
                        tab.grid.editing = Some((r, c));
                        tab.grid.edit_buf = tab.edits.value(rs, r, c).unwrap_or_default();
                        tab.grid.edit_started = false;
                    }
                }
                if icons::tool_button(ui, Icon::Plus, t!("Aggiungi riga"), &tip(t!("Aggiungi una riga vuota")), p, can_edit).clicked() {
                    if let Some(rs) = tab.results.first() {
                        let r = tab.edits.add_row(rs);
                        tab.grid.selected = Some((r, 0));
                        tab.grid.scroll_to = Some(r);
                    }
                }
                if icons::tool_button(ui, Icon::Copy, t!("Duplica riga"), &tip(t!("Copia la riga selezionata in una nuova riga")), p, can_edit && sel.is_some()).clicked() {
                    if let (Some((r, c)), Some(rs)) = (sel, tab.results.first()) {
                        let nr = tab.edits.duplicate_row(rs, r, &pk);
                        tab.grid.selected = Some((nr, c));
                        tab.grid.scroll_to = Some(nr);
                    }
                }
                let targets = tab.grid.target_rows();
                let all_deleted = !targets.is_empty() && targets.iter().all(|r| tab.edits.deleted.contains(r));
                let del_label = match (all_deleted, targets.len()) {
                    (true, _) => t!("Ripristina").to_string(),
                    (false, n) if n > 1 => tf!("Elimina {n} righe", n = n),
                    _ => t!("Elimina riga").to_string(),
                };
                if icons::tool_button(ui, Icon::Delete, &del_label, &tip(t!("Segna le righe selezionate da eliminare (Canc); si eliminano con Ctrl+S")), p, can_edit && !targets.is_empty()).clicked() {
                    if let Some(rs) = tab.results.first() {
                        tab.edits.delete_rows(rs, &targets);
                    }
                }
                sep(ui, p);
                let cur = sel.map(|s| s.0).unwrap_or(0);
                let col = sel.map(|s| s.1).unwrap_or(0);
                let go = |row: usize, g: &mut GridState| {
                    if total > 0 {
                        g.selected = Some((row.min(total - 1), col));
                        g.scroll_to = Some(row.min(total - 1));
                    }
                };
                if ui.add_enabled(total > 0, egui::Button::new("⏮").frame_when_inactive(false)).on_hover_text(t!("Prima riga")).clicked() {
                    go(0, &mut tab.grid);
                }
                if ui.add_enabled(total > 0, egui::Button::new("◀").frame_when_inactive(false)).on_hover_text(t!("Riga precedente")).clicked() {
                    go(cur.saturating_sub(1), &mut tab.grid);
                }
                if ui.add_enabled(total > 0, egui::Button::new("▶").frame_when_inactive(false)).on_hover_text(t!("Riga successiva")).clicked() {
                    go(cur + 1, &mut tab.grid);
                }
                if ui.add_enabled(total > 0, egui::Button::new("⏭").frame_when_inactive(false)).on_hover_text(t!("Ultima riga")).clicked() {
                    go(total.saturating_sub(1), &mut tab.grid);
                }
            });
            ui.horizontal_wrapped(|ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                if icons::tool_button(ui, Icon::Export, t!("Esporta dati"), t!("Esporta in CSV"), p, has_rows).clicked() {
                    acts.push(Act::Export(idx));
                }
                let can_import = !read_only && editable_meta && !tab.saving;
                let tip = if why_not.is_empty() || doc_view { t!("Aggiungi righe da un file CSV, JSON o JSON Lines") } else { why_not };
                if icons::tool_button(ui, Icon::Plus, t!("Importa dati"), tip, p, can_import).clicked() {
                    acts.push(Act::Import(idx));
                }
                sep(ui, p);
                ui.label(RichText::new(t!("Righe:")).color(p.weak));
                ui.add(egui::DragValue::new(&mut tab.limit).range(1..=1_000_000)).on_hover_text(t!("Quante righe caricare (premi Aggiorna)"));
                let more = tab.results.first().map(|r| r.truncated).unwrap_or(false);
                if ui.add_enabled(!tab.running && more, egui::Button::new(t!("Carica altre righe"))).on_hover_text(t!("Ci sono altre righe oltre quelle caricate")).clicked() {
                    acts.push(Act::More(idx));
                }
                sep(ui, p);
                ui.add(egui::TextEdit::singleline(&mut tab.grid.search).hint_text(t!("Cerca nei dati")).desired_width(150.0));
                if !doc_view {
                    // closed unless opened here; the choice goes to every data tab and the settings
                    if icons::tool_toggle(ui, Icon::SidePanel, t!("Pannello valore"), t!("Mostra o nascondi il valore completo della cella selezionata"), p, &mut tab.show_value).clicked() {
                        acts.push(Act::ValuePanel(tab.show_value));
                    }
                }
            });
            ui.horizontal_wrapped(|ui| {
                if let Some(rs) = tab.results.first() {
                    let mut s = match rs.rows.len() {
                        1 => tf!("1 riga caricata in {ms} ms", ms = tab.last_ms),
                        n => tf!("{n} righe caricate in {ms} ms", n = n, ms = tab.last_ms),
                    };
                    if let Some(at) = tab.fetched_at {
                        s = format!("{s} · {}", tf!("il {giorno} alle {ora}", giorno = crate::i18n::day(at.date_naive()), ora = at.format("%H:%M:%S")));
                    }
                    if rs.truncated {
                        s = format!("{s} · {}", t!("ci sono altre righe"));
                    }
                    ui.label(RichText::new(s).small().color(p.weak));
                }
                if !why_not.is_empty() {
                    ui.label(RichText::new(format!("· {why_not}")).small().color(p.folder));
                } else if !tab.edits.is_empty() {
                    let changed = match tab.edits.count() {
                        1 => t!("· 1 riga con modifiche da salvare (Ctrl+S)").to_string(),
                        n => tf!("· {n} righe con modifiche da salvare (Ctrl+S)", n = n),
                    };
                    ui.label(RichText::new(theme::kbd(&changed)).small().color(p.folder));
                } else if has_rows {
                    ui.label(RichText::new(theme::kbd(t!("· doppio clic per modificare · Maiusc/Ctrl+clic per più righe · Canc elimina · Ctrl+Z annulla"))).small().color(p.weak));
                }
                if tab.grid.rows.len() > 1 {
                    ui.label(RichText::new(tf!("· {n} righe selezionate", n = tab.grid.rows.len())).small().color(p.accent));
                }
            });
        });

    if tab.show_value && has_rows && !doc_view {
        egui::Panel::right(egui::Id::new(("valuepanel", id)))
            .resizable(true)
            .default_size(300.0)
            .min_size(180.0)
            .frame(egui::Frame::new().inner_margin(Margin::same(8)).fill(p.surface2))
            .show(ui, |ui| {
                let rs = &tab.results[0];
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Edit, p, 16.0);
                    ui.label(RichText::new(t!("Valore")).font(semibold(14.0)));
                    if let Some((_, c)) = tab.grid.selected {
                        if let Some(name) = rs.columns.get(c) {
                            ui.label(RichText::new(name).color(p.weak));
                        }
                    }
                });
                ui.add_space(4.0);
                match tab.grid.selected {
                    Some((r, c)) if r < rs.rows.len() + tab.edits.new_rows.len() && c < rs.columns.len() => {
                        let current = tab.edits.value(rs, r, c);
                        let mut text = current.clone().unwrap_or_default();
                        // long values scroll inside the panel; the buttons stay visible below
                        let box_h = (ui.available_height() - 44.0).max(60.0);
                        let rows = ((box_h - 16.0) / 18.0).max(3.0) as usize;
                        let resp = egui::ScrollArea::vertical()
                            .id_salt(("valuescroll", id))
                            .max_height(box_h)
                            .min_scrolled_height(box_h)
                            .auto_shrink(false)
                            .show(ui, |ui| {
                                ui.add_enabled(
                                    can_edit,
                                    egui::TextEdit::multiline(&mut text)
                                        .code_editor()
                                        .desired_width(f32::INFINITY)
                                        .desired_rows(rows)
                                        .hint_text(if current.is_none() { "[NULL]" } else { "" }),
                                )
                            })
                            .inner;
                        if resp.changed() {
                            tab.edits.set(rs, r, c, Some(text.clone()));
                        }
                        ui.horizontal(|ui| {
                            if ui.add_enabled(can_edit, egui::Button::new(t!("Imposta NULL"))).clicked() {
                                tab.edits.set(rs, r, c, None);
                            }
                            if ui.button(t!("Copia")).clicked() {
                                ui.ctx().copy_text(text.clone());
                            }
                            if tab.edits.cells.contains_key(&(r, c)) && ui.button(t!("Annulla modifica")).clicked() {
                                tab.edits.revert_cell(rs, r, c);
                            }
                        });
                    }
                    _ => {
                        ui.label(RichText::new(t!("Seleziona una cella per vederne o modificarne il valore.")).color(p.weak));
                    }
                }
            });
    }

    egui::CentralPanel::no_frame().show(ui, |ui| {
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
                    error_body(ui, p, e, ("err-data", tab.id));
                });
        }
        // the view switch (Elenco / JSON / Tabella) and "Inserisci documento" / "Aggiungi riga"
        {
            let docs_ok = if mongo { tab.results.first().map(|r| r.documents.is_some()).unwrap_or(false) } else { has_rows };
            egui::Frame::new().inner_margin(Margin { left: 10, right: 10, top: 6, bottom: 2 }).show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t!("Vista:")).color(p.weak));
                    if docview::view_switch(ui, p, &mut tab.grid.view, docs_ok) {
                        acts.push(Act::DocViewChosen(tab.grid.view, mongo));
                    }
                    ui.add_space(10.0);
                    if mongo {
                        let can_insert = !read_only && !tab.saving && docs_ok;
                        let tip = if read_only { t!("Connessione in sola lettura") } else { t!("Scrivi un nuovo documento in JSON") };
                        if icons::tool_button(ui, Icon::Plus, t!("Inserisci documento"), tip, p, can_insert).clicked() {
                            tab.grid.docs.start_new("{\n  \n}".into());
                            if tab.grid.view == DocView::Table {
                                tab.grid.view = DocView::List;
                            }
                        }
                    } else if doc_view {
                        let can_insert = !read_only && editable_meta && !tab.saving && has_rows;
                        let tip = if read_only { t!("Connessione in sola lettura") } else { t!("Scrivi una nuova riga (un campo per colonna)") };
                        if icons::tool_button(ui, Icon::Plus, t!("Aggiungi riga"), tip, p, can_insert).clicked() {
                            if let Some(rs) = tab.results.first() {
                                // every column empty (null); key columns left out: the database fills them
                                let m: serde_json::Map<String, serde_json::Value> = rs
                                    .columns
                                    .iter()
                                    .enumerate()
                                    .filter(|(i, _)| !pk.contains(i))
                                    .map(|(_, c)| (c.clone(), serde_json::Value::Null))
                                    .collect();
                                tab.grid.docs.start_new(db::mongo::pretty_json(&serde_json::Value::Object(m)));
                            }
                        }
                    }
                    if doc_view {
                        let hint = if mongo {
                            t!("Su ogni documento: modifica, copia, clona, elimina (anche col tasto destro)")
                        } else {
                            t!("Su ogni riga: modifica, copia, clona, elimina · poi Salva (Ctrl+S)")
                        };
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            ui.label(RichText::new(theme::kbd(hint)).small().color(p.weak));
                        });
                    }
                });
            });
        }
        let Some(rs) = tab.results.first() else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                if tab.running {
                    ui.spinner();
                } else {
                    ui.label(RichText::new(t!("Nessun dato")).color(p.weak));
                }
            });
            return;
        };
        if mongo && tab.grid.view != DocView::Table && rs.documents.is_some() {
            let o = docview::Opts { writable: !read_only && !tab.saving, busy: tab.saving || tab.running, rows: None };
            let gid = egui::Id::new(("docs", id));
            let g = &mut tab.grid;
            let raw = rs.documents.clone().unwrap_or_default();
            if let Some(op) = docview::show(ui, p, &raw, g.view, &g.search, &mut g.docs, gid, &o) {
                acts.push(Act::Docs(idx, op));
            }
            return;
        }
        if !mongo && doc_view && has_rows {
            // SQL rows as cards: changes go to the same pending edits as the grid (Salva / Ctrl+S)
            let n = rs.rows.len();
            let total = n + tab.edits.new_rows.len();
            let cols = rs.columns.len();
            let raw: Vec<String> = (0..total).map(|r| docview::row_json(&rs.columns, (0..cols).map(|c| tab.edits.value(rs, r, c)))).collect();
            let marks: Vec<docview::Mark> = (0..total)
                .map(|r| {
                    if r >= n {
                        docview::Mark::New
                    } else if tab.edits.deleted.contains(&r) {
                        docview::Mark::Deleted
                    } else if tab.edits.cells.keys().any(|k| k.0 == r) {
                        docview::Mark::Changed
                    } else {
                        docview::Mark::None
                    }
                })
                .collect();
            let key_cols: Vec<String> = pk.iter().filter_map(|&i| rs.columns.get(i).cloned()).collect();
            let o = docview::Opts {
                writable: !read_only && editable_meta && !tab.saving,
                busy: tab.saving || tab.running,
                rows: Some(docview::Rows { marks: &marks, key_cols: &key_cols }),
            };
            let gid = egui::Id::new(("rowcards", id));
            let g = &mut tab.grid;
            if let Some(op) = docview::show(ui, p, &raw, g.view, &g.search, &mut g.docs, gid, &o) {
                if let Err(e) = apply_row_op(rs, &mut tab.edits, op) {
                    tab.error = Some(e);
                }
            }
            return;
        }
        let gid = egui::Id::new(("datagrid", id));
        // foreign-key columns become links to the table they point to
        let links: Vec<grid::Link> = match &tab.meta {
            Some(Ok(m)) => m
                .fks
                .iter()
                .filter_map(|f| rs.columns.iter().position(|c| *c == f.column).map(|i| (i, format!("{}.{}", f.ref_table, f.ref_column))))
                .collect(),
            _ => vec![],
        };
        let edits = if can_edit { Some(&mut tab.edits) } else { None };
        let out = grid::show(ui, p, rs, &mut tab.grid, gid, edits, &pk, &links);
        if let Some((c, v)) = out.open_value {
            acts.push(Act::Value(c, v));
        }
        if let Some((ci, v)) = out.follow {
            acts.push(Act::Follow(idx, rs.columns[ci].clone(), v));
        }
    });
}

/// "Proprietà": the table's name, type and columns, keys, links, indexes and DDL.
pub(super) fn properties_view(ui: &mut Ui, p: &Palette, tab: &mut Tab) {
    let m = match &tab.meta {
        None => {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| ui.spinner());
            return;
        }
        Some(Err(e)) => {
            ui.label(RichText::new(e).color(p.err));
            return;
        }
        Some(Ok(m)) => m.clone(),
    };
    egui::Frame::new().inner_margin(Margin::symmetric(12, 10)).show(ui, |ui| {
        ui.horizontal(|ui| {
            ui.label(RichText::new(t!("Nome tabella:")).color(p.weak));
            let mut n = m.name.clone();
            ui.add_enabled(false, egui::TextEdit::singleline(&mut n).desired_width(260.0));
            ui.add_space(20.0);
            ui.label(RichText::new(t!("Tipo:")).color(p.weak));
            ui.label(RichText::new(&m.kind).font(semibold(13.0)));
            ui.add_space(20.0);
            let columns = if m.columns.len() == 1 { t!("1 colonna").to_string() } else { tf!("{n} colonne", n = m.columns.len()) };
            ui.label(RichText::new(columns).color(p.weak));
        });
    });
    ui.add(egui::Separator::default().spacing(0.0));
    let h = ui.available_height();
    ui.horizontal_top(|ui| {
        ui.vertical(|ui| {
            ui.set_width(180.0);
            ui.add_space(6.0);
            let sections = [t!("Colonne"), t!("Chiavi esterne"), t!("Riferimenti"), t!("Indici"), "DDL"];
            for (i, s) in sections.iter().enumerate() {
                let count = match i {
                    0 => m.columns.len(),
                    1 => m.fks.len(),
                    2 => m.refs.len(),
                    3 => m.indexes.len(),
                    _ => 0,
                };
                let label = if i < 4 { format!("{s}  {count}") } else { s.to_string() };
                let (rect, resp) = ui.allocate_exact_size(vec2(172.0, 28.0), Sense::click());
                let active = tab.props_section == i as u8;
                if active {
                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.accent_soft);
                } else if resp.hovered() {
                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
                }
                let ic = [Icon::Column, Icon::Index, Icon::Diagram, Icon::Index, Icon::Script][i];
                icons::paint(ui.painter(), egui::Rect::from_center_size(rect.left_center() + vec2(16.0, 0.0), Vec2::splat(14.0)), ic, p);
                ui.painter().text(rect.left_center() + vec2(30.0, 0.0), egui::Align2::LEFT_CENTER, label, if active { semibold(13.0) } else { FontId::proportional(13.0) }, if active { p.accent } else { p.text });
                if resp.clicked() {
                    tab.props_section = i as u8;
                }
            }
        });
        let (line, _) = ui.allocate_exact_size(vec2(9.0, h), Sense::hover());
        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, p.border));
        egui::ScrollArea::both().id_salt(("props", tab.id)).auto_shrink(false).max_height(h).show(ui, |ui| {
            ui.add_space(6.0);
            let head = |ui: &mut Ui, cols: &[&str]| {
                for c in cols {
                    ui.label(RichText::new(*c).font(semibold(13.0)));
                }
                ui.end_row();
            };
            match tab.props_section {
                0 => {
                    egui::Grid::new(("cols", tab.id)).striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
                        head(ui, &[t!("Nome colonna"), "#", t!("Tipo di dato"), t!("Non nullo"), t!("Auto increment"), t!("Chiave"), t!("Default")]);
                        for (i, c) in m.columns.iter().enumerate() {
                            ui.horizontal(|ui| {
                                icons::icon(ui, Icon::Column, p, 14.0);
                                ui.label(if c.pk { RichText::new(&c.name).font(semibold(13.0)) } else { RichText::new(&c.name) });
                            });
                            ui.label(RichText::new((i + 1).to_string()).color(p.weak));
                            ui.label(&c.data_type);
                            ui.label(if c.not_null { "[v]" } else { "[ ]" });
                            ui.label(if c.auto_inc { "[v]" } else { "[ ]" });
                            ui.label(if c.pk { RichText::new("PK").color(p.folder) } else { RichText::new("") });
                            ui.label(RichText::new(&c.default).color(p.weak));
                            ui.end_row();
                        }
                    });
                }
                1 | 2 => {
                    let list = if tab.props_section == 1 { &m.fks } else { &m.refs };
                    if list.is_empty() {
                        ui.label(RichText::new(t!("Nessuna")).color(p.weak));
                    }
                    egui::Grid::new(("fks", tab.id, tab.props_section)).striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
                        if !list.is_empty() {
                            head(ui, &[t!("Tabella"), t!("Colonna"), "", t!("Tabella collegata"), t!("Colonna collegata")]);
                        }
                        for f in list {
                            ui.label(&f.table);
                            ui.label(&f.column);
                            ui.label(RichText::new("→").color(p.accent));
                            ui.label(&f.ref_table);
                            ui.label(&f.ref_column);
                            ui.end_row();
                        }
                    });
                }
                3 => {
                    if m.indexes.is_empty() {
                        ui.label(RichText::new(t!("Nessun indice")).color(p.weak));
                    }
                    egui::Grid::new(("idx", tab.id)).striped(true).spacing([24.0, 6.0]).show(ui, |ui| {
                        if !m.indexes.is_empty() {
                            head(ui, &[t!("Nome"), t!("Definizione")]);
                        }
                        for (n, d) in &m.indexes {
                            ui.label(n);
                            ui.label(RichText::new(d).monospace());
                            ui.end_row();
                        }
                    });
                }
                _ => {
                    let text = if m.ddl.is_empty() { t!("-- DDL non disponibile per questo database").to_string() } else { m.ddl.clone() };
                    ui.add(egui::Label::new(RichText::new(text).monospace()).selectable(true));
                }
            }
        });
    });
}
