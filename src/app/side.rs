use super::*;

fn kv_grid(ui: &mut Ui, p: &Palette, id: &str, rows: &[(String, String)]) {
    egui::Grid::new(id).num_columns(2).spacing([14.0, 6.0]).show(ui, |ui| {
        for (k, v) in rows {
            ui.label(RichText::new(k).color(p.weak));
            let short: String = v.chars().take(400).collect();
            ui.add(egui::Label::new(RichText::new(short).color(p.text)).wrap().selectable(true));
            ui.end_row();
        }
    });
}

impl App {
    /// Opens the live dashboard of a connection (connecting it if needed).
    pub(super) fn open_dashboard(&mut self, ctx: &egui::Context, conn: u64) {
        let Some(c) = self.conn(conn) else { return };
        if db::stats_sql(c.kind).is_none() && !c.kind.is_mongo() {
            self.toast(ctx, t!("La dashboard non è disponibile per questo tipo di database"), false);
            return;
        }
        self.dash = Some(crate::dashboard::Dash::new(conn, c.name.clone(), c.kind.is_mongo()));
        self.ensure_worker(ctx, conn);
    }

    /// Every second: ask the dashboard's connection for new numbers.
    pub(super) fn poll_dashboard(&mut self, ctx: &egui::Context) {
        let now = ctx.input(|i| i.time);
        let Some(d) = &self.dash else { return };
        let conn = d.conn;
        if !d.paused {
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        if self.state(conn) == ConnState::Connected && d.due(now) {
            if let Some(d) = &mut self.dash {
                d.waiting = true;
                d.last = now;
            }
            self.send(ctx, conn, Job::Stats);
        }
    }

    pub(super) fn right_panel(&mut self, ui: &mut Ui) {
        let p = self.p;
        let idx = match self.right_tab {
            RightTab::Details => 0,
            RightTab::History => 1,
            RightTab::Assistant => 2,
            RightTab::Snippets => 3,
        };
        if let Some(i) = panel_header(ui, &p, &[t!("Proprietà"), t!("Cronologia"), t!("Esempi"), t!("Snippet")], idx, |_| {}) {
            self.right_tab = [RightTab::Details, RightTab::History, RightTab::Assistant, RightTab::Snippets][i];
        }
        // the history has its search and filters above its own list
        if self.right_tab == RightTab::History {
            self.history_view(ui);
            return;
        }
        egui::ScrollArea::vertical().id_salt("right").auto_shrink(false).show(ui, |ui| {
            egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
                ui.set_width(ui.available_width());
                match self.right_tab {
                    RightTab::Details => self.details_view(ui),
                    RightTab::History => {}
                    RightTab::Assistant => self.assistant_view(ui),
                    RightTab::Snippets => self.snippets_view(ui),
                }
            });
        });
    }

    fn details_view(&mut self, ui: &mut Ui) {
        let p = self.p;
        let Some((cid, path)) = self.selected.clone() else {
            ui.add_space(30.0);
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(t!("Seleziona una connessione o un oggetto")).color(p.weak));
            });
            return;
        };
        let Some(c) = self.conn(cid).cloned() else { return };
        let d = c.driver();
        ui.horizontal(|ui| {
            let (rect, _) = ui.allocate_exact_size(Vec2::splat(40.0), Sense::hover());
            crate::logos::db_icon(ui.painter(), rect, d, &p, false);
            ui.vertical(|ui| {
                // a long name is cut with "…" (whole on hover) instead of widening the panel
                ui.add(egui::Label::new(RichText::new(&c.name).font(semibold(15.0)).color(p.text)).truncate());
                let (txt, col) = match self.state(cid) {
                    ConnState::Connected => (t!("● connesso"), p.ok),
                    ConnState::Connecting => (t!("● connessione…"), p.folder),
                    ConnState::Failed => (t!("● errore"), p.err),
                    ConnState::Lost => (t!("● connessione persa: il server non risponde"), p.err),
                    ConnState::Disconnected => (t!("○ non connesso"), p.weak),
                };
                ui.label(RichText::new(txt).color(col).small());
            });
        });
        ui.add_space(8.0);
        let mut rows: Vec<(String, String)> = vec![("Driver".into(), d.label())];
        if let Some(l) = self.live.get(&cid) {
            if !l.version.is_empty() {
                rows.push(("Server".into(), l.version.clone()));
            }
        }
        if c.kind.is_file() {
            rows.push(("File".into(), c.file_path.clone()));
        } else if c.use_url {
            rows.push(("URL".into(), t!("(stringa di connessione)").into()));
        } else {
            rows.push(("Host".into(), format!("{}:{}", c.host, c.port)));
            if !c.database.is_empty() {
                rows.push(("Database".into(), c.database.clone()));
            }
            if !c.user.is_empty() {
                rows.push((t!("Utente").into(), c.user.clone()));
            }
        }
        if let Some(e) = c.environment_name() {
            rows.push((t!("Ambiente").into(), e.into()));
        }
        rows.push((t!("Sola lettura").into(), if c.read_only { t!("sì") } else { t!("no") }.into()));
        kv_grid(ui, &p, "conn-kv", &rows);
        if let Some(e) = self.live.get(&cid).and_then(|l| l.error.clone()) {
            ui.add_space(6.0);
            let (msg, details) = db::split_details(&e);
            ui.add(egui::Label::new(RichText::new(msg).color(p.err)).wrap());
            if let Some(d) = details {
                egui::CollapsingHeader::new(RichText::new(t!("Dettagli")).small().color(p.weak)).id_salt(("conn-err", cid)).show(ui, |ui| {
                    ui.add(egui::Label::new(RichText::new(d).monospace().size(11.0).color(p.weak)).wrap().selectable(true));
                    if ui.small_button(t!("Copia")).clicked() {
                        ui.ctx().copy_text(d.to_string());
                    }
                });
            }
        }
        if !path.is_empty() {
            ui.add_space(12.0);
            ui.label(RichText::new(path.iter().map(|s| s.name.clone()).collect::<Vec<_>>().join(" › ")).font(semibold(14.0)).color(p.text));
            ui.add_space(4.0);
            let det = self.details.clone();
            match det {
                Some((dc, dp, res)) if dc == cid && dp == path => match res {
                    Ok(v) if v.is_empty() => {
                        ui.spinner();
                    }
                    Ok(v) => kv_grid(ui, &p, "obj-kv", &v),
                    Err(e) => {
                        ui.label(RichText::new(e).color(p.err));
                    }
                },
                _ => {
                    ui.label(RichText::new(t!("Fai clic su una tabella o raccolta per i dettagli.")).color(p.weak));
                }
            }
            let openable = path.last().map(|s| matches!(s.kind, NodeKind::Table | NodeKind::View | NodeKind::Collection)).unwrap_or(false);
            if openable {
                ui.add_space(8.0);
                if ui.add(egui::Button::new(RichText::new(t!("Apri dati")).color(Color32::WHITE)).fill(p.accent)).clicked() {
                    let ctx = ui.ctx().clone();
                    self.open_data(&ctx, cid, path.clone());
                }
            }
        }
    }

    fn assistant_view(&mut self, ui: &mut Ui) {
        let p = self.p;
        ui.horizontal(|ui| {
            icons::icon(ui, Icon::Chat, &p, 18.0);
            ui.label(RichText::new(t!("Esempi pronti")).font(semibold(14.0)));
        });
        ui.label(RichText::new(t!("Fai clic per aprire un esempio nell'editor della connessione selezionata.")).color(p.weak));
        ui.add_space(8.0);
        let mongo = self.selected.as_ref().and_then(|s| self.conn(s.0)).map(|c| c.kind.is_mongo()).unwrap_or(false);
        let examples: Vec<(&str, &str)> = if mongo {
            vec![
                (t!("Elenca i database"), "show dbs"),
                (t!("Elenca le raccolte"), "show collections"),
                (t!("Primi 20 documenti"), t!("db.raccolta.find({}).limit(20)")),
                (t!("Filtra e ordina"), t!("db.raccolta.find({ eta: { $gt: 30 } }).sort({ nome: 1 })")),
                (t!("Conta documenti"), t!("db.raccolta.countDocuments({})")),
                (t!("Raggruppa"), t!("db.raccolta.aggregate([\n  { $group: { _id: \"$citta\", totale: { $sum: 1 } } },\n  { $sort: { totale: -1 } }\n])")),
                (t!("Versione del server"), "db.version()"),
            ]
        } else {
            vec![
                (t!("Prime 100 righe"), t!("SELECT * FROM tabella LIMIT 100;")),
                (t!("Conta righe"), t!("SELECT COUNT(*) FROM tabella;")),
                (t!("Raggruppa"), t!("SELECT colonna, COUNT(*) AS totale\nFROM tabella\nGROUP BY colonna\nORDER BY totale DESC;")),
                (t!("Unisci due tabelle"), t!("SELECT a.*, b.*\nFROM tabella_a a\nJOIN tabella_b b ON b.a_id = a.id;")),
                (t!("Esempio sul database di esempio"), "SELECT * FROM album_summary ORDER BY minutes DESC;"),
            ]
        };
        let mut open: Option<String> = None;
        for (t, q) in examples {
            if ui.add(egui::Button::new(t).min_size(vec2(ui.available_width(), 30.0))).on_hover_text(q).clicked() {
                open = Some(q.to_string());
            }
        }
        if let Some(q) = open {
            let conn = self.selected.as_ref().map(|s| s.0);
            self.new_tab(t!("Esempio").into(), conn, TabKind::Script, q);
        }
    }
}
