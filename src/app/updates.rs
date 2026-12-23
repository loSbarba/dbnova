use super::*;

/// Where the releases are published (macOS and Linux open it when an update has no package
/// for their system).
const RELEASES_PAGE: &str = "https://github.com/loSbarba/dbnova/releases/latest";

impl App {
    /// Windows downloads and runs the installer by itself (not in the .deb demo).
    fn installs_itself(&self) -> bool {
        cfg!(target_os = "windows") && !self.demo_deb
    }

    /// What macOS and Linux open in the browser: this copy's file (the .deb for a copy installed
    /// from the .deb), None when the release has none.
    fn upd_download(&self, rel: &update::Release) -> Option<update::Download> {
        if self.demo_deb {
            rel.download_among(&[update::DEB_KEY, "linux-x64"])
        } else {
            rel.download_here()
        }
    }

    /// The update button: Windows installs, macOS and Linux download in the browser.
    fn update_label(&self, rel: &update::Release) -> &'static str {
        if self.installs_itself() {
            t!("Aggiorna ora")
        } else if self.upd_download(rel).is_some() {
            t!("Scarica")
        } else {
            t!("Apri pagina download")
        }
    }

    pub(super) fn update_bar(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        let p = self.p;
        let Some(rel) = self.upd_release.clone() else { return };
        ui.horizontal(|ui| {
            ui.label(RichText::new(tf!("Nuova versione disponibile: {versione} (hai la {attuale})", versione = rel.version, attuale = update::CURRENT)).color(p.text));
            // one line only, so the reminder stays thin (the full notes are in the update window)
            if let Some(n) = rel.notes.as_deref().and_then(|n| n.lines().map(str::trim).find(|l| !l.is_empty())) {
                let short: String = n.chars().take(90).collect();
                let more = n.chars().count() > 90 || rel.notes.as_deref().map(|x| x.trim().lines().count() > 1).unwrap_or(false);
                ui.label(RichText::new(if more { format!("{short} …") } else { short }).small().color(p.weak));
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.upd_busy {
                    ui.label(RichText::new(t!("Download in corso…")).small().color(p.weak));
                    ui.spinner();
                } else if ui.button(self.update_label(&rel)).clicked() {
                    self.update_action(ctx, rel.clone());
                }
            });
        });
    }

    /// "Aggiorna ora" on Windows (download, check, install); on macOS and Linux "Scarica" opens
    /// this system's download in the browser, or the releases page when there isn't one.
    fn update_action(&mut self, ctx: &egui::Context, rel: update::Release) {
        #[cfg(target_os = "windows")]
        if self.installs_itself() {
            self.start_update(ctx, rel);
            return;
        }
        let download = self.upd_download(&rel);
        let url = download.as_ref().map(|d| d.url.clone()).unwrap_or_else(|| RELEASES_PAGE.to_string());
        crate::applog::write(&format!("Aggiornamenti: apro {url}"));
        match crate::platform::open(&url) {
            Ok(()) => {
                // the .deb still has to be installed: the window stays (or comes back) with the command
                self.upd_popup = download.is_some_and(|d| d.is_deb());
                self.toast(ctx, t!("Download aperto nel browser"), true);
            }
            Err(e) => self.toast(ctx, e, false),
        }
    }

    #[cfg(target_os = "windows")]
    fn start_update(&mut self, ctx: &egui::Context, rel: update::Release) {
        if !self.upd_busy {
            self.upd_busy = true;
            update::download(rel, self.upd_tx.clone(), ctx.clone());
        }
    }

    /// No other dialog is open, so the update window may appear without covering anything.
    pub(super) fn window_free(&self) -> bool {
        self.wizard.is_none()
            && self.create_db.is_none()
            && self.create_user.is_none()
            && self.import.is_none()
            && self.pw_prompt.is_none()
            && self.ssh_prompt.is_none()
            && self.ssh_key_dlg.is_none()
            && self.folder_edit.is_none()
            && self.folder_delete.is_none()
            && self.conn_export.is_none()
            && self.snip_dlg.is_none()
            && self.conn_import.is_none()
            && self.conn_import_pw.is_none()
            && self.unlock.is_none()
            && self.master_dlg.is_none()
            && self.drop_obj.is_none()
            && self.rename.is_none()
            && !self.prefs_open
            && !self.about_open
            && !self.drivers_open
            && self.confirm_delete.is_none()
            && self.value_view.is_none()
            && self.risk_confirm.is_none()
            && self.dbv_import.is_none()
            && self.dbv_summary.is_none()
            && self.cert_dlg.is_none()
            && self.cert_notice.is_none()
            && self.licenses.is_none()
            && self.diag.is_none()
            && self.ddl_preview.is_none()
            && self.struct_dlg.is_none()
            && self.close_ask.is_none()
            && self.palette.is_none()
    }

    /// "Aggiornamento disponibile": a fixed window in the middle of the screen.
    pub(super) fn update_popup(&mut self, ctx: &egui::Context) {
        let Some(rel) = self.upd_release.clone() else { return };
        if !self.upd_popup || self.check_mode || !self.window_free() {
            return;
        }
        let p = self.p;
        let mut open = true;
        let mut later = false;
        let mut update_now = false;
        egui::Window::new(RichText::new(t!("Aggiornamento disponibile")).font(semibold(15.0)))
            .id(egui::Id::new("update-popup"))
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .movable(false)
            .anchor(egui::Align2::CENTER_CENTER, [0.0, 0.0])
            .default_width(440.0)
            .show(ctx, |ui| {
                ui.set_width(440.0);
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Export, &p, 22.0);
                    ui.label(
                        RichText::new(tf!("Dbnova {versione} è disponibile (hai la {attuale})", versione = rel.version, attuale = update::CURRENT))
                            .font(semibold(14.0))
                            .color(p.text),
                    );
                });
                if let Some(notes) = rel.notes.as_deref().map(str::trim).filter(|n| !n.is_empty()) {
                    ui.add_space(8.0);
                    ui.label(RichText::new(t!("Novità")).small().color(p.weak));
                    egui::Frame::new()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(10)
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            egui::ScrollArea::vertical().max_height(220.0).show(ui, |ui| {
                                ui.add(egui::Label::new(RichText::new(notes).color(p.text)).wrap());
                            });
                        });
                }
                let download = self.upd_download(&rel);
                if let Some(d) = download.as_ref().filter(|d| d.is_deb()) {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(t!("Dopo il download, apri un terminale nella cartella in cui è stato salvato il file (di solito Scaricati) e installalo con:"))
                                .color(p.text),
                        )
                        .wrap(),
                    );
                    ui.add_space(4.0);
                    let cmd = d.apt_command();
                    egui::Frame::new()
                        .fill(p.surface2)
                        .stroke(Stroke::new(1.0, p.border))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            ui.add(egui::Label::new(RichText::new(&cmd).monospace().color(p.text)).wrap());
                        });
                    ui.horizontal(|ui| {
                        ui.label(RichText::new(t!("Ti verrà chiesta la password di amministratore del computer.")).small().color(p.weak));
                        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                            if ui.button(t!("Copia comando")).clicked() {
                                ui.ctx().copy_text(cmd.clone());
                                self.toasts.push(Toast { text: t!("Comando copiato negli appunti").into(), ok: true, born: ui.ctx().input(|i| i.time) });
                            }
                        });
                    });
                }
                if !self.installs_itself() && download.is_none() {
                    ui.add_space(8.0);
                    ui.add(
                        egui::Label::new(
                            RichText::new(t!("In questo aggiornamento non c'è ancora un pacchetto per il tuo sistema: si apre la pagina con tutte le versioni."))
                                .small()
                                .color(p.weak),
                        )
                        .wrap(),
                    );
                }
                ui.add_space(12.0);
                ui.horizontal(|ui| {
                    if self.upd_busy {
                        ui.spinner();
                        ui.label(RichText::new(t!("Download in corso…")).color(p.weak));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let now = egui::Button::new(RichText::new(self.update_label(&rel)).color(Color32::WHITE)).fill(p.accent).min_size(vec2(120.0, 30.0));
                        if ui.add_enabled(!self.upd_busy, now).clicked() {
                            update_now = true;
                        }
                        if ui.add(egui::Button::new(t!("Più tardi")).min_size(vec2(100.0, 30.0))).clicked() {
                            later = true;
                        }
                    });
                });
            });
        if update_now {
            self.update_action(ctx, rel);
        }
        // "Più tardi" and the X do the same: hidden for this session, the banner stays as a reminder
        if later || !open {
            self.upd_popup = false;
        }
    }
}
