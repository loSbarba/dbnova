use super::*;

impl App {
    pub(super) fn dialog_create_db(&mut self, ctx: &egui::Context, p: Palette) {
        // "Crea nuovo database"
        if let Some(cd) = &mut self.create_db {
            let mut close = false;
            let mut create = false;
            let title = match (&cd.kind, &cd.in_db) {
                (DriverKind::MongoDb, Some(d)) => tf!("Crea raccolta in {nome}", nome = d),
                _ => t!("Crea nuovo database").to_string(),
            };
            egui::Modal::new(egui::Id::new("create-db")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new(&title).font(semibold(17.0)));
                ui.add_space(8.0);
                egui::Grid::new("create-db-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    let name_label = if cd.in_db.is_some() { t!("Nome raccolta:") } else { t!("Nome database:") };
                    ui.label(RichText::new(name_label).color(p.weak));
                    let r = ui.add(egui::TextEdit::singleline(&mut cd.name).desired_width(280.0));
                    if cd.name.is_empty() && !r.has_focus() {
                        r.request_focus();
                    }
                    ui.end_row();
                    match cd.kind {
                        DriverKind::MySql => {
                            ui.label(RichText::new(t!("Set di caratteri:")).color(p.weak));
                            egui::ComboBox::from_id_salt("charset").selected_text(cd.charset.clone()).show_ui(ui, |ui| {
                                for c in ["utf8mb4", "utf8mb3", "latin1", "ascii"] {
                                    ui.selectable_value(&mut cd.charset, c.to_string(), c);
                                }
                            });
                            ui.end_row();
                            ui.label(RichText::new(t!("Collation:")).color(p.weak));
                            ui.add(egui::TextEdit::singleline(&mut cd.collation).hint_text(t!("(predefinita)")).desired_width(280.0));
                            ui.end_row();
                        }
                        DriverKind::Postgres => {
                            ui.label(RichText::new(t!("Proprietario:")).color(p.weak));
                            ui.add(egui::TextEdit::singleline(&mut cd.owner).hint_text(t!("(l'utente della connessione)")).desired_width(280.0));
                            ui.end_row();
                            ui.label(RichText::new(t!("Codifica:")).color(p.weak));
                            let label = |e: &str| if e.is_empty() { t!("predefinita").to_string() } else { e.to_string() };
                            egui::ComboBox::from_id_salt("encoding").selected_text(label(&cd.encoding)).show_ui(ui, |ui| {
                                for e in ["", "UTF8", "LATIN1", "SQL_ASCII"] {
                                    ui.selectable_value(&mut cd.encoding, e.to_string(), label(e));
                                }
                            });
                            ui.end_row();
                        }
                        DriverKind::MongoDb if cd.in_db.is_none() => {
                            ui.label(RichText::new(t!("Prima raccolta:")).color(p.weak));
                            ui.add(egui::TextEdit::singleline(&mut cd.collection).desired_width(280.0));
                            ui.end_row();
                        }
                        _ => {}
                    }
                });
                if cd.kind == DriverKind::MongoDb && cd.in_db.is_none() {
                    ui.label(RichText::new(t!("In MongoDB un database esiste quando contiene almeno una raccolta.")).small().color(p.weak));
                }
                ui.add_space(8.0);
                ui.label(RichText::new(t!("Verrà eseguito:")).small().color(p.weak));
                egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(cd.sql()).monospace().size(12.5)).wrap());
                });
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = cd.valid();
                    if ui.add_enabled(ok, egui::Button::new(RichText::new(t!("Crea")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(90.0, 28.0))).clicked()
                        || (ok && ui.input(|i| i.key_pressed(Key::Enter)))
                    {
                        create = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if create {
                let done = match (&cd.kind, &cd.in_db) {
                    (DriverKind::MongoDb, Some(d)) => tf!("Raccolta {nome} creata in {database}", nome = cd.name.trim(), database = d),
                    _ => tf!("Database {nome} creato", nome = cd.name.trim()),
                };
                let (conn, sql, refresh) = (cd.conn, cd.sql(), cd.refresh.clone());
                self.create_db = None;
                self.send(ctx, conn, Job::Admin { sql, refresh, done });
            } else if close {
                self.create_db = None;
            }
        }
    }

    pub(super) fn dialog_create_user(&mut self, ctx: &egui::Context, p: Palette) {
        // "Crea nuovo utente"
        if let Some(cu) = &mut self.create_user {
            let mut close = false;
            let mut create = false;
            egui::Modal::new(egui::Id::new("create-user")).show(ctx, |ui| {
                ui.set_width(460.0);
                ui.label(RichText::new(t!("Crea nuovo utente")).font(semibold(17.0)));
                ui.add_space(8.0);
                egui::Grid::new("create-user-grid").num_columns(2).spacing([12.0, 8.0]).show(ui, |ui| {
                    ui.label(RichText::new(t!("Nome utente:")).color(p.weak));
                    let r = ui.add(egui::TextEdit::singleline(&mut cu.name).desired_width(280.0));
                    if cu.name.is_empty() && cu.password.is_empty() && !r.has_focus() {
                        r.request_focus();
                    }
                    ui.end_row();
                    ui.label(RichText::new("Password:").color(p.weak));
                    ui.add(egui::TextEdit::singleline(&mut cu.password).password(true).desired_width(280.0));
                    ui.end_row();
                    match cu.kind {
                        DriverKind::MySql => {
                            ui.label(RichText::new(t!("Può collegarsi da:")).color(p.weak));
                            ui.add(egui::TextEdit::singleline(&mut cu.host).hint_text(t!("% = da qualsiasi computer")).desired_width(280.0));
                            ui.end_row();
                        }
                        DriverKind::Postgres => {
                            ui.label("");
                            ui.checkbox(&mut cu.create_db, t!("Può creare database"));
                            ui.end_row();
                        }
                        _ => {}
                    }
                });
                if cu.kind == DriverKind::MySql {
                    ui.label(RichText::new(t!("Per dargli accesso a un database, poi: GRANT ALL ON nome_db.* TO 'user'@'%'")).small().color(p.weak));
                }
                ui.add_space(8.0);
                ui.label(RichText::new(t!("Verrà eseguito:")).small().color(p.weak));
                egui::Frame::new().fill(p.surface2).corner_radius(CornerRadius::same(6)).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(cu.sql(true, (0, 0, 0))).monospace().size(12.5)).wrap());
                });
                if cu.kind == DriverKind::Postgres {
                    ui.label(RichText::new(t!("La password parte già cifrata (SCRAM-SHA-256; md5 per PostgreSQL 9): non compare nei log del server.")).small().color(p.weak));
                }
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = cu.valid();
                    if ui.add_enabled(ok, egui::Button::new(RichText::new(t!("Crea")).color(Color32::WHITE)).fill(p.accent).min_size(vec2(90.0, 28.0))).clicked() {
                        create = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if create {
                let (conn, kind) = (cu.conn, cu.kind);
                let Some(cu) = self.create_user.take() else { return };
                // PostgreSQL: the verifier depends on the server's version (SCRAM from 10)
                let version = self.dialect_of(conn, kind).version;
                let done = tf!("Utente {nome} creato", nome = cu.name.trim());
                let (sql, refresh) = (cu.sql(false, version), cu.refresh.clone());
                self.send(ctx, conn, Job::Admin { sql, refresh, done });
            } else if close {
                self.create_user = None;
            }
        }
    }

    pub(super) fn dialog_drop_obj(&mut self, ctx: &egui::Context, p: Palette) {
        // drop a database / collection: the name has to be typed
        if let Some(dr) = &mut self.drop_obj {
            let mut close = false;
            let mut go = false;
            egui::Modal::new(egui::Id::new("drop-obj")).show(ctx, |ui| {
                ui.set_width(440.0);
                let title = match dr.what {
                    "raccolta" => tf!("Eliminare la raccolta {nome}?", nome = dr.name), // i18n:ok, a key
                    "user" => tf!("Eliminare l'utente {nome}?", nome = dr.name),
                    _ => tf!("Eliminare il database {nome}?", nome = dr.name),
                };
                ui.label(RichText::new(title).font(semibold(17.0)));
                ui.add_space(4.0);
                let warn = if dr.what == "user" {
                    t!("L'utente non potrà più collegarsi e perderà i suoi permessi. Non si può annullare.")
                } else {
                    t!("Tutti i dati che contiene verranno cancellati definitivamente. Non si può annullare.")
                };
                ui.label(RichText::new(warn).color(p.err));
                ui.label(RichText::new(&dr.sql).monospace().small().color(p.weak));
                ui.add_space(8.0);
                ui.label(RichText::new(tf!("Per confermare scrivi il nome: {nome}", nome = dr.name)).color(p.weak));
                ui.add(egui::TextEdit::singleline(&mut dr.typed).desired_width(f32::INFINITY));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let ok = dr.typed.trim() == dr.name;
                    if ui.add_enabled(ok, egui::Button::new(RichText::new(t!("Elimina")).color(Color32::WHITE)).fill(p.err)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                let done = match dr.what {
                    "raccolta" => tf!("Raccolta {nome} eliminata", nome = dr.name), // i18n:ok, a key
                    "user" => tf!("Utente {nome} eliminato", nome = dr.name),
                    _ => tf!("Database {nome} eliminato", nome = dr.name),
                };
                let (conn, sql, refresh) = (dr.conn, dr.sql.clone(), dr.refresh.clone());
                // close the tabs showing what is being dropped
                let name = dr.name.clone();
                self.tabs.retain(|t| !(t.conn == Some(conn) && matches!(&t.kind, TabKind::Data { path } if path.iter().any(|s| s.name == name && matches!(s.kind, NodeKind::Database | NodeKind::Collection)))));
                self.active_tab = self.active_tab.min(self.tabs.len().saturating_sub(1));
                self.drop_obj = None;
                self.send(ctx, conn, Job::Admin { sql, refresh, done });
            } else if close {
                self.drop_obj = None;
            }
        }
    }

    pub(super) fn dialog_risk_confirm(&mut self, ctx: &egui::Context, p: Palette) {
        // risky statements, or writes on production: asked before they are sent
        if let Some(rc) = &self.risk_confirm {
            let (mut go, mut cancel) = (false, false);
            egui::Modal::new(egui::Id::new("risk-confirm")).show(ctx, |ui| {
                ui.set_width(600.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Lock, &p, 20.0);
                    ui.label(RichText::new(t!("Confermi l'esecuzione?")).font(semibold(17.0)));
                });
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new(t!("Connessione:")).color(p.weak));
                    ui.add(egui::Label::new(RichText::new(&rc.conn_name).font(semibold(13.5)).color(p.text)).truncate());
                    if let Some(col) = rc.color {
                        env_pill(ui, col, rc.env.unwrap_or(""));
                    }
                });
                let n = rc.items.len();
                let lead = if n == 1 { t!("Questa istruzione modifica il database:").to_string() } else { tf!("Queste {n} istruzioni modificano il database:", n = n) };
                ui.label(RichText::new(lead).color(p.text));
                ui.add_space(4.0);
                egui::ScrollArea::vertical().max_height(300.0).auto_shrink([false, true]).show(ui, |ui| {
                    for f in &rc.items {
                        let danger = matches!(f.risk, crate::guard::Risk::NoWhere | crate::guard::Risk::Destroy);
                        egui::Frame::new()
                            .fill(if danger { p.err.gamma_multiply(0.10) } else { p.surface2 })
                            .stroke(Stroke::new(1.0, if danger { p.err } else { p.border }))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(10)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let shown: String = f.text.chars().take(1200).collect();
                                ui.add(egui::Label::new(RichText::new(shown).monospace().size(12.5).color(p.text)).wrap());
                                if !f.why.is_empty() {
                                    ui.label(RichText::new(&f.why).small().color(if danger { p.err } else { p.weak }));
                                }
                            });
                        ui.add_space(4.0);
                    }
                });
                ui.add_space(6.0);
                ui.label(RichText::new(t!("Le conferme si possono disattivare in Finestra › Preferenze.")).small().color(p.weak));
                ui.add_space(6.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    // the same strong red in both themes, so the white text reads well
                    let red = Color32::from_rgb(200, 30, 30);
                    if ui.add(egui::Button::new(RichText::new(t!("Esegui comunque")).color(Color32::WHITE)).fill(red).min_size(vec2(130.0, 30.0))).clicked() {
                        go = true;
                    }
                    if ui.add(egui::Button::new(t!("Annulla")).min_size(vec2(90.0, 30.0))).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        cancel = true;
                    }
                });
            });
            if go {
                if let Some(rc) = self.risk_confirm.take() {
                    match rc.then {
                        Pending::Run { tab, text } => {
                            if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                                self.run_text(ctx, i, text, true);
                            }
                        }
                        Pending::Save { tab } => {
                            if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                                self.save_edits_now(ctx, i);
                            }
                        }
                        Pending::Doc { tab, op } => {
                            if let Some(i) = self.tabs.iter().position(|t| t.id == tab) {
                                self.write_doc_now(ctx, i, op);
                            }
                        }
                    }
                }
            } else if cancel {
                self.risk_confirm = None;
                self.toast(ctx, t!("Esecuzione annullata: niente è stato inviato al database"), true);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The word for the server's default never gets into the statement.
    #[test]
    fn the_default_encoding_is_not_written() {
        let mut cd = CreateDb {
            conn: 1,
            kind: DriverKind::Postgres,
            refresh: vec![],
            in_db: None,
            name: "vendite".into(),
            charset: String::new(),
            collation: String::new(),
            owner: String::new(),
            encoding: String::new(),
            collection: String::new(),
        };
        assert_eq!(cd.sql(), "CREATE DATABASE \"vendite\"");
        cd.encoding = "UTF8".into();
        assert_eq!(cd.sql(), "CREATE DATABASE \"vendite\" TEMPLATE template0 ENCODING 'UTF8'");
    }
}
