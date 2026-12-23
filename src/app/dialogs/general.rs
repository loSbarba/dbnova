use super::*;
use crate::i18n::tr;

impl App {
    /// "Licenze di terze parti": a search, the components found, and the chosen text (selectable).
    pub(super) fn licenses_window(&mut self, ctx: &egui::Context) {
        let p = self.p;
        let Some(dlg) = &mut self.licenses else { return };
        let mut open = true;
        let all = crate::licenses::sections();
        let id = egui::Id::unique("Licenze di terze parti"); // i18n:ok, an id
        egui::Window::new(t!("Licenze di terze parti")).id(id).open(&mut open).default_size([980.0, 620.0]).collapsible(false).show(ctx, |ui| {
            ui.label(
                RichText::new(t!("Dbnova include componenti di altri autori. Le loro licenze chiedono di distribuirne il testo insieme al programma: eccolo."))
                    .color(p.weak),
            );
            ui.horizontal(|ui| {
                icons::icon(ui, Icon::Search, &p, 16.0);
                ui.add(egui::TextEdit::singleline(&mut dlg.search).hint_text(t!("Cerca un componente o una parola (es. ring, MIT, Apache)")).desired_width(380.0));
                ui.label(RichText::new(tf!("{n} di {totale}", n = dlg.found.len(), totale = all.len())).small().color(p.weak));
            });
            if dlg.search != dlg.last {
                dlg.found = crate::licenses::find(&dlg.search);
                dlg.last = dlg.search.clone();
                if !dlg.found.contains(&dlg.selected) {
                    dlg.selected = dlg.found.first().copied().unwrap_or(0);
                }
            }
            ui.add_space(4.0);
            let h = ui.available_height().max(300.0);
            ui.horizontal_top(|ui| {
                egui::Frame::new().stroke(Stroke::new(1.0, p.border)).corner_radius(CornerRadius::same(6)).inner_margin(4).show(ui, |ui| {
                    ui.set_width(330.0);
                    egui::ScrollArea::vertical().id_salt("lic-list").max_height(h - 12.0).auto_shrink([false, false]).show(ui, |ui| {
                        ui.vertical(|ui| {
                            ui.set_width(320.0);
                            for &i in &dlg.found {
                                let s = &all[i];
                                let b = egui::Button::selectable(dlg.selected == i, RichText::new(&s.title).small()).truncate();
                                let r = ui.add_sized([320.0, 22.0], b);
                                if r.on_hover_text(&s.title).clicked() {
                                    dlg.selected = i;
                                }
                            }
                            if dlg.found.is_empty() {
                                ui.label(RichText::new(t!("Nessun componente trovato")).color(p.weak));
                            }
                        });
                    });
                });
                ui.vertical(|ui| {
                    if let Some(s) = all.get(dlg.selected).filter(|_| !dlg.found.is_empty()) {
                        ui.horizontal(|ui| {
                            ui.add(egui::Label::new(RichText::new(&s.title).font(semibold(13.5)).color(p.text)).truncate());
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button(t!("Copia")).clicked() {
                                    ui.ctx().copy_text(s.text.to_string());
                                }
                            });
                        });
                        egui::ScrollArea::vertical().id_salt(("lic-text", dlg.selected)).max_height(h - 40.0).auto_shrink([false, false]).show(ui, |ui| {
                            let mut text: &str = s.text;
                            ui.add(egui::TextEdit::multiline(&mut text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
                        });
                    }
                });
            });
        });
        if !open {
            self.licenses = None;
        }
    }

    /// Aiuto > Copia diagnostica: makes the text now (it doesn't change while the window is open).
    pub(in crate::app) fn open_diagnostics(&mut self, ctx: &egui::Context) {
        let screen = crate::diagnostics::Screen {
            pixels_per_point: ctx.pixels_per_point(),
            native_pixels_per_point: ctx.input(|i| i.viewport().native_pixels_per_point),
            zoom: ctx.zoom_factor(),
            size: ctx.content_rect().size().into(),
            theme: self.store.theme.clone(),
            dark: ctx.theme() == egui::Theme::Dark,
        };
        let text = crate::diagnostics::build(&self.store, self.gfx.as_ref(), &screen, &crate::diagnostics::read_log());
        self.diag = Some(DiagDlg { text, note: None });
    }

    /// "Copia diagnostica": the text to read before sending it, copy and save.
    pub(super) fn dialog_diagnostics(&mut self, ctx: &egui::Context, p: Palette) {
        let Some(dlg) = &mut self.diag else { return };
        let mut open = true;
        let id = egui::Id::unique("Copia diagnostica"); // i18n:ok, an id
        egui::Window::new(t!("Copia diagnostica")).id(id).open(&mut open).default_size([760.0, 560.0]).collapsible(false).show(ctx, |ui| {
            ui.add(
                egui::Label::new(
                    RichText::new(
                        t!("Informazioni sul programma, sul sistema e le ultime righe del log, da inviare a chi ti aiuta. Non contengono password, chiavi né query; nomi di connessioni, utenti, host e cartelle personali sono sostituiti (<utente>, <host-1>…)."),
                    )
                    .color(p.weak),
                )
                .wrap(),
            );
            ui.add_space(6.0);
            ui.horizontal(|ui| {
                if ui.add(egui::Button::new(RichText::new(t!("Copia negli appunti")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    ui.ctx().copy_text(dlg.text.clone());
                    dlg.note = Some((t!("Copiata negli appunti").into(), true));
                }
                if ui.button(t!("Salva su file…")).clicked() {
                    let dir = dirs::document_dir().or_else(dirs::home_dir).unwrap_or_default();
                    let chosen = rfd::FileDialog::new()
                        .set_title(t!("Salva diagnostica"))
                        .add_filter(t!("Testo"), &["txt"])
                        .set_directory(dir)
                        .set_file_name(crate::diagnostics::file_name())
                        .save_file();
                    if let Some(path) = chosen {
                        dlg.note = Some(match std::fs::write(&path, &dlg.text) {
                            Ok(()) => (tf!("Salvata in {file}", file = path.display()), true),
                            Err(e) => (tf!("Non salvata: {errore}", errore = e), false),
                        });
                    }
                }
                if let Some((text, ok)) = &dlg.note {
                    ui.label(RichText::new(text).small().color(if *ok { p.ok } else { p.err }));
                }
            });
            ui.add_space(4.0);
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                let mut text: &str = &dlg.text;
                ui.add(egui::TextEdit::multiline(&mut text).font(egui::TextStyle::Monospace).desired_width(f32::INFINITY));
            });
        });
        if !open {
            self.diag = None;
        }
    }

    pub(super) fn dialog_value(&mut self, ctx: &egui::Context, p: Palette) {
        if let Some((col, val)) = self.value_view.clone() {
            let mut open = true;
            let id = egui::Id::unique(format!("Valore — {col}")); // i18n:ok, an id
            egui::Window::new(tf!("Valore — {colonna}", colonna = col)).id(id).open(&mut open).default_size([520.0, 360.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    if ui.button(t!("Copia")).clicked() {
                        ui.ctx().copy_text(val.clone());
                    }
                    let n = val.chars().count();
                    ui.label(RichText::new(if n == 1 { t!("1 carattere").to_string() } else { tf!("{n} caratteri", n = n) }).color(p.weak));
                });
                egui::ScrollArea::both().show(ui, |ui| {
                    let mut v = val.clone();
                    ui.add(egui::TextEdit::multiline(&mut v).code_editor().desired_width(f32::INFINITY));
                });
            });
            if !open {
                self.value_view = None;
            }
        }
    }

    pub(super) fn dialog_about(&mut self, ctx: &egui::Context, p: Palette) {
        /// The code signing policy (signing, roles, privacy), in the public repository.
        const CODE_SIGNING_URL: &str = "https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.md";
        const CODE_SIGNING_URL_EN: &str = "https://github.com/loSbarba/dbnova/blob/main/CODE_SIGNING.en.md";
        if self.about_open {
            let mut open = true;
            let mut check = false;
            let id = egui::Id::unique("Informazioni"); // i18n:ok, an id
            egui::Window::new(t!("Informazioni")).id(id).open(&mut open).collapsible(false).resizable(false).anchor(egui::Align2::CENTER_CENTER, vec2(0.0, -40.0)).show(ctx, |ui| {
                ui.set_width(470.0);
                ui.label(RichText::new(&self.title).font(semibold(18.0)));
                ui.label(t!("Un solo client per tutti i tuoi database, SQL e NoSQL."));
                ui.add_space(12.0);
                // the supported databases: small logos in a row, the name under each
                const SUPPORTED: &[(&str, &str, &str)] = &[
                    ("sqlite", "SQLite", tn!("SQLite (file locale)")),
                    ("postgres", "PostgreSQL", tn!("PostgreSQL e database compatibili")),
                    ("mysql", "MySQL", "MySQL"),
                    ("mariadb", "MariaDB", "MariaDB"),
                    ("sqlserver", "SQL Server", "Microsoft SQL Server"),
                    ("mongodb", "MongoDB", tn!("MongoDB 2.6 e successivi")),
                ];
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    for (id, name, tip) in SUPPORTED {
                        let (rect, resp) = ui.allocate_exact_size(vec2(72.0, 62.0), Sense::hover());
                        let icon = egui::Rect::from_center_size(egui::pos2(rect.center().x, rect.top() + 18.0), Vec2::splat(32.0));
                        crate::logos::db_icon(ui.painter(), icon, model::driver(id), &p, false);
                        ui.painter().text(egui::pos2(rect.center().x, rect.bottom() - 9.0), egui::Align2::CENTER_CENTER, *name, FontId::proportional(11.5), p.text);
                        resp.on_hover_text(tr(tip));
                    }
                });
                ui.add_space(10.0);
                ui.add(
                    egui::Label::new(RichText::new(t!("I loghi dei database appartengono ai rispettivi proprietari e sono usati solo per indicare i database supportati.")).color(p.weak).small())
                        .wrap(),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button(t!("Apri cartella impostazioni")).on_hover_text(model::app_dir().display().to_string()).clicked() {
                        let d = model::app_dir();
                        let _ = std::fs::create_dir_all(&d);
                        if let Err(e) = crate::platform::open(&d.to_string_lossy()) {
                            crate::applog::write(&format!("Cartella impostazioni non aperta: {e}"));
                        }
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui.link("Code signing policy").on_hover_text(t!("Come vengono firmati i file di Dbnova, chi li approva e quali dati escono dal computer")).clicked() {
                            if let Err(e) = crate::platform::open(if crate::i18n::lang() == crate::i18n::Lang::En { CODE_SIGNING_URL_EN } else { CODE_SIGNING_URL }) {
                                crate::applog::write(&format!("Pagina Code signing policy non aperta: {e}"));
                            }
                        }
                    });
                });
                ui.add_space(8.0);
                ui.separator();
                ui.horizontal(|ui| {
                    if ui.button(t!("Cerca aggiornamenti")).clicked() {
                        check = true;
                    }
                    if ui.button(t!("Licenze di terze parti")).on_hover_text(t!("I testi delle licenze dei componenti inclusi nel programma")).clicked() {
                        self.licenses = Some(LicensesDlg { search: String::new(), found: crate::licenses::find(""), last: String::new(), selected: 0 });
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.label(RichText::new(tf!("versione {versione}", versione = update::CURRENT)).small().color(p.weak));
                    });
                });
            });
            if check {
                update::check(self.upd_tx.clone(), ctx.clone(), true);
            }
            if !open {
                self.about_open = false;
            }
        }
    }

    pub(super) fn dialog_preferences(&mut self, ctx: &egui::Context, p: Palette) {
        if self.prefs_open {
            let mut open = true;
            let mut theme_change: Option<&'static str> = None;
            let mut language_change: Option<&'static str> = None;
            // as tall as the app window allows (with a margin): the title and its X always show and
            // the section scrolls; the sections are listed on the left
            let room = theme::window_room(ctx);
            let size = vec2(room.x.min(760.0), (room.y - 94.0).clamp(160.0, 460.0));
            egui::Window::new(t!("Preferenze"))
                // the same window in every language: it stays where it is when the language changes
                .id(egui::Id::unique("Preferenze")) // i18n:ok, an id
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .default_pos(ctx.content_rect().center())
                .pivot(egui::Align2::CENTER_CENTER)
                .fixed_size(size)
                .show(ctx, |ui| {
                    ui.horizontal_top(|ui| {
                        ui.vertical(|ui| {
                            ui.set_width(150.0);
                            for (i, (_, name)) in PREF_SECTIONS.iter().enumerate() {
                                let sel = self.prefs_section == i;
                                let (rect, resp) = ui.allocate_exact_size(vec2(150.0, 28.0), Sense::click());
                                if sel {
                                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.accent_soft);
                                } else if resp.hovered() {
                                    ui.painter().rect_filled(rect, CornerRadius::same(7), p.hover);
                                }
                                ui.painter().text(
                                    rect.left_center() + vec2(10.0, 0.0),
                                    egui::Align2::LEFT_CENTER,
                                    name(),
                                    if sel { semibold(13.5) } else { FontId::proportional(13.5) },
                                    if sel { p.accent } else { p.text },
                                );
                                if resp.clicked() {
                                    self.prefs_section = i;
                                }
                            }
                        });
                        let (line, _) = ui.allocate_exact_size(vec2(9.0, size.y), Sense::hover());
                        ui.painter().line_segment([line.center_top(), line.center_bottom()], Stroke::new(1.0, p.border));
                        ui.vertical(|ui| {
                            egui::ScrollArea::vertical().id_salt(("prefs", self.prefs_section)).max_height(size.y).auto_shrink([false, false]).show(ui, |ui| match self.prefs_section {
                                0 => {
                                    ui.label(RichText::new(t!("Generale")).font(semibold(13.5)));
                                    ui.horizontal(|ui| {
                                        ui.label(t!("Righe caricate per tabella / query:"));
                                        if ui.add(egui::DragValue::new(&mut self.store.max_rows).range(10..=100_000)).changed() {
                                            self.store.save();
                                        }
                                        if ui.small_button(t!("Predefinito (200)")).clicked() {
                                            self.store.max_rows = model::DEFAULT_MAX_ROWS;
                                            self.store.save();
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        // in both languages: who can't read this one finds it anyway
                                        ui.label("Lingua / Language:"); // i18n:ok
                                        for (value, label) in crate::i18n::SETTINGS {
                                            if ui.radio(self.store.language == *value, crate::i18n::tr(label)).clicked() {
                                                language_change = Some(value);
                                            }
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(t!("Tema:"));
                                        for (mode, label) in THEMES {
                                            if ui.radio(self.store.theme == *mode, crate::i18n::tr(label)).clicked() {
                                                theme_change = Some(mode);
                                            }
                                        }
                                    });
                                    if self.store.theme == "auto" {
                                        let now = match ctx.system_theme() {
                                            Some(egui::Theme::Dark) => t!("Cambia da solo quando cambia il tema del sistema (il sistema ora usa il tema scuro)."),
                                            Some(egui::Theme::Light) => t!("Cambia da solo quando cambia il tema del sistema (il sistema ora usa il tema chiaro)."),
                                            None => t!("Cambia da solo quando cambia il tema del sistema (il sistema non indica il suo tema: viene usato lo scuro)."),
                                        };
                                        ui.label(RichText::new(now).small().color(p.weak));
                                    }
                                    ui.horizontal(|ui| {
                                        ui.label(t!("Limite di tempo per le query:"));
                                        if ui.add(egui::DragValue::new(&mut self.store.query_timeout_secs).range(0..=86_400).suffix(" s")).changed() {
                                            self.store.save();
                                        }
                                        ui.label(RichText::new(t!("0 = nessun limite · ogni connessione può averne uno suo")).small().color(p.weak));
                                    });
                                    if ui
                                        .checkbox(&mut self.store.keepalive, t!("Controlla le connessioni aperte ogni 45 secondi"))
                                        .on_hover_text(t!("Una piccola richiesta alle connessioni inattive: se il database si è spento te ne accorgi subito, e alla prossima azione Dbnova si ricollega da solo"))
                                        .changed()
                                    {
                                        self.store.save();
                                    }
                                    if ui
                                        .checkbox(&mut self.store.check_updates, t!("Controlla gli aggiornamenti all'avvio"))
                                        .on_hover_text(t!("A ogni avvio Dbnova legge da github.com se c'è una versione nuova, senza inviare dati sulle connessioni. Se è spento non fa nessuna richiesta; Aiuto > Cerca aggiornamenti funziona sempre"))
                                        .changed()
                                    {
                                        self.store.save();
                                    }
                                }
                                1 => {
                                    ui.label(RichText::new(t!("Formattazione (Editor SQL > Formatta)")).font(semibold(13.5)));
                                    ui.horizontal(|ui| {
                                        ui.label(t!("Parole chiave:"));
                                        for (v, label) in [("maiuscole", t!("MAIUSCOLE")), ("minuscole", t!("minuscole")), ("invariate", t!("come sono scritte"))] {
                                            if ui.radio(self.store.format_keywords == v, label).clicked() {
                                                self.store.format_keywords = v.into();
                                                self.store.save();
                                            }
                                        }
                                    });
                                    ui.horizontal(|ui| {
                                        ui.label(t!("Rientro:"));
                                        for n in [2usize, 4] {
                                            if ui.radio(self.store.format_indent == n, tf!("{n} spazi", n = n)).clicked() {
                                                self.store.format_indent = n;
                                                self.store.save();
                                            }
                                        }
                                    });
                                    ui.label(RichText::new(t!("Nomi tra virgolette, backtick o parentesi quadre, stringhe e commenti non vengono mai cambiati.")).small().color(p.weak));
                                }
                                2 => {
                                    ui.label(RichText::new(t!("Schede")).font(semibold(13.5)));
                                    if ui.checkbox(&mut self.store.restore_tabs, t!("Ripristina le schede all'avvio")).changed() {
                                        self.store.save();
                                        if self.store.restore_tabs {
                                            self.session_last.clear();
                                        } else if self.session_enabled {
                                            crate::session::clear();
                                        }
                                    }
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(tf!(
                                                "L'SQL scritto nelle schede viene salvato sul disco in chiaro, in {file} (mai password né risultati delle query).",
                                                file = crate::session::path().display()
                                            ))
                                            .small()
                                            .color(p.weak),
                                        )
                                        .wrap(),
                                    );
                                }
                                3 => {
                                    ui.label(RichText::new(t!("Cronologia delle query")).font(semibold(13.5)));
                                    let mut keep_changed = false;
                                    if ui.checkbox(&mut self.store.history_enabled, t!("Registra le query eseguite")).on_hover_text(theme::kbd(t!("Finestra > Cronologia (Ctrl+Maiusc+H)"))).changed() {
                                        self.store.save();
                                    }
                                    ui.horizontal(|ui| {
                                        let days = if self.store.history_days == 1 { t!(" giorno") } else { t!(" giorni") };
                                        let queries = if self.store.history_max == 1 { tc!("una", " query") } else { t!(" query") };
                                        ui.label(t!("Conserva al massimo"));
                                        keep_changed |= ui.add(egui::DragValue::new(&mut self.store.history_days).range(0..=3650).suffix(days)).changed();
                                        ui.label(t!("e"));
                                        keep_changed |= ui.add(egui::DragValue::new(&mut self.store.history_max).range(0..=1_000_000).suffix(queries)).changed();
                                        if ui.small_button(t!("Predefinito")).on_hover_text(t!("90 giorni e 20.000 query")).clicked() {
                                            self.store.history_days = model::HISTORY_DAYS;
                                            self.store.history_max = model::HISTORY_MAX_ENTRIES;
                                            keep_changed = true;
                                        }
                                    });
                                    ui.label(RichText::new(t!("0 = nessun limite. Le query più vecchie vengono eliminate da sole.")).small().color(p.weak));
                                    if ui.checkbox(&mut self.store.history_skip_production, t!("Non registrare le query delle connessioni Produzione")).changed() {
                                        self.store.save();
                                    }
                                    let saved = match &self.history.path {
                                        Some(f) => tf!(
                                            "Il testo delle query viene salvato sul disco in chiaro, in {file}. Le password nelle istruzioni come CREATE USER … IDENTIFIED BY o createUser vengono sostituite da ***.",
                                            file = f.display()
                                        ),
                                        None => t!(
                                            "Il testo delle query viene salvato sul disco in chiaro (questa sessione la tiene solo in memoria). Le password nelle istruzioni come CREATE USER … IDENTIFIED BY o createUser vengono sostituite da ***."
                                        )
                                        .into(),
                                    };
                                    ui.add(
                                        egui::Label::new(
                                            RichText::new(saved).small().color(p.weak),
                                        )
                                        .wrap(),
                                    );
                                    if keep_changed {
                                        self.store.save();
                                        let keep = self.store.history_keep();
                                        self.history.prune(keep);
                                    }
                                }
                                4 => {
                                    ui.label(RichText::new(t!("Protezioni")).font(semibold(13.5)));
                                    if ui
                                        .checkbox(&mut self.store.confirm_risky, t!("Chiedi conferma prima delle istruzioni rischiose"))
                                        .on_hover_text(t!("UPDATE o DELETE senza WHERE, DROP e TRUNCATE; sulle connessioni Produzione ogni istruzione che modifica i dati"))
                                        .changed()
                                    {
                                        self.store.save();
                                    }
                                    ui.label(RichText::new(t!("Le connessioni in sola lettura bloccano sempre le modifiche, anche con le conferme disattivate.")).small().color(p.weak));
                                }
                                5 => {
                                    ui.label(RichText::new(t!("Password delle connessioni")).font(semibold(13.5)));
                                    ui.label(RichText::new(tf!("Salvate cifrate in: {dove}. Il file delle impostazioni non contiene password.", dove = crate::i18n::tr(crate::secrets::backend_label()))).color(p.weak));
                                    if crate::secrets::uses_file() {
                                        let has = crate::secrets::file_store().has_master();
                                        ui.horizontal(|ui| {
                                            ui.label(if has { t!("Protette da una password principale.") } else { t!("Nessuna password principale.") });
                                            let label = if has { t!("Cambia o togli…") } else { t!("Imposta una password principale…") };
                                            if ui.button(label).clicked() {
                                                if crate::secrets::file_store().is_locked() {
                                                    self.unlock = Some((None, String::new(), None));
                                                } else {
                                                    self.master_dlg = Some((String::new(), String::new(), None));
                                                }
                                            }
                                        });
                                    }
                                }
                                _ => {}
                            });
                        });
                    });
                });
            if let Some(m) = theme_change {
                self.set_theme(ctx, m);
            }
            if let Some(l) = language_change {
                self.set_language(ctx, l);
            }
            if !open {
                self.prefs_open = false;
            }
        }
    }

    pub(super) fn dialog_drivers(&mut self, ctx: &egui::Context, p: Palette) {
        if self.drivers_open {
            let mut open = true;
            let mut new_with: Option<&'static str> = None;
            let counts: HashMap<String, usize> = self.store.connections.iter().fold(HashMap::new(), |mut m, c| {
                *m.entry(c.driver_id.clone()).or_insert(0) += 1;
                m
            });
            let id = egui::Id::unique("Gestore driver"); // i18n:ok, an id
            egui::Window::new(t!("Gestore driver")).id(id).open(&mut open).default_size([640.0, 520.0]).show(ctx, |ui| {
                ui.horizontal(|ui| {
                    icons::icon(ui, Icon::Search, &p, 16.0);
                    ui.add(egui::TextEdit::singleline(&mut self.drivers_filter).hint_text(t!("Scrivi parte del nome del database / driver da filtrare")).desired_width(f32::INFINITY));
                });
                ui.add_space(4.0);
                let q = self.drivers_filter.to_lowercase();
                let mut list: Vec<&model::DriverInfo> = model::drivers().iter().filter(|d| q.is_empty() || d.title().to_lowercase().contains(&q) || d.detail().to_lowercase().contains(&q)).collect();
                // the ones in use first, then by name
                list.sort_by(|a, b| counts.get(b.id).cmp(&counts.get(a.id)).then(a.title().cmp(b.title())));
                egui::ScrollArea::vertical().max_height(400.0).auto_shrink(false).show(ui, |ui| {
                    egui::Grid::new("drivers").num_columns(4).striped(true).spacing([12.0, 6.0]).show(ui, |ui| {
                        ui.label("");
                        ui.label(RichText::new(t!("Nome")).font(semibold(13.0)));
                        ui.label(RichText::new("#").font(semibold(13.0))).on_hover_text(t!("Connessioni che lo usano"));
                        ui.label("");
                        ui.end_row();
                        for d in list {
                            let (rect, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                            crate::logos::db_icon(ui.painter(), rect, d, &p, d.kind.is_none());
                            ui.vertical(|ui| {
                                ui.set_min_width(330.0);
                                ui.label(RichText::new(d.label()).font(semibold(13.5)));
                                let detail = match d.default_port {
                                    0 => d.detail().to_string(),
                                    port => tf!("{descrizione} · porta {porta}", descrizione = d.detail(), porta = port),
                                };
                                ui.add(egui::Label::new(RichText::new(detail).small().color(p.weak)).extend());
                            });
                            ui.label(counts.get(d.id).map(|n| n.to_string()).unwrap_or_default());
                            if d.kind.is_some() {
                                if ui.small_button(t!("Nuova connessione")).clicked() {
                                    new_with = Some(d.id);
                                }
                            } else {
                                ui.label(RichText::new(t!("in arrivo")).small().color(p.weak));
                            }
                            ui.end_row();
                        }
                    });
                });
                ui.add_space(6.0);
                ui.label(RichText::new(t!("I driver sono integrati nel programma: non servono file da scaricare.")).small().color(p.weak));
            });
            if let Some(id) = new_with {
                let mut w = Wizard::new();
                w.chosen = Some(id);
                w.cfg = ConnectionConfig::for_driver(model::driver(id));
                w.step = 2;
                self.wizard = Some(w);
                open = false;
            }
            if !open {
                self.drivers_open = false;
            }
        }
    }

    pub(super) fn dialog_toasts(&mut self, ctx: &egui::Context, p: Palette) {
        // toasts
        let now = ctx.input(|i| i.time);
        self.toasts.retain(|t| now - t.born < 5.0);
        if !self.toasts.is_empty() {
            ctx.request_repaint_after(std::time::Duration::from_millis(250));
            egui::Area::new(egui::Id::new("toasts")).anchor(egui::Align2::RIGHT_BOTTOM, vec2(-20.0, -40.0)).show(ctx, |ui| {
                for t in &self.toasts {
                    egui::Frame::new()
                        .fill(p.surface)
                        .stroke(Stroke::new(1.0, if t.ok { p.ok } else { p.err }))
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(12)
                        .shadow(egui::Shadow { offset: [0, 4], blur: 16, spread: 0, color: Color32::from_black_alpha(40) })
                        .show(ui, |ui| {
                            ui.set_max_width(380.0);
                            ui.label(RichText::new(&t.text).color(p.text));
                        });
                    ui.add_space(6.0);
                }
            });
        }
    }
}
