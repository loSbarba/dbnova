use super::*;
use crate::i18n::tr;

impl App {
    pub(super) fn dialog_dbeaver_import(&mut self, ctx: &egui::Context, p: Palette) {
        // "Importa da DBeaver…"
        if let Some(dlg) = &mut self.dbv_import {
            let (mut go, mut close, mut pick) = (false, false, false);
            let total: usize = dlg.files.iter().map(|f| f.1.found.len()).sum();
            egui::Modal::new(egui::Id::new("dbeaver-import")).show(ctx, |ui| {
                ui.set_width(700.0);
                modal_body(ui, 50.0, |ui| {
                    ui.label(RichText::new(t!("Importa da DBeaver")).font(semibold(17.0)));
                    if total == 0 && dlg.errors.is_empty() {
                        ui.label(RichText::new(t!("Nessuna connessione di DBeaver trovata. Ho cercato in:")).color(p.text));
                        for s in &dlg.searched {
                            ui.label(RichText::new(s.display().to_string()).small().monospace().color(p.weak));
                        }
                        ui.label(RichText::new(t!("Se DBeaver tiene il workspace altrove, scegli a mano il file data-sources.json (nella cartella .dbeaver del progetto).")).color(p.weak));
                    } else {
                        let files = dlg.files.len();
                        let found = match total {
                            1 => tf!("1 connessione in {file} file di DBeaver. Scegli se importarla.", file = files),
                            _ => tf!("{n} connessioni in {file} file di DBeaver. Scegli quali importare.", n = total, file = files),
                        };
                        ui.label(RichText::new(found).color(p.weak));
                        ui.add(
                            egui::Label::new(
                                RichText::new(t!("Le password non vengono importate (DBeaver le tiene cifrate e non vengono lette): ti saranno chieste al primo collegamento, insieme al nome utente se manca, e potrai salvarle cifrate."))
                                    .small()
                                    .color(p.weak),
                            )
                            .wrap(),
                        );
                    }
                    for (f, e) in &dlg.errors {
                        ui.label(RichText::new(format!("{}: {e}", f.display())).small().color(p.err));
                    }
                    ui.add_space(6.0);
                    let mut sel_all: Option<bool> = None;
                    ui.horizontal(|ui| {
                        if total > 0 {
                            if ui.small_button(t!("Tutte")).clicked() {
                                sel_all = Some(true);
                            }
                            if ui.small_button(t!("Nessuna")).clicked() {
                                sel_all = Some(false);
                            }
                        }
                        if ui.small_button(t!("Scegli un file…")).on_hover_text(t!("Un data-sources.json di DBeaver scelto a mano")).clicked() {
                            pick = true;
                        }
                        let n = dlg.files.iter().flat_map(|f| f.1.found.iter()).filter(|x| x.selected && x.conn.is_some() && (x.duplicate_of.is_none() || x.import_anyway)).count();
                        if total > 0 {
                            ui.label(RichText::new(if n == 1 { t!("1 selezionata").to_string() } else { tf!("{n} selezionate", n = n) }).color(p.weak));
                        }
                    });
                    if let Some(v) = sel_all {
                        for x in dlg.files.iter_mut().flat_map(|f| f.1.found.iter_mut()) {
                            x.selected = v && x.conn.is_some();
                        }
                    }
                    if total > 0 {
                        // grouped by project, in the order found
                        let mut projects: Vec<String> = Vec::new();
                        for x in dlg.files.iter().flat_map(|f| f.1.found.iter()) {
                            if !projects.contains(&x.project) {
                                projects.push(x.project.clone());
                            }
                        }
                        egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(6)).inner_margin(6).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical().max_height(360.0).auto_shrink([false, true]).show(ui, |ui| {
                                for proj in &projects {
                                    let n = dlg.files.iter().flat_map(|f| f.1.found.iter()).filter(|x| &x.project == proj).count();
                                    ui.horizontal(|ui| {
                                        icons::icon(ui, Icon::Folder, &p, 14.0);
                                        ui.label(RichText::new(tf!("Progetto {nome}", nome = proj)).font(semibold(13.5)).color(p.text));
                                        ui.label(RichText::new(format!("{n}")).small().color(p.weak));
                                    });
                                    for x in dlg.files.iter_mut().flat_map(|f| f.1.found.iter_mut()).filter(|x| &x.project == proj) {
                                        ui.horizontal(|ui| {
                                            ui.add_space(14.0);
                                            let ok = x.conn.is_some();
                                            ui.add_enabled(ok, egui::Checkbox::without_text(&mut x.selected));
                                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                            if let Some(c) = &x.conn {
                                                crate::logos::db_icon(ui.painter(), rect, c.driver(), &p, false);
                                            }
                                            ui.add(egui::Label::new(RichText::new(&x.name).font(semibold(13.0)).color(if ok { p.text } else { p.weak })).truncate());
                                            if let Some((col, text)) = x.conn.as_ref().and_then(env_badge) {
                                                badge(ui, col, &text);
                                            }
                                            if !ok {
                                                ui.label(RichText::new(t!("non supportata")).small().color(p.err)).on_hover_text(t!("Dbnova non apre ancora questo tipo di database: verrà saltata"));
                                            }
                                            ui.label(RichText::new(&x.type_label).small().color(p.weak));
                                            if !x.place.is_empty() {
                                                ui.add(egui::Label::new(RichText::new(&x.place).small().color(p.weak)).truncate());
                                            }
                                        });
                                        // already here: skip it (default) or import it anyway
                                        if let (true, Some(d)) = (x.conn.is_some(), &x.duplicate_of) {
                                            ui.horizontal(|ui| {
                                                ui.add_space(62.0);
                                                ui.label(RichText::new(tf!("Già presente come «{nome}»:", nome = d)).small().color(p.folder));
                                                egui::ComboBox::from_id_salt(("dbv-dup", &x.project, &x.name))
                                                    .selected_text(if x.import_anyway { t!("Importa comunque") } else { t!("Salta") })
                                                    .width(140.0)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(&mut x.import_anyway, false, t!("Salta"));
                                                        ui.selectable_value(&mut x.import_anyway, true, t!("Importa comunque"));
                                                    });
                                            });
                                        }
                                    }
                                    ui.add_space(4.0);
                                }
                            });
                        });
                    }
                });
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let n = dlg.files.iter().flat_map(|f| f.1.found.iter()).filter(|x| x.selected && x.conn.is_some() && (x.duplicate_of.is_none() || x.import_anyway)).count();
                    if ui.add_enabled(n > 0, egui::Button::new(RichText::new(t!("Importa")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(100.0, 30.0))).clicked() {
                        go = true;
                    }
                    if ui.add(egui::Button::new(t!("Annulla")).min_size(vec2(90.0, 30.0))).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if pick {
                self.pick_dbeaver_file();
            } else if go {
                if let Some(dlg) = self.dbv_import.take() {
                    let parsed: Vec<(String, crate::dbeaver::Parsed)> = dlg.files.into_iter().map(|(f, x)| (f.display().to_string(), x)).collect();
                    let (sum, ids) = crate::dbeaver::apply(&mut self.store, &parsed);
                    self.store.save();
                    let (text, notes) = (sum.text(crate::i18n::lang()), sum.note_lines(crate::i18n::lang()));
                    crate::applog::write(&format!("Importa da DBeaver: {}", sum.text(crate::i18n::Lang::It)));
                    for n in sum.note_lines(crate::i18n::Lang::It) {
                        crate::applog::write(&format!("Importa da DBeaver, da controllare: {n}"));
                    }
                    self.toast(ctx, tf!("Da DBeaver: {riepilogo}", riepilogo = text), sum.imported > 0);
                    if let Some(first) = ids.first() {
                        self.selected = Some((*first, vec![]));
                    }
                    self.dbv_summary = Some((text, notes));
                }
            } else if close {
                self.dbv_import = None;
            }
        }
    }

    pub(super) fn dialog_dbeaver_summary(&mut self, ctx: &egui::Context, p: Palette) {
        if let Some((text, notes)) = self.dbv_summary.clone() {
            let mut close = false;
            egui::Modal::new(egui::Id::new("dbeaver-summary")).show(ctx, |ui| {
                ui.set_width(if notes.is_empty() { 420.0 } else { 560.0 });
                ui.label(RichText::new(t!("Importazione da DBeaver completata")).font(semibold(16.0)));
                ui.add_space(4.0);
                ui.label(RichText::new(&text).font(semibold(14.0)).color(p.text));
                ui.label(RichText::new(t!("Al primo collegamento ti verrà chiesta la password (e il nome utente, se DBeaver non lo aveva in chiaro).")).small().color(p.weak));
                if !notes.is_empty() {
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("⚠").color(p.folder));
                        ui.label(RichText::new(t!("Da controllare")).font(semibold(13.0)).color(p.text));
                    });
                    egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                        for n in &notes {
                            ui.add(egui::Label::new(RichText::new(format!("• {n}")).small().color(p.text)).wrap());
                        }
                    });
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("OK").color(Color32::WHITE)).fill(p.accent).min_size(vec2(80.0, 28.0))).clicked()
                        || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter))
                    {
                        close = true;
                    }
                });
            });
            if close {
                self.dbv_summary = None;
            }
        }
    }

    pub(super) fn dialog_import_data(&mut self, ctx: &egui::Context, p: Palette) {
        // "Importa dati…": preview of the file, then the rows go to the table / collection
        if let Some(im) = &mut self.import {
            let mut close = false;
            let mut go = false;
            let mut reload = false;
            egui::Modal::new(egui::Id::new("import-data")).show(ctx, |ui| {
                ui.set_width(720.0);
                modal_body(ui, 50.0, |ui| {
                    let mongo = im.kind == DriverKind::MongoDb;
                    let title = match (&im.new_coll, mongo) {
                        (Some(_), true) => tf!("Importa in una nuova raccolta di {nome}", nome = im.target),
                        (Some(_), false) => tf!("Importa in una nuova tabella di {nome}", nome = im.target),
                        (None, _) => tf!("Importa dati in {nome}", nome = im.target),
                    };
                    ui.label(RichText::new(title).font(semibold(17.0)));
                    ui.add_space(8.0);
                    egui::Grid::new("import-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                        ui.label(RichText::new("File:").color(p.weak));
                        ui.add(egui::Label::new(im.file.display().to_string()).truncate());
                        ui.end_row();
                        ui.label(RichText::new(t!("Formato:")).color(p.weak));
                        ui.horizontal(|ui| {
                            egui::ComboBox::from_id_salt("import-format").selected_text(tr(im.format.label())).width(280.0).show_ui(ui, |ui| {
                                for f in [db::import::ImportFormat::Csv, db::import::ImportFormat::Json, db::import::ImportFormat::JsonLines] {
                                    if ui.selectable_value(&mut im.format, f, tr(f.label())).changed() {
                                        reload = true;
                                    }
                                }
                            });
                            if im.format == db::import::ImportFormat::Csv && ui.checkbox(&mut im.empty_null, t!("Celle vuote = NULL")).changed() {
                                reload = true;
                            }
                        });
                        ui.end_row();
                        if let Some(name) = &mut im.new_coll {
                            ui.label(RichText::new(if mongo { t!("Nuova raccolta:") } else { t!("Nuova tabella:") }).color(p.weak));
                            ui.add(egui::TextEdit::singleline(name).desired_width(280.0));
                            ui.end_row();
                        }
                    });
                    ui.add_space(8.0);
                    match &im.data {
                        Err(e) => {
                            ui.label(RichText::new(format!("⚠ {e}")).color(p.err));
                        }
                        Ok(d) => {
                            ui.label(RichText::new(tf!("Righe: {righe} · Colonne ({n}): {colonne}", righe = d.rows.len(), n = d.columns.len(), colonne = d.columns.join(", "))).color(p.text));
                            ui.add_space(4.0);
                            // the first rows, as they will be written
                            egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(6).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                egui::ScrollArea::both().id_salt("import-preview").max_height(220.0).show(ui, |ui| {
                                    egui::Grid::new("import-preview-grid").striped(true).spacing([14.0, 4.0]).show(ui, |ui| {
                                        for c in &d.columns {
                                            ui.label(RichText::new(c).font(semibold(12.5)));
                                        }
                                        ui.end_row();
                                        for r in d.rows.iter().take(8) {
                                            for v in r {
                                                match v {
                                                    Some(s) => ui.label(RichText::new(s.chars().take(40).collect::<String>()).size(12.5)),
                                                    None => ui.label(RichText::new("[NULL]").italics().size(12.0).color(p.weak)),
                                                };
                                            }
                                            ui.end_row();
                                        }
                                    });
                                });
                            });
                            let types;
                            let note = if im.kind == DriverKind::MongoDb {
                                t!("Ogni riga diventa un documento. I file JSON mantengono tipi e oggetti annidati.")
                            } else if im.new_coll.is_some() {
                                let t = db::import::guess_types(im.kind, d);
                                types = tf!(
                                    "Verrà creata la tabella con queste colonne: {colonne}. Se una riga non va bene non viene creato niente.",
                                    colonne = d.columns.iter().zip(&t).map(|(c, t)| format!("{c} ({t})")).collect::<Vec<_>>().join(", ")
                                );
                                types.as_str()
                            } else {
                                t!("Le colonne si abbinano per nome (maiuscole e minuscole non contano); quelle che la tabella non ha vengono ignorate. Se una riga non va bene non viene importato niente.")
                            };
                            ui.add_space(4.0);
                            ui.add(egui::Label::new(RichText::new(note).small().color(p.weak)).wrap());
                        }
                    }
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = im.data.as_ref().map(|d| !d.rows.is_empty()).unwrap_or(false) && im.new_coll.as_ref().map(|n| !n.trim().is_empty()).unwrap_or(true);
                    let n = im.data.as_ref().map(|d| d.rows.len()).unwrap_or(0);
                    let label = match n {
                        1 => t!("Importa 1 riga").to_string(),
                        _ => tf!("Importa {n} righe", n = n),
                    };
                    let b = egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(p.accent).min_size(vec2(120.0, 28.0));
                    if ui.add_enabled(ok, b).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if reload {
                im.reload();
            }
            if go {
                if let Some(im) = self.import.take() {
                    if let Ok(data) = im.data {
                        // a new collection / table goes inside `path` (a MongoDB database, or a SQL "tables" folder)
                        let (path, refresh) = match &im.new_coll {
                            Some(name) => {
                                let kind = if im.kind == DriverKind::MongoDb { NodeKind::Collection } else { NodeKind::Table };
                                let mut p = im.path.clone();
                                p.push(Seg::new(kind, name.trim()));
                                (p, im.path.clone())
                            }
                            None => (im.path.clone(), vec![]),
                        };
                        let create = im.new_coll.is_some();
                        let started = match data.rows.len() {
                            1 => t!("Importazione di 1 riga in corso…").to_string(),
                            n => tf!("Importazione di {n} righe in corso…", n = n),
                        };
                        self.toast(ctx, started, true);
                        self.send(ctx, im.conn, Job::Import { path, data, refresh, create });
                    }
                }
            } else if close {
                self.import = None;
            }
        }
    }

    pub(super) fn dialog_conn_export(&mut self, ctx: &egui::Context, p: Palette) {
        // File > Esporta connessioni
        // the snippets created or changed here (the predefined ones are in every Dbnova)
        let custom: Vec<crate::snippets::Snippet> = self.snippets.snippets.iter().filter(|s| !crate::snippets::is_default(s)).cloned().collect();
        if let Some(ConnExport { selected, include_passwords: include, pw1, pw2, error, include_snippets }) = &mut self.conn_export {
            let with_snips = include_snippets.get_or_insert(!custom.is_empty());
            let rows: Vec<(u64, String, String)> = self
                .store
                .connections
                .iter()
                .map(|c| {
                    let place = c.folder.map(|f| self.store.folder_path(f)).unwrap_or_default();
                    let detail = if place.is_empty() { c.driver().label() } else { format!("{} · {place}", c.driver().label()) };
                    (c.id, c.name.clone(), detail)
                })
                .collect();
            selected.retain(|id| rows.iter().any(|r| r.0 == *id));
            let ids: Vec<u64> = rows.iter().map(|r| r.0).filter(|id| selected.contains(id)).collect();
            let n = ids.len();
            let nf = self.store.folders_for(&ids).len();
            let (mut go, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("conn-export")).show(ctx, |ui| {
                ui.set_width(480.0);
                modal_body(ui, 50.0, |ui| {
                    ui.label(RichText::new(t!("Esporta connessioni")).font(semibold(16.0)));
                    ui.label(RichText::new(t!("Scegli quali connessioni mettere nel file .dbnova.")).color(p.weak));
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.small_button(t!("Tutte")).clicked() {
                            selected.extend(rows.iter().map(|r| r.0));
                        }
                        if ui.small_button(t!("Nessuna")).clicked() {
                            selected.clear();
                        }
                        let what = match (n, nf) {
                            (1, 0) => t!("1 connessione selezionata").to_string(),
                            (n, 0) => tf!("{n} connessioni selezionate", n = n),
                            (1, 1) => t!("1 connessione selezionata, con la sua cartella").to_string(),
                            (1, nf) => tf!("1 connessione selezionata, con le sue {cartelle} cartelle", cartelle = nf),
                            (n, 1) => tf!("{n} connessioni selezionate, con la loro cartella", n = n),
                            (n, nf) => tf!("{n} connessioni selezionate, con le loro {cartelle} cartelle", n = n, cartelle = nf),
                        };
                        ui.add(egui::Label::new(RichText::new(what).color(p.weak)).truncate());
                    });
                    egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(6)).inner_margin(6).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().max_height(220.0).auto_shrink([false, true]).show(ui, |ui| {
                            for (id, name, detail) in &rows {
                                let mut on = selected.contains(id);
                                ui.horizontal(|ui| {
                                    if ui.checkbox(&mut on, "").changed() {
                                        if on {
                                            selected.insert(*id);
                                        } else {
                                            selected.remove(id);
                                        }
                                    }
                                    let mut job = egui::text::LayoutJob::default();
                                    job.append(name, 0.0, egui::TextFormat { font_id: FontId::proportional(13.0), color: p.text, ..Default::default() });
                                    job.append(&format!("   {detail}"), 0.0, egui::TextFormat { font_id: FontId::proportional(12.0), color: p.weak, ..Default::default() });
                                    let r = ui.add(egui::Label::new(job).truncate().sense(Sense::click()));
                                    if r.clicked() {
                                        if on {
                                            selected.remove(id);
                                        } else {
                                            selected.insert(*id);
                                        }
                                    }
                                    r.on_hover_text(format!("{name}\n{detail}"));
                                });
                            }
                            if rows.is_empty() {
                                ui.label(RichText::new(t!("Non ci sono connessioni da esportare.")).color(p.weak));
                            }
                        });
                    });
                    ui.add_space(8.0);
                    if !custom.is_empty() {
                        let label = match custom.len() {
                            1 => t!("Includi gli snippet (1 creato o modificato)").to_string(),
                            n => tf!("Includi gli snippet ({n} creati o modificati)", n = n),
                        };
                        ui.checkbox(with_snips, label)
                            .on_hover_text(t!("Gli snippet predefiniti non servono: ci sono già in ogni Dbnova"));
                    }
                    ui.checkbox(include, t!("Includi le password"));
                    if *include {
                        ui.add_space(4.0);
                        ui.add(egui::Label::new(RichText::new(t!("Il file intero sarà cifrato con una password che scegli adesso: senza quella password non si apre.")).color(p.text)).wrap());
                        ui.add(egui::TextEdit::singleline(pw1).password(true).hint_text(t!("password del file (almeno 8 caratteri)")).desired_width(f32::INFINITY));
                        ui.add(egui::TextEdit::singleline(pw2).password(true).hint_text(t!("ripetila")).desired_width(f32::INFINITY));
                        egui::Frame::new().fill(p.folder.gamma_multiply(0.12)).corner_radius(CornerRadius::same(6)).inner_margin(8).show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(
                                egui::Label::new(
                                    RichText::new(t!("Comunica la password a parte, non insieme al file (per esempio a voce o con un altro mezzo): chi ha il file e la password vede le password dei database."))
                                        .color(p.text),
                                )
                                .wrap(),
                            );
                        });
                    } else {
                        ui.add(egui::Label::new(RichText::new(t!("Le password non vengono esportate: chi importa il file le inserirà al primo collegamento.")).color(p.weak)).wrap());
                    }
                    if let Some(e) = error.as_ref() {
                        ui.label(RichText::new(e).color(p.err));
                    }
                });
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Esporta…")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                let check = if !*include {
                    Ok(None)
                } else if pw1.chars().count() < 8 {
                    Err(t!("La password del file deve avere almeno 8 caratteri").to_string())
                } else if pw1 != pw2 {
                    Err(t!("Le due password non coincidono").to_string())
                } else {
                    Ok(Some(pw1.clone()))
                };
                let snips = if *with_snips { custom.clone() } else { Vec::new() };
                match check.and_then(|pw| self.write_conn_export(ctx, &ids, pw, &snips)) {
                    Ok(true) => self.conn_export = None,
                    Ok(false) => {}
                    Err(e) => {
                        if let Some(x) = &mut self.conn_export {
                            x.error = Some(e);
                        }
                    }
                }
            } else if close {
                self.conn_export = None;
            }
        }
    }

    pub(super) fn dialog_conn_import_password(&mut self, ctx: &egui::Context, p: Palette) {
        // an encrypted .dbnova file: its password
        if let Some((name, _, pw, error)) = &mut self.conn_import_pw {
            let (mut go, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("conn-import-pw")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(t!("File protetto da password")).font(semibold(16.0)));
                ui.label(RichText::new(tf!("«{nome}» contiene anche le password: scrivi la password del file.", nome = name)).color(p.weak));
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(pw).password(true).desired_width(f32::INFINITY));
                if !r.has_focus() && pw.is_empty() {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = true;
                }
                if let Some(e) = error.as_ref() {
                    ui.label(RichText::new(e).color(p.err));
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Apri")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                if let Some((name, text, pw, _)) = self.conn_import_pw.take() {
                    self.open_conn_bundle(ctx, name, text, Some(pw));
                }
            } else if close {
                self.conn_import_pw = None;
            }
        }
    }

    pub(super) fn dialog_conn_import(&mut self, ctx: &egui::Context, p: Palette) {
        // the connections found in the file: which to import, and what to do with duplicates
        if let Some((name, bundle, rows)) = &mut self.conn_import {
            let (mut go, mut close) = (false, false);
            let folder_of = |fid: Option<u64>| -> String {
                let mut names = Vec::new();
                let mut cur = fid;
                for _ in 0..=bundle.folders.len() {
                    let Some(f) = cur.and_then(|c| bundle.folders.iter().find(|f| f.id == c)) else { break };
                    names.push(f.name.clone());
                    cur = f.parent;
                }
                names.reverse();
                names.join(" / ")
            };
            egui::Modal::new(egui::Id::new("conn-import")).show(ctx, |ui| {
                ui.set_width(640.0);
                modal_body(ui, 50.0, |ui| {
                    ui.label(RichText::new(t!("Importa connessioni")).font(semibold(16.0)));
                    let what = match (bundle.with_passwords, rows.len()) {
                        (true, 1) => tf!("{nome} · 1 connessione. Il file contiene le password: verranno salvate cifrate.", nome = name),
                        (true, n) => tf!("{nome} · {n} connessioni. Il file contiene le password: verranno salvate cifrate.", nome = name, n = n),
                        (false, 1) => tf!("{nome} · 1 connessione. Il file non contiene password: verranno chieste al primo collegamento.", nome = name),
                        (false, n) => tf!("{nome} · {n} connessioni. Il file non contiene password: verranno chieste al primo collegamento.", nome = name, n = n),
                    };
                    ui.label(RichText::new(what).color(p.weak));
                    if !bundle.snippets.is_empty() {
                        ui.checkbox(&mut self.conn_import_snippets, tf!("Importa anche gli snippet ({n})", n = bundle.snippets.len()))
                            .on_hover_text(t!("Quelli uguali a uno già presente vengono saltati; se l'abbreviazione è già usata ne ricevono un'altra (es. sel2)"));
                    }
                    ui.add_space(4.0);
                    ui.horizontal(|ui| {
                        if ui.small_button(t!("Seleziona tutte")).clicked() {
                            rows.iter_mut().for_each(|r| r.selected = true);
                        }
                        if ui.small_button(t!("Nessuna")).clicked() {
                            rows.iter_mut().for_each(|r| r.selected = false);
                        }
                    });
                    egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(6).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        egui::ScrollArea::vertical().id_salt("conn-import-rows").max_height(320.0).show(ui, |ui| {
                            for (i, r) in rows.iter_mut().enumerate() {
                                ui.horizontal(|ui| {
                                    ui.checkbox(&mut r.selected, "");
                                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(20.0), Sense::hover());
                                    crate::logos::db_icon(ui.painter(), rect, r.conn.driver(), &p, false);
                                    ui.vertical(|ui| {
                                        ui.add(egui::Label::new(RichText::new(&r.conn.name).font(semibold(13.0)).color(p.text)).truncate());
                                        let folder = folder_of(r.conn.folder);
                                        let detail = if folder.is_empty() { r.conn.display_detail() } else { format!("{} · {folder}", r.conn.display_detail()) };
                                        ui.add(egui::Label::new(RichText::new(detail).small().color(p.weak)).truncate());
                                    });
                                    if r.existing.is_some() {
                                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                            let label = match r.action {
                                                crate::transfer::Conflict::Skip => t!("Salta"),
                                                crate::transfer::Conflict::Replace => t!("Sostituisci"),
                                                crate::transfer::Conflict::Rename => t!("Importa con un altro nome"),
                                            };
                                            egui::ComboBox::from_id_salt(("conflict", i)).selected_text(label).width(190.0).show_ui(ui, |ui| {
                                                ui.selectable_value(&mut r.action, crate::transfer::Conflict::Skip, t!("Salta"));
                                                ui.selectable_value(&mut r.action, crate::transfer::Conflict::Replace, t!("Sostituisci"));
                                                ui.selectable_value(&mut r.action, crate::transfer::Conflict::Rename, t!("Importa con un altro nome"));
                                            });
                                            ui.label(RichText::new(t!("esiste già")).small().color(p.folder));
                                        });
                                    }
                                });
                                ui.add_space(2.0);
                            }
                        });
                    });
                });
                ui.add_space(8.0);
                let n = rows.iter().filter(|r| r.selected && !(r.existing.is_some() && r.action == crate::transfer::Conflict::Skip)).count();
                let snips = self.conn_import_snippets && !bundle.snippets.is_empty();
                let label = if n == 0 && snips { t!("Importa gli snippet").to_string() } else { tf!("Importa {n}", n = n) };
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(n > 0 || snips, egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                if let Some((_, bundle, rows)) = self.conn_import.take() {
                    let mut with_pw = Vec::new();
                    let (s, ids) = crate::transfer::apply(&mut self.store, &bundle, &rows, |c| with_pw.push(c.clone()));
                    for c in &with_pw {
                        self.store_password(c);
                    }
                    for id in &ids {
                        // a replaced connection reconnects with its new settings
                        self.disconnect(*id);
                    }
                    self.store.save();
                    crate::applog::write(&format!("Importate connessioni: {} nuove, {} sostituite, {} saltate", s.added, s.replaced, s.skipped));
                    let mut msg = tf!("Connessioni importate: {n} (sostituite: {sostituite}, saltate: {saltate})", n = s.added + s.replaced, sostituite = s.replaced, saltate = s.skipped);
                    if self.conn_import_snippets && !bundle.snippets.is_empty() {
                        let (added, same) = self.snippets.merge(&bundle.snippets);
                        self.snippets.save();
                        crate::applog::write(&format!("Importati snippet: {added} nuovi, {same} saltati"));
                        msg = tf!(
                            "Connessioni importate: {n} (sostituite: {sostituite}, saltate: {saltate}). Snippet importati: {snippet} (già presenti: {presenti})",
                            n = s.added + s.replaced,
                            sostituite = s.replaced,
                            saltate = s.skipped,
                            snippet = added,
                            presenti = same
                        );
                    }
                    self.toast(ctx, msg, true);
                    // the same notice as after the update: imported connections that accept any certificate
                    let insecure: Vec<u64> = ids.iter().copied().filter(|id| self.conn(*id).is_some_and(|c| c.insecure_tls())).collect();
                    if !insecure.is_empty() {
                        self.cert_notice = Some((insecure, true));
                    }
                }
            } else if close {
                self.conn_import = None;
            }
        }
    }
}
