use super::*;

impl App {
    pub(super) fn dialog_wizard(&mut self, ctx: &egui::Context, p: Palette) -> bool {
        let mut wizard_act = WizardAction::None;
        if let Some(w) = &mut self.wizard {
            wizard_act = wizard::show(ctx, w, &p);
        }
        match wizard_act {
            WizardAction::None => {}
            WizardAction::Cancel => self.wizard = None,
            WizardAction::Test => {
                if let Some(w) = &mut self.wizard {
                    // the same address a real connection would use (URL mode: password put back)
                    let mut cfg = w.cfg.for_connecting();
                    if cfg.kind.is_file() && cfg.file_path.is_empty() {
                        w.test = Some((false, t!("Indica il file del database").into()));
                        w.test_new = true;
                    } else {
                        cfg.id = u64::MAX;
                        w.testing = true;
                        w.test = None;
                        db::test_connection(cfg, self.tx.clone(), ctx.clone());
                    }
                }
            }
            WizardAction::Finish => {
                let Some(w) = self.wizard.as_mut() else { return false };
                let mut cfg = w.cfg.clone();
                if cfg.kind.is_file() && cfg.file_path.trim().is_empty() {
                    w.test = Some((false, t!("Indica il file del database SQLite (Sfoglia… o Crea nuovo…)").into()));
                    w.tab = 0;
                } else {
                    if cfg.name.trim().is_empty() {
                        cfg.name = wizard::default_name(&cfg);
                    }
                    let editing = w.editing;
                    if !editing {
                        cfg.folder = w.folder;
                    }
                    self.wizard = None;
                    // a password written in the address goes to the password store too
                    cfg.take_url_password();
                    if !cfg.user.trim().is_empty() {
                        cfg.ask_login = false;
                    }
                    // "Continua questa volta" accepted while testing: it holds for the connection
                    let plain_once = cfg.plain_once.then(|| cfg.plain_fingerprint());
                    if editing {
                        let id = cfg.id;
                        if let Some(f) = plain_once {
                            self.plain_once.insert(id, f);
                        }
                        self.store_password(&cfg);
                        if let Some(x) = self.store.connections.iter_mut().find(|x| x.id == id) {
                            *x = cfg;
                        }
                        self.store.save();
                        self.reconnect(ctx, id);
                    } else {
                        cfg.id = self.store.next_id;
                        self.store.next_id += 1;
                        let id = cfg.id;
                        if let Some(f) = plain_once {
                            self.plain_once.insert(id, f);
                        }
                        self.store_password(&cfg);
                        self.store.connections.push(cfg);
                        self.store.save();
                        self.selected = Some((id, vec![]));
                        self.toggle_expand(ctx, id, vec![], Some(true));
                    }
                }
            }
        }
        true
    }

    pub(super) fn dialog_confirm_delete(&mut self, ctx: &egui::Context, p: Palette) {
        if let Some(id) = self.confirm_delete {
            let name = self.conn(id).map(|c| c.name.clone()).unwrap_or_default();
            let mut close = false;
            let mut del = false;
            egui::Modal::new(egui::Id::new("confirm-delete")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(t!("Eliminare la connessione?")).font(semibold(16.0)));
                ui.label(RichText::new(tf!("“{nome}” verrà rimossa dall'elenco. I dati nel database non vengono toccati.", nome = name)).color(p.weak));
                ui.add_space(10.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Elimina")).color(Color32::WHITE)).fill(p.err)).clicked() {
                        del = true;
                    }
                    if ui.button(t!("Annulla")).clicked() {
                        close = true;
                    }
                });
            });
            if del {
                self.delete_connection(id);
                self.confirm_delete = None;
            } else if close {
                self.confirm_delete = None;
            }
        }
    }

    pub(super) fn dialog_folder_edit(&mut self, ctx: &egui::Context, p: Palette) {
        // new folder / rename a folder
        if let Some((editing, parent, name)) = &mut self.folder_edit {
            let (editing, parent) = (*editing, *parent);
            let (mut ok, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("folder-edit")).show(ctx, |ui| {
                ui.set_width(380.0);
                let title = if editing.is_some() { t!("Rinomina cartella") } else { t!("Nuova cartella") };
                ui.label(RichText::new(title).font(semibold(16.0)));
                if editing.is_none() {
                    if let Some(pf) = parent {
                        ui.label(RichText::new(tf!("dentro «{nome}»", nome = self.store.folder_path(pf))).color(p.weak));
                    }
                }
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(name).hint_text(t!("nome della cartella")).desired_width(f32::INFINITY));
                if !r.has_focus() && name.is_empty() {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    ok = true;
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let label = if editing.is_some() { t!("Rinomina") } else { t!("Crea") };
                    if ui.add_enabled(!name.trim().is_empty(), egui::Button::new(RichText::new(label).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        ok = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            let name = name.trim().to_string();
            if ok && !name.is_empty() {
                match editing {
                    Some(id) => {
                        if let Some(f) = self.store.folders.iter_mut().find(|f| f.id == id) {
                            f.name = name;
                        }
                    }
                    None => {
                        self.store.new_folder(&name, parent);
                        if let Some(pf) = parent.and_then(|pf| self.store.folders.iter_mut().find(|f| f.id == pf)) {
                            pf.open = true;
                        }
                    }
                }
                self.store.save();
                self.folder_edit = None;
            } else if close {
                self.folder_edit = None;
            }
        }
    }

    pub(super) fn dialog_folder_delete(&mut self, ctx: &egui::Context, p: Palette) {
        // delete a folder: what it holds goes back to the main level
        if let Some(id) = self.folder_delete {
            let name = self.store.folder(id).map(|f| f.name.clone()).unwrap_or_default();
            let conns = self.store.connections.iter().filter(|c| c.folder == Some(id)).count();
            let folders = self.store.folders.iter().filter(|f| f.parent == Some(id)).count();
            let (mut del, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("folder-delete")).show(ctx, |ui| {
                ui.set_width(400.0);
                ui.label(RichText::new(tf!("Eliminare la cartella «{nome}»?", nome = name)).font(semibold(16.0)));
                ui.add_space(4.0);
                let what = match (conns, folders) {
                    (0, 0) => t!("La cartella è vuota.").to_string(),
                    (1, 0) => t!("La connessione che contiene torna al livello principale: non viene eliminata.").to_string(),
                    (0, 1) => t!("La cartella che contiene torna al livello principale: nessuna connessione viene eliminata.").to_string(),
                    _ => tf!("Le connessioni e le cartelle che contiene ({n}) tornano al livello principale: nessuna connessione viene eliminata.", n = conns + folders),
                };
                ui.add(egui::Label::new(RichText::new(what).color(p.weak)).wrap());
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Elimina cartella")).color(Color32::WHITE)).fill(p.err)).clicked() {
                        del = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if del {
                self.store.delete_folder(id);
                self.store.save();
                self.folder_delete = None;
            } else if close {
                self.folder_delete = None;
            }
        }
    }

    pub(super) fn dialog_rename(&mut self, ctx: &egui::Context, p: Palette) {
        // rename a connection
        if let Some((id, name)) = &mut self.rename {
            let id = *id;
            let mut close = false;
            let mut save = false;
            egui::Modal::new(egui::Id::new("rename-conn")).show(ctx, |ui| {
                ui.set_width(380.0);
                ui.label(RichText::new(t!("Rinomina connessione")).font(semibold(16.0)));
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(name).desired_width(f32::INFINITY));
                r.request_focus();
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new("OK").color(Color32::WHITE)).fill(p.accent)).clicked() || ui.input(|i| i.key_pressed(Key::Enter)) {
                        save = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if save {
                let new = name.trim().to_string();
                if !new.is_empty() {
                    if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                        c.name = new;
                    }
                    self.store.save();
                }
                self.rename = None;
            } else if close {
                self.rename = None;
            }
        }
    }
}
