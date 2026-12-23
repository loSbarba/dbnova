use super::*;

impl App {
    /// Applies a choice of the certificate window to the connection (or to the one being edited)
    /// and tries again.
    fn apply_cert_choice(&mut self, ctx: &egui::Context, target: CertFor, change: impl Fn(&mut ConnectionConfig)) {
        match target {
            CertFor::Conn(id) => {
                if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                    change(c);
                }
                self.store.save();
                self.reconnect(ctx, id);
            }
            CertFor::Wizard => {
                if let Some(w) = &mut self.wizard {
                    change(&mut w.cfg);
                    let mut cfg = w.cfg.for_connecting();
                    cfg.id = u64::MAX;
                    w.testing = true;
                    w.test = None;
                    db::test_connection(cfg, self.tx.clone(), ctx.clone());
                }
            }
        }
    }

    /// "Connessione non cifrata": "Se disponibile" towards another computer, and the server
    /// doesn't take an encrypted connection (or someone on the network blocks it). Nothing of the
    /// login was sent: Annulla, Continua questa volta (until Dbnova is closed, while address and
    /// encryption settings stay the same), Continua sempre (SSL "Disattivata" in the connection).
    pub(super) fn plain_dialog(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let Some(d) = &self.plain_dlg else { return };
        #[derive(PartialEq)]
        enum Choice {
            None,
            Cancel,
            Once,
            Always,
        }
        let mut choice = Choice::None;
        egui::Modal::new(egui::Id::new("plain-dialog")).show(ctx, |ui| {
            ui.set_width(560.0);
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Lock, &p, 20.0);
                ui.label(RichText::new(tf!("Connessione non cifrata a «{nome}»", nome = d.name)).font(semibold(17.0)).color(p.text));
            });
            ui.add_space(6.0);
            ui.add(egui::Label::new(RichText::new(t!("Il server non accetta una connessione cifrata: la password viaggerebbe leggibile sulla rete. Continuare in chiaro?")).color(p.text)).wrap());
            ui.add_space(4.0);
            ui.add(
                egui::Label::new(
                    RichText::new(
                        t!("Nome utente e password non sono ancora stati inviati. Succede se il server non ha la cifratura attiva, ma anche se qualcuno sulla rete la sta bloccando per leggere la password: nel dubbio chiedi a chi gestisce il database."),
                    )
                    .small()
                    .color(p.weak),
                )
                .wrap(),
            );
            egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak)).id_salt("plain-details").show(ui, |ui| {
                let raw = crate::db::split_details(&d.error).1.unwrap_or(&d.error).to_string();
                ui.add(egui::Label::new(RichText::new(raw).monospace().size(11.5).color(p.weak)).wrap().selectable(true));
            });
            ui.add_space(8.0);
            ui.horizontal_wrapped(|ui| {
                if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                    choice = Choice::Cancel;
                }
                if ui.button(t!("Continua questa volta")).on_hover_text(t!("Fino alla chiusura di Dbnova; viene chiesto di nuovo se cambiano indirizzo o impostazioni della cifratura")).clicked() {
                    choice = Choice::Once;
                }
                if ui
                    .button(RichText::new(t!("Continua sempre per questa connessione")).color(p.err))
                    .on_hover_text(t!("Imposta la connessione cifrata (SSL) su «Disattivata»: password e dati viaggeranno sempre leggibili"))
                    .clicked()
                {
                    choice = Choice::Always;
                }
            });
        });
        let (target, name) = (d.target, d.name.clone());
        match choice {
            Choice::None => {}
            Choice::Cancel => self.plain_dlg = None,
            Choice::Once => {
                self.plain_dlg = None;
                crate::applog::write(&format!("«{name}»: connessione in chiaro accettata fino alla chiusura (scelta dell'utente)"));
                match target {
                    CertFor::Conn(id) => {
                        if let Some(f) = self.conn(id).map(|c| c.plain_fingerprint()) {
                            self.plain_once.insert(id, f);
                        }
                        self.reconnect(ctx, id);
                    }
                    CertFor::Wizard => self.apply_cert_choice(ctx, target, |c| c.plain_once = true),
                }
            }
            Choice::Always => {
                self.plain_dlg = None;
                crate::applog::write(&format!("«{name}»: cifratura (SSL) impostata su «Disattivata» (scelta dell'utente)"));
                self.toast(ctx, tf!("«{nome}»: connessione cifrata disattivata, password e dati viaggiano leggibili", nome = name), false);
                if let Some(w) = &mut self.wizard {
                    w.ssl_touched = true;
                }
                self.apply_cert_choice(ctx, target, |c| c.ssl_mode = "disable".into());
            }
        }
    }

    /// "Chiave del server SSH": unknown (the person checks the fingerprint and accepts it, then
    /// it is saved in the connection) or changed (blocked: nothing to accept here).
    pub(super) fn ssh_key_dialog(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let Some(d) = &self.ssh_key_dlg else { return };
        let (mut accept, mut close) = (false, false);
        let i = &d.info;
        egui::Modal::new(egui::Id::new("ssh-key-dialog")).show(ctx, |ui| {
            ui.set_width(600.0);
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Lock, &p, 20.0);
                let title = if i.changed.is_some() { t!("La chiave del server SSH è cambiata") } else { t!("Chiave del server SSH sconosciuta") };
                ui.label(RichText::new(title).font(semibold(17.0)).color(if i.changed.is_some() { p.err } else { p.text }));
            });
            ui.add_space(4.0);
            let text = match &i.changed {
                Some(_) => tf!(
                    "Il server SSH {host} di «{nome}» presenta una chiave diversa da quella conosciuta. Può succedere se il server è stato reinstallato, ma anche se qualcuno si sta fingendo il server. La connessione è bloccata e non è stato inviato niente, nemmeno il nome utente.",
                    host = i.host,
                    nome = d.name
                ),
                None => tf!(
                    "È la prima volta che Dbnova si collega al server SSH {host} di «{nome}». Controlla che l'impronta sia quella del server (chiedila a chi lo gestisce, o leggila sul server con ssh-keygen -lf). Non è stato inviato niente, nemmeno la password.",
                    host = i.host,
                    nome = d.name
                ),
            };
            ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
            ui.add_space(6.0);
            egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(8)).inner_margin(10).show(ui, |ui| {
                ui.set_width(ui.available_width());
                egui::Grid::new("ssh-key-grid").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                    ui.label(RichText::new("Server").color(p.weak));
                    ui.label(RichText::new(&i.host).color(p.text));
                    ui.end_row();
                    ui.label(RichText::new(t!("Tipo di chiave")).color(p.weak));
                    ui.label(RichText::new(&i.key_type).color(p.text));
                    ui.end_row();
                    ui.label(RichText::new(t!("Impronta")).color(p.weak));
                    ui.add(egui::Label::new(RichText::new(&i.fingerprint).monospace().color(p.text)).selectable(true));
                    ui.end_row();
                    if let Some(why) = &i.changed {
                        ui.label(RichText::new(t!("Conosciuta")).color(p.weak));
                        ui.add(egui::Label::new(RichText::new(why).small().color(p.text)).wrap().selectable(true));
                        ui.end_row();
                    }
                });
            });
            if i.changed.is_some() {
                ui.add_space(6.0);
                ui.add(
                    egui::Label::new(
                        RichText::new(
                            t!("Se il cambio è previsto, verifica la nuova impronta con chi gestisce il server. Poi: se la chiave vecchia era salvata nella connessione, usa «Dimentica chiave» nella scheda SSH; se è in known_hosts, toglila con ssh-keygen -R."),
                        )
                        .small()
                        .color(p.weak),
                    )
                    .wrap(),
                );
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if i.changed.is_some() {
                    if ui.add(egui::Button::new(RichText::new(t!("Chiudi")).color(Color32::WHITE)).fill(p.accent)).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                } else {
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        close = true;
                    }
                    if ui
                        .add(egui::Button::new(RichText::new(t!("Fidati e connetti")).color(Color32::WHITE)).fill(p.accent))
                        .on_hover_text(t!("Salva l'impronta nella connessione: d'ora in poi un server con un'altra chiave viene bloccato"))
                        .clicked()
                    {
                        accept = true;
                    }
                }
            });
        });
        if accept {
            let Some(d) = self.ssh_key_dlg.take() else { return };
            let (fp, ty) = (d.info.fingerprint.clone(), d.info.key_type.clone());
            crate::applog::write(&format!("«{}»: chiave del server SSH {} accettata ({ty} {fp})", d.name, d.info.host));
            self.apply_cert_choice(ctx, d.target, move |c| {
                c.ssh.host_key = Some(fp.clone());
                c.ssh.host_key_type = ty.clone();
            });
        } else if close {
            self.ssh_key_dlg = None;
        }
    }

    pub(super) fn cert_dialogs(&mut self, ctx: &egui::Context) {
        let p = self.p;
        if let Some(d) = &mut self.cert_dlg {
            #[derive(PartialEq)]
            enum Choice {
                None,
                Cancel,
                Pin,
                CaFile,
                Any,
            }
            let mut choice = Choice::None;
            let i = &d.info;
            egui::Modal::new(egui::Id::new("cert-dialog")).show(ctx, |ui| {
                ui.set_width(620.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Lock, &p, 20.0);
                    ui.label(RichText::new(t!("Certificato del server non verificato")).font(semibold(17.0)));
                });
                ui.add_space(4.0);
                let text = if i.self_signed {
                    tf!("Dbnova non può verificare che «{nome}» ({host}) sia davvero il server giusto: il suo certificato è firmato da sé stesso. Non è stato inviato niente, nemmeno la password.", nome = d.name, host = i.host)
                } else {
                    tf!("Dbnova non può verificare che «{nome}» ({host}) sia davvero il server giusto: il suo certificato non è emesso da un'autorità riconosciuta da questo computer, oppure non è intestato a questo nome. Non è stato inviato niente, nemmeno la password.", nome = d.name, host = i.host)
                };
                ui.add(
                    egui::Label::new(
                        RichText::new(text)
                        .color(p.text),
                    )
                    .wrap(),
                );
                ui.add_space(6.0);
                egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(8)).inner_margin(10).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    egui::Grid::new("cert-grid").num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
                        let row = |ui: &mut Ui, k: &str, v: &str, mono: bool| {
                            ui.label(RichText::new(k).color(p.weak));
                            let t = if v.is_empty() { RichText::new("—").color(p.weak) } else if mono { RichText::new(v).monospace().size(12.0).color(p.text) } else { RichText::new(v).color(p.text) };
                            ui.add(egui::Label::new(t).wrap().selectable(true));
                            ui.end_row();
                        };
                        row(ui, t!("Emesso da:"), &i.issuer, false);
                        row(ui, t!("Intestato a:"), &i.subject, false);
                        row(ui, t!("Nomi validi:"), &i.names.join(", "), false);
                        row(ui, t!("Valido fino al:"), &i.valid_until, false);
                        row(ui, t!("Impronta SHA-256:"), &i.sha256, true);
                    });
                });
                ui.add_space(4.0);
                ui.label(RichText::new(t!("Prima di fidarti, confronta l'impronta con quella che ti dà chi gestisce il database.")).small().color(p.weak));
                if !i.can_pin {
                    ui.add(
                        egui::Label::new(
                            RichText::new(t!("Per questo tipo di connessione Dbnova non può fidarsi di un singolo certificato: puoi indicare il file (PEM) dell'autorità che lo ha emesso."))
                                .small()
                                .color(p.weak),
                        )
                        .wrap(),
                    );
                }
                egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak)).id_salt("cert-details").show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(&d.error).monospace().size(11.5).color(p.weak)).wrap().selectable(true));
                });
                if d.confirm_any {
                    ui.add_space(6.0);
                    egui::Frame::new().fill(p.err.gamma_multiply(0.12)).stroke(Stroke::new(1.0, p.err)).corner_radius(CornerRadius::same(8)).inner_margin(10).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(
                            egui::Label::new(
                                RichText::new(t!("Con questa scelta Dbnova accetta qualsiasi certificato: chi intercetta la rete può fingersi il server e leggere password e dati. Usala solo per prove sul tuo computer (per esempio un database in Docker)."))
                                    .color(p.text),
                            )
                            .wrap(),
                        );
                    });
                }
                ui.add_space(8.0);
                ui.horizontal_wrapped(|ui| {
                    if ui.button(t!("Annulla")).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                        choice = Choice::Cancel;
                    }
                    if i.can_pin && !i.sha256.is_empty() && ui.add(egui::Button::new(RichText::new(t!("Fidati di questo certificato")).color(Color32::WHITE)).fill(p.accent)).on_hover_text(t!("Salva l'impronta nella connessione: d'ora in poi accetta solo questo certificato")).clicked() {
                        choice = Choice::Pin;
                    }
                    if ui.button(t!("Usa un file CA…")).on_hover_text(t!("Il certificato (PEM) dell'autorità che ha emesso quello del server")).clicked() {
                        choice = Choice::CaFile;
                    }
                    let any = if d.confirm_any { t!("Sì, accetta qualsiasi certificato") } else { t!("Accetta qualsiasi certificato (non sicuro)") };
                    if ui.button(RichText::new(any).color(p.err)).clicked() {
                        choice = Choice::Any;
                    }
                });
            });
            let target = d.target;
            match choice {
                Choice::None => {}
                Choice::Cancel => self.cert_dlg = None,
                Choice::Any if !d.confirm_any => d.confirm_any = true,
                Choice::Any => {
                    let name = d.name.clone();
                    self.cert_dlg = None;
                    crate::applog::write(&format!("«{name}»: accetta qualsiasi certificato (scelta dell'utente)"));
                    self.toast(ctx, tf!("«{nome}» accetta qualsiasi certificato: connessione non verificata", nome = name), false);
                    self.apply_cert_choice(ctx, target, |c| {
                        c.trust_server_cert = true;
                        c.cert_sha256 = None;
                    });
                }
                Choice::Pin => {
                    let fp = d.info.sha256.clone();
                    let name = d.name.clone();
                    self.cert_dlg = None;
                    crate::applog::write(&format!("«{name}»: certificato fidato, impronta SHA-256 {fp}"));
                    self.apply_cert_choice(ctx, target, move |c| {
                        c.cert_sha256 = Some(fp.clone());
                        c.trust_server_cert = false;
                    });
                }
                Choice::CaFile => {
                    if let Some(path) = rfd::FileDialog::new().set_title(t!("File CA (PEM)")).add_filter(t!("Certificati"), &["pem", "crt", "cer"]).pick_file() {
                        let path = path.to_string_lossy().to_string();
                        self.cert_dlg = None;
                        self.apply_cert_choice(ctx, target, move |c| {
                            c.ca_file = path.clone();
                            c.trust_server_cert = false;
                        });
                    }
                }
            }
        }

        // once, after the update to 0.6.1: connections made earlier that accept any certificate
        if self.wizard.is_none() && self.cert_dlg.is_none() {
            if let Some((ids, imported)) = self.cert_notice.clone() {
                let mut open: Option<u64> = None;
                let mut close = false;
                egui::Modal::new(egui::Id::new("cert-notice")).show(ctx, |ui| {
                    ui.set_width(560.0);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("⚠").size(18.0).color(p.folder));
                        let title = if ids.len() == 1 { t!("Connessione che accetta qualsiasi certificato") } else { t!("Connessioni che accettano qualsiasi certificato") };
                        ui.label(RichText::new(title).font(semibold(16.0)));
                    });
                    let text = match (imported, ids.len()) {
                        (true, 1) => t!("Questa connessione appena importata accetta qualsiasi certificato: funziona, ma chi intercetta la rete potrebbe fingersi il server. Rivedila quando puoi (scheda Avanzate)."),
                        (true, _) => t!("Queste connessioni appena importate accettano qualsiasi certificato: funzionano, ma chi intercetta la rete potrebbe fingersi il server. Rivedile quando puoi (scheda Avanzate)."),
                        (false, 1) => t!("Da questa versione le nuove connessioni verificano il certificato del server. Questa, creata prima, accetta ancora qualsiasi certificato: continua a funzionare come prima, ma chi intercetta la rete potrebbe fingersi il server. Rivedila quando puoi (scheda Avanzate)."),
                        (false, _) => t!("Da questa versione le nuove connessioni verificano il certificato del server. Queste, create prima, accettano ancora qualsiasi certificato: continuano a funzionare come prima, ma chi intercetta la rete potrebbe fingersi il server. Rivedile quando puoi (scheda Avanzate)."),
                    };
                    ui.add(egui::Label::new(RichText::new(text).color(p.text)).wrap());
                    ui.add_space(6.0);
                    egui::ScrollArea::vertical().max_height(260.0).show(ui, |ui| {
                        for id in &ids {
                            let Some(c) = self.store.connections.iter().find(|c| c.id == *id) else { continue };
                            ui.horizontal(|ui| {
                                let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), Sense::hover());
                                crate::logos::db_icon(ui.painter(), rect, c.driver(), &p, false);
                                ui.label(RichText::new(&c.name).font(semibold(13.0)).color(p.text));
                                ui.label(RichText::new(c.display_detail()).small().color(p.weak));
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    if ui.small_button(t!("Apri e rivedi")).clicked() {
                                        open = Some(*id);
                                    }
                                });
                            });
                        }
                    });
                    ui.add_space(8.0);
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.add(egui::Button::new(RichText::new(t!("Ho capito")).color(Color32::WHITE)).fill(p.accent)).clicked() || ui.input(|i| i.key_pressed(Key::Escape)) {
                            close = true;
                        }
                    });
                });
                if let Some(id) = open {
                    self.fill_password(id);
                    if let Some(c) = self.conn(id).cloned() {
                        let mut w = Wizard::edit(c);
                        w.tab = 1;
                        self.wizard = Some(w);
                    }
                    // the others stay listed for when this one is closed
                    let rest: Vec<u64> = ids.into_iter().filter(|x| *x != id).collect();
                    self.cert_notice = (!rest.is_empty()).then_some((rest, imported));
                } else if close {
                    self.cert_notice = None;
                }
            }
        }
    }
}
