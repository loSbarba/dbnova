use super::*;
use crate::i18n::tr;

impl App {
    pub(super) fn dialog_password(&mut self, ctx: &egui::Context, p: Palette) {
        // a connection whose password isn't saved: asked before connecting (never logged)
        if let Some((id, text, remember, user)) = &mut self.pw_prompt {
            let id = *id;
            let name = self.store.connections.iter().find(|c| c.id == id).map(|c| c.name.clone()).unwrap_or_default();
            let (mut go, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("password-prompt")).show(ctx, |ui| {
                ui.set_width(420.0);
                let title = if user.is_some() { tf!("Accesso a «{nome}»", nome = name) } else { tf!("Password per «{nome}»", nome = name) };
                ui.label(RichText::new(title).font(semibold(16.0)));
                ui.add_space(6.0);
                if let Some(u) = user.as_mut() {
                    ui.label(RichText::new(t!("Importata da DBeaver senza nome utente: indicalo una volta, poi resta salvato.")).small().color(p.weak));
                    let r = ui.add(egui::TextEdit::singleline(u).hint_text(t!("nome utente")).desired_width(f32::INFINITY));
                    if u.is_empty() && !r.has_focus() && ui.memory(|m| m.focused().is_none()) {
                        r.request_focus();
                    }
                }
                let r = ui.add(egui::TextEdit::singleline(text).password(true).hint_text("password").desired_width(f32::INFINITY));
                if !r.has_focus() && text.is_empty() && user.as_ref().is_none_or(|u| !u.is_empty()) && ui.memory(|m| m.focused().is_none()) {
                    r.request_focus();
                }
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    go = true;
                }
                ui.checkbox(remember, tf!("Ricorda la password (in {dove})", dove = tr(crate::secrets::backend_label())));
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Connetti")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                let (pw, keep, new_user) = (std::mem::take(text), *remember, user.take());
                self.pw_prompt = None;
                let mut changed = None;
                let mut user_set = false;
                if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                    c.password = pw;
                    if let Some(u) = new_user {
                        c.user = u.trim().to_string();
                        c.ask_login = false;
                        user_set = true;
                    }
                    if keep {
                        c.save_password = true;
                        changed = Some(c.clone());
                    }
                }
                if let Some(c) = changed {
                    self.store_password(&c);
                    self.store.save();
                } else if user_set {
                    self.store.save();
                }
                self.toggle_expand(ctx, id, vec![], Some(true));
            } else if close {
                self.pw_prompt = None;
            }
        }
    }

    pub(super) fn dialog_ssh_password(&mut self, ctx: &egui::Context, p: Palette) {
        // the SSH tunnel's password or key passphrase, when it isn't saved (never logged)
        let Some((id, text, remember)) = &mut self.ssh_prompt else { return };
        let id = *id;
        let Some(c) = self.store.connections.iter().find(|c| c.id == id) else {
            self.ssh_prompt = None;
            return;
        };
        let (name, label, key) = (c.name.clone(), c.ssh.label(), c.ssh.auth == model::SshAuth::Key);
        let (mut go, mut close) = (false, false);
        egui::Modal::new(egui::Id::new("ssh-password-prompt")).show(ctx, |ui| {
            ui.set_width(440.0);
            let title = if key { tf!("Passphrase della chiave SSH per «{nome}»", nome = name) } else { tf!("Password SSH per «{nome}»", nome = name) };
            ui.label(RichText::new(title).font(semibold(16.0)));
            ui.label(RichText::new(tf!("Tunnel SSH: {indirizzo}", indirizzo = label)).small().color(p.weak));
            ui.add_space(6.0);
            let r = ui.add(egui::TextEdit::singleline(text).password(true).hint_text(if key { "passphrase" } else { t!("password SSH") }).desired_width(f32::INFINITY));
            if !r.has_focus() && text.is_empty() && ui.memory(|m| m.focused().is_none()) {
                r.request_focus();
            }
            if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                go = true;
            }
            ui.checkbox(remember, tf!("Ricorda (in {dove})", dove = tr(crate::secrets::backend_label())));
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Connetti")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    go = true;
                }
                if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    close = true;
                }
            });
        });
        if go {
            let Some((_, secret, keep)) = self.ssh_prompt.take() else { return };
            let mut changed = None;
            if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                c.ssh.secret = secret;
                if keep {
                    c.ssh.save_secret = true;
                    changed = Some(c.clone());
                }
            }
            if let Some(c) = changed {
                self.store_password(&c);
                self.store.save();
            }
            self.toggle_expand(ctx, id, vec![], Some(true));
        } else if close {
            self.ssh_prompt = None;
        }
    }

    pub(super) fn dialog_unlock(&mut self, ctx: &egui::Context, p: Palette) {
        // the password file is protected by a master password (Linux)
        if let Some((then, text, error)) = &mut self.unlock {
            let then = *then;
            let (mut go, mut close) = (false, false);
            egui::Modal::new(egui::Id::new("unlock")).show(ctx, |ui| {
                ui.set_width(420.0);
                ui.label(RichText::new(t!("Password principale")).font(semibold(16.0)));
                ui.label(RichText::new(t!("Le password delle connessioni sono protette: scrivi la password principale per usarle in questa sessione.")).color(p.weak));
                if !self.store.unsaved_pw.is_empty() || !self.store.unsaved_ssh.is_empty() {
                    ui.label(
                        RichText::new(t!("Ci sono password da salvare: finché non la scrivi restano solo in memoria e, se chiudi Dbnova, vanno reinserite."))
                            .small()
                            .color(p.weak),
                    );
                }
                ui.add_space(6.0);
                let r = ui.add(egui::TextEdit::singleline(text).password(true).desired_width(f32::INFINITY));
                if !r.has_focus() && text.is_empty() {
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
                    if ui.add(egui::Button::new(RichText::new(t!("Sblocca")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        go = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                });
            });
            if go {
                match crate::secrets::file_store().unlock(text) {
                    Ok(()) => {
                        self.unlock = None;
                        // passwords that waited in memory (and old ones still in the file) go to the store now
                        let (saved, failed) = self.store.flush_unsaved(|id, pw| crate::secrets::set(id, pw).map_err(|e| e.to_string()), |id, s| crate::secrets::set_ssh(id, s).map_err(|e| e.to_string()));
                        if saved > 0 {
                            crate::applog::write(&format!("Password: {saved} salvate in {} dopo lo sblocco", crate::secrets::backend_label()));
                            self.store.save();
                        }
                        for f in &failed {
                            crate::applog::write(&format!("Password non salvata dopo lo sblocco (resta solo per questa sessione): {f}"));
                        }
                        self.warn_unsaved(failed);
                        if let Some(id) = then {
                            self.toggle_expand(ctx, id, vec![], Some(true));
                        }
                    }
                    Err(e) => {
                        if let Some(u) = &mut self.unlock {
                            u.1.clear();
                            u.2 = Some(e.to_string());
                        }
                    }
                }
            } else if close {
                self.unlock = None;
            }
        }
    }

    pub(super) fn dialog_unsaved_passwords(&mut self, ctx: &egui::Context, p: Palette) {
        // passwords the password store didn't take: they last only until Dbnova is closed
        let Some(list) = &self.pw_warn else { return };
        let mut close = false;
        egui::Modal::new(egui::Id::new("unsaved-passwords")).show(ctx, |ui| {
            ui.set_width(460.0);
            ui.label(RichText::new(if list.len() == 1 { t!("Password non salvata") } else { t!("Password non salvate") }).font(semibold(16.0)));
            ui.add_space(4.0);
            let place = tr(crate::secrets::backend_label());
            ui.label(if list.len() == 1 {
                tf!(
                    "Non è stato possibile salvarla in {dove}. Resta solo finché Dbnova è aperto: al prossimo avvio andrà scritta di nuovo. Per sicurezza le password non vengono mai salvate in chiaro nel file delle impostazioni.",
                    dove = place
                )
            } else {
                tf!(
                    "Non è stato possibile salvarle in {dove}. Restano solo finché Dbnova è aperto: al prossimo avvio andranno scritte di nuovo. Per sicurezza non vengono mai salvate in chiaro nel file delle impostazioni.",
                    dove = place
                )
            });
            ui.add_space(6.0);
            for f in list.iter().take(8) {
                ui.label(RichText::new(f).small().color(p.weak));
            }
            if list.len() > 8 {
                let more = if list.len() == 9 { t!("e un'altra").to_string() } else { tf!("e altre {n}", n = list.len() - 8) };
                ui.label(RichText::new(more).small().color(p.weak));
            }
            ui.add_space(8.0);
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(egui::Button::new(RichText::new("OK").color(Color32::WHITE)).fill(p.accent)).clicked() || ui.input(|i| i.key_pressed(Key::Escape) || i.key_pressed(Key::Enter)) {
                    close = true;
                }
            });
        });
        if close {
            self.pw_warn = None;
        }
    }

    pub(super) fn dialog_master_password(&mut self, ctx: &egui::Context, p: Palette) {
        // set / change / remove the master password (Linux)
        if let Some((a, b, error)) = &mut self.master_dlg {
            let (mut set, mut remove, mut close) = (false, false, false);
            let has = crate::secrets::file_store().has_master();
            egui::Modal::new(egui::Id::new("master")).show(ctx, |ui| {
                ui.set_width(440.0);
                ui.label(RichText::new(if has { t!("Cambia la password principale") } else { t!("Imposta una password principale") }).font(semibold(16.0)));
                ui.label(
                    RichText::new(t!("Proteggerà il file delle password: verrà chiesta una volta a ogni avvio, la prima volta che serve. Se la dimentichi, le password salvate vanno reinserite."))
                        .color(p.weak),
                );
                ui.add_space(6.0);
                ui.add(egui::TextEdit::singleline(a).password(true).hint_text(t!("nuova password principale")).desired_width(f32::INFINITY));
                ui.add(egui::TextEdit::singleline(b).password(true).hint_text(t!("ripetila")).desired_width(f32::INFINITY));
                if let Some(e) = error.as_ref() {
                    ui.label(RichText::new(e).color(p.err));
                }
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add(egui::Button::new(RichText::new(t!("Salva")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                        set = true;
                    }
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                    if has && ui.button(RichText::new(t!("Togli la password principale")).color(p.err)).clicked() {
                        remove = true;
                    }
                });
            });
            let result = if set {
                if a.chars().count() < 8 {
                    Some(Err(t!("Almeno 8 caratteri").to_string()))
                } else if a != b {
                    Some(Err(t!("Le due password non coincidono").to_string()))
                } else {
                    Some(crate::secrets::file_store().set_master(Some(a)).map_err(|e| e.to_string()))
                }
            } else if remove {
                Some(crate::secrets::file_store().set_master(None).map_err(|e| e.to_string()))
            } else {
                None
            };
            match result {
                Some(Ok(())) => {
                    self.master_dlg = None;
                    self.toast(ctx, if remove { t!("Password principale tolta") } else { t!("Password principale salvata") }, true);
                }
                Some(Err(e)) => {
                    if let Some(m) = &mut self.master_dlg {
                        m.2 = Some(e);
                    }
                }
                None if close => self.master_dlg = None,
                None => {}
            }
        }
    }
}
