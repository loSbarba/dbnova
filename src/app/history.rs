use super::*;
use crate::history::{self as hist, Entry, Filter, Outcome};

/// The database a `USE x` / `use x` statement switches to.
fn use_target(stmt: &str) -> Option<String> {
    let s = stmt.trim().trim_end_matches(';').trim();
    let rest = s.get(..4).filter(|h| h.eq_ignore_ascii_case("use ")).map(|_| s[4..].trim())?;
    let name = rest.trim_matches(|c: char| matches!(c, '`' | '"' | '\'' | '[' | ']'));
    (!name.is_empty() && !name.contains(char::is_whitespace)).then(|| name.to_string())
}

/// Rows returned or changed by one result.
fn rows_of(r: &ResultSet) -> Option<u64> {
    r.affected.or_else(|| (!r.columns.is_empty() || r.documents.is_some()).then_some(r.rows.len() as u64))
}

impl App {
    /// A run of an editor starts: kept until its result, for the history (unless the history
    /// is off, or off for production connections).
    pub(super) fn history_start(&mut self, tab: u64, c: &ConnectionConfig, text: &str) {
        self.pending_history.remove(&tab);
        if !self.store.history_enabled || !self.history.available() || (self.store.history_skip_production && c.is_production()) {
            return;
        }
        let database = self.hist_db.get(&c.id).cloned().unwrap_or_else(|| c.database.clone());
        self.pending_history.insert(
            tab,
            PendingRun {
                conn: c.id,
                conn_name: c.name.clone(),
                database,
                text: text.to_string(),
                mongo: c.kind.is_mongo(),
                at: chrono::Utc::now().timestamp_millis(),
                started: Instant::now(),
            },
        );
    }

    /// The run of a tab ended: one entry per statement when each one has its result, else one
    /// entry for the whole text (an error stops a script where it happens). Written by the
    /// history's own thread: nothing here waits for the disk.
    pub(super) fn history_end(&mut self, tab: u64, results: Option<&[ResultSet]>, outcome: Outcome, elapsed_ms: Option<u128>) {
        let Some(run) = self.pending_history.remove(&tab) else { return };
        let elapsed = elapsed_ms.unwrap_or_else(|| run.started.elapsed().as_millis()).min(u64::MAX as u128) as u64;
        let stmts = if run.mongo { db::shell::split_statements(&run.text) } else { db::split_sql(&run.text) };
        let mut cur_db = run.database.clone();
        let mut entries = Vec::new();
        let entry = |text: &str, database: &str, at: i64, ms: u64, rows: Option<u64>, outcome: Outcome| Entry {
            id: 0,
            at,
            conn_id: Some(run.conn),
            conn_name: run.conn_name.clone(),
            database: database.to_string(),
            text: hist::redact(text.trim()),
            ms,
            rows,
            outcome,
        };
        match results {
            Some(rs) if outcome == Outcome::Ok && !stmts.is_empty() && rs.len() == stmts.len() => {
                let mut at = run.at;
                for (s, r) in stmts.iter().zip(rs) {
                    if let Some(d) = use_target(s) {
                        cur_db = d;
                    }
                    let ms = r.elapsed_ms.min(u64::MAX as u128) as u64;
                    entries.push(entry(s, &cur_db, at, ms, rows_of(r), Outcome::Ok));
                    at += ms as i64;
                }
            }
            _ => {
                let rows = results.and_then(|rs| rs.iter().filter_map(rows_of).reduce(|a, b| a + b));
                entries.push(entry(&run.text, &run.database, run.at, elapsed, rows, outcome));
                if outcome == Outcome::Ok {
                    if let Some(d) = stmts.iter().filter_map(|s| use_target(s)).last() {
                        cur_db = d;
                    }
                }
            }
        }
        entries.retain(|e| !e.text.is_empty());
        if cur_db != run.database {
            self.hist_db.insert(run.conn, cur_db);
        }
        self.history.add(entries);
    }

    /// Finestra > Cronologia (Ctrl+Maiusc+H): the side panel on its "Cronologia" tab.
    pub(super) fn show_history(&mut self) {
        self.show_right = true;
        self.right_tab = RightTab::History;
        self.hist.focus_search = true;
    }

    /// The filter of the panel as it is now.
    fn history_filter(&self) -> Filter {
        Filter {
            text: self.hist.search.trim().to_string(),
            conn: self.hist.conn,
            since: hist::PERIODS.get(self.hist.period).and_then(|p| hist::period_start(p.1)),
            outcome: self.hist.outcome,
        }
    }

    /// Asks the history thread again when the filter or the history changed; takes its answer.
    fn history_refresh(&mut self) {
        if let Some((n, r)) = self.history.results() {
            if Some(n) == self.hist.waiting {
                self.hist.waiting = None;
                match r {
                    Ok((v, total)) => {
                        self.hist.entries = v;
                        self.hist.total = total;
                        self.hist.error = None;
                    }
                    Err(e) => self.hist.error = Some(e),
                }
            }
        }
        let f = self.history_filter();
        // "Oggi" / "Ultimi n giorni" move with the clock: compared without it
        let same = self.hist.asked.as_ref().is_some_and(|(a, v)| *v == self.history.version && Filter { since: None, ..a.clone() } == Filter { since: None, ..f.clone() } && a.since.is_some() == f.since.is_some());
        if !same && self.hist.waiting.is_none() {
            let v = self.history.version;
            self.hist.waiting = Some(self.history.query(f.clone()));
            self.hist.asked = Some((f, v));
        }
    }

    /// The connection an entry belongs to (by id, else by name: entries from before 0.8.0).
    fn history_conn(&self, e: &Entry) -> Option<u64> {
        e.conn_id.filter(|id| self.conn(*id).is_some()).or_else(|| self.store.connections.iter().find(|c| c.name == e.conn_name).map(|c| c.id))
    }

    /// Opens an entry in a new editor with its connection; with `run` it also runs it (through
    /// the usual protections: read-only, confirmations).
    pub(super) fn history_open(&mut self, ctx: &egui::Context, e: &Entry, run: bool) {
        let conn = self.history_conn(e);
        if conn.is_none() {
            self.toast(ctx, tf!("La connessione «{nome}» non esiste più: scegli una connessione nell'editor", nome = e.conn_name), false);
        }
        let name = conn.and_then(|c| self.conn(c)).map(|c| c.name.clone()).unwrap_or_default();
        let title = if name.is_empty() { t!("Cronologia").to_string() } else { tf!("<{nome}> Cronologia", nome = name) };
        let mut text = e.text.clone();
        // the database it ran in, when the editor would start elsewhere
        let kind = conn.and_then(|c| self.conn(c)).map(|c| c.kind);
        let default_db = conn.and_then(|c| self.conn(c)).map(|c| c.database.clone()).unwrap_or_default();
        if !e.database.is_empty() && e.database != default_db && use_target(&text).is_none() {
            match kind {
                Some(DriverKind::MySql | DriverKind::SqlServer) => text = format!("USE {};\n{text}", db::quote_ident(kind.unwrap_or_default(), &e.database)),
                Some(DriverKind::MongoDb) => text = format!("use {}\n{text}", e.database),
                _ => {}
            }
        }
        let idx = self.new_tab(title, conn, TabKind::Script, text.clone());
        self.active_tab = idx;
        if !run || conn.is_none() {
            return;
        }
        if hist::has_hidden_password(&text) {
            self.toast(ctx, t!("La password era stata nascosta (***) nella cronologia: scrivila nell'editor prima di eseguire"), false);
            return;
        }
        self.run_text(ctx, idx, text, false);
    }

    pub(super) fn history_view(&mut self, ui: &mut Ui) {
        let p = self.p;
        let ctx = ui.ctx().clone();
        self.history_refresh();
        if self.hist.waiting.is_some() {
            ctx.request_repaint_after(std::time::Duration::from_millis(50));
        }
        egui::Frame::new().inner_margin(Margin::symmetric(12, 8)).show(ui, |ui| {
            ui.set_width(ui.available_width());
            if let Some(e) = &self.history.error {
                ui.add(egui::Label::new(RichText::new(e).color(p.err)).wrap());
                return;
            }
            if !self.store.history_enabled {
                ui.add(egui::Label::new(RichText::new(t!("La cronologia è disattivata: le nuove query non vengono registrate (Finestra > Preferenze).")).small().color(p.folder)).wrap());
                ui.add_space(4.0);
            }
            let r = ui.add(egui::TextEdit::singleline(&mut self.hist.search).hint_text(t!("Cerca nel testo delle query")).desired_width(f32::INFINITY));
            if std::mem::take(&mut self.hist.focus_search) {
                r.request_focus();
            }
            ui.add_space(2.0);
            ui.horizontal_wrapped(|ui| {
                let mut conns: Vec<(u64, String)> = self.store.connections.iter().map(|c| (c.id, c.name.clone())).collect();
                conns.sort_by_key(|c| c.1.to_lowercase());
                let label = self.hist.conn.and_then(|id| conns.iter().find(|c| c.0 == id)).map(|c| c.1.clone()).unwrap_or_else(|| t!("Tutte le connessioni").into());
                egui::ComboBox::from_id_salt("hist-conn").selected_text(label).width(150.0).truncate().show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.hist.conn, None, t!("Tutte le connessioni"));
                    for (id, name) in &conns {
                        ui.selectable_value(&mut self.hist.conn, Some(*id), name);
                    }
                });
                let period = hist::PERIODS.get(self.hist.period).map(|x| crate::i18n::tr(x.0)).unwrap_or_default();
                egui::ComboBox::from_id_salt("hist-period").selected_text(period).width(110.0).show_ui(ui, |ui| {
                    for (i, (label, _)) in hist::PERIODS.iter().enumerate() {
                        ui.selectable_value(&mut self.hist.period, i, crate::i18n::tr(label));
                    }
                });
                let outcome = match self.hist.outcome {
                    None => t!("Tutti gli esiti"),
                    Some(Outcome::Ok) => t!("Riuscite"),
                    Some(Outcome::Error) => t!("Con errore"),
                    Some(Outcome::Cancelled) => t!("Annullate"),
                };
                egui::ComboBox::from_id_salt("hist-outcome").selected_text(outcome).width(100.0).show_ui(ui, |ui| {
                    ui.selectable_value(&mut self.hist.outcome, None, t!("Tutti gli esiti"));
                    ui.selectable_value(&mut self.hist.outcome, Some(Outcome::Ok), t!("Riuscite"));
                    ui.selectable_value(&mut self.hist.outcome, Some(Outcome::Error), t!("Con errore"));
                    ui.selectable_value(&mut self.hist.outcome, Some(Outcome::Cancelled), t!("Annullate"));
                });
            });
            ui.horizontal(|ui| {
                let n = self.hist.entries.len();
                let count = if self.hist.total > n { tf!("{n} più recenti di {totale}", n = n, totale = self.hist.total) } else if n == 1 { t!("1 query").into() } else { tf!("{n} query", n = n) };
                ui.label(RichText::new(count).small().color(p.weak));
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.add_enabled(!self.hist.clear_ask, egui::Button::new(t!("Svuota cronologia")).small()).on_hover_text(t!("Elimina tutte le query della cronologia")).clicked() {
                        self.hist.clear_ask = true;
                    }
                });
            });
            if self.hist.clear_ask {
                egui::Frame::new().fill(p.surface2).stroke(Stroke::new(1.0, p.err)).corner_radius(CornerRadius::same(6)).inner_margin(8).show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.add(egui::Label::new(RichText::new(t!("Eliminare tutta la cronologia delle query? Non si può annullare.")).color(p.text)).wrap());
                    ui.horizontal(|ui| {
                        if ui.add(egui::Button::new(RichText::new(tc!("cronologia", "Svuota")).color(Color32::WHITE)).fill(p.err)).clicked() {
                            self.history.clear();
                            self.hist.clear_ask = false;
                            self.hist.selected = None;
                            self.toast(&ctx, t!("Cronologia svuotata"), true);
                        }
                        if ui.button(t!("Annulla")).clicked() {
                            self.hist.clear_ask = false;
                        }
                    });
                });
            }
            if let Some(e) = &self.hist.error {
                ui.add(egui::Label::new(RichText::new(tf!("Ricerca non riuscita: {errore}", errore = e)).color(p.err)).wrap());
            }
            ui.add_space(4.0);
            let mut open: Option<(Entry, bool)> = None;
            let mut delete: Option<i64> = None;
            let entries = std::mem::take(&mut self.hist.entries);
            egui::ScrollArea::vertical().id_salt("hist-list").auto_shrink(false).show(ui, |ui| {
                if entries.is_empty() && self.hist.waiting.is_none() {
                    let filtered = self.hist.asked.as_ref().is_some_and(|(f, _)| *f != Filter::default());
                    ui.label(RichText::new(if filtered { t!("Nessuna query trovata con questi filtri.") } else { t!("Le query eseguite compariranno qui.") }).color(p.weak));
                }
                for e in &entries {
                    let selected = self.hist.selected == Some(e.id);
                    let frame = egui::Frame::new()
                        .fill(if selected { p.accent_soft } else { p.surface2 })
                        .stroke(Stroke::new(1.0, if selected { p.accent } else { p.border }))
                        .corner_radius(CornerRadius::same(8))
                        .inner_margin(8);
                    let r = ui
                        .scope_builder(egui::UiBuilder::new().sense(Sense::click()), |ui| {
                            frame.show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                let col = match e.outcome {
                                    Outcome::Ok => p.ok,
                                    Outcome::Error => p.err,
                                    Outcome::Cancelled => p.folder,
                                };
                                let small = |c: Color32| egui::TextFormat { font_id: FontId::proportional(11.5), color: c, ..Default::default() };
                                let mut job = egui::text::LayoutJob::default();
                                job.append("● ", 0.0, small(col));
                                job.append(e.outcome.label(), 0.0, small(col));
                                let mut info = format!("   {}   {} ms", hist::when(e.at), e.ms);
                                if let Some(n) = e.rows {
                                    info = format!("{info}   {}", if n == 1 { t!("1 riga").to_string() } else { tf!("{n} righe", n = n) });
                                }
                                job.append(&info, 0.0, small(p.weak));
                                ui.add(egui::Label::new(job).wrap());
                                let mut job = egui::text::LayoutJob::default();
                                job.append(&e.conn_name, 0.0, small(p.accent));
                                if !e.database.is_empty() {
                                    job.append(&format!(" · {}", e.database), 0.0, small(p.weak));
                                }
                                ui.add(egui::Label::new(job).truncate());
                                let mut preview: String = e.text.lines().take(4).collect::<Vec<_>>().join("\n");
                                if preview.chars().count() > 300 {
                                    preview = preview.chars().take(300).collect::<String>() + "…";
                                } else if e.text.lines().count() > 4 {
                                    preview.push_str("\n…");
                                }
                                ui.add(egui::Label::new(RichText::new(preview).monospace().size(12.0).color(p.text)).wrap().selectable(false));
                                if selected {
                                    ui.add_space(4.0);
                                    ui.horizontal_wrapped(|ui| {
                                        if ui.small_button(t!("Apri")).on_hover_text(t!("Apre la query in un nuovo editor con la sua connessione")).clicked() {
                                            open = Some((e.clone(), false));
                                        }
                                        if ui.small_button(t!("Esegui di nuovo")).on_hover_text(t!("Apre la query in un nuovo editor e la esegue")).clicked() {
                                            open = Some((e.clone(), true));
                                        }
                                        if ui.small_button(t!("Copia")).clicked() {
                                            ui.ctx().copy_text(e.text.clone());
                                        }
                                        if ui.small_button(t!("Elimina")).on_hover_text(t!("Toglie questa query dalla cronologia")).clicked() {
                                            delete = Some(e.id);
                                        }
                                    });
                                }
                            });
                        })
                        .response;
                    let r = r.on_hover_text(t!("Doppio clic: apri in un nuovo editor con la sua connessione"));
                    if r.clicked() {
                        self.hist.selected = Some(e.id);
                    }
                    if r.double_clicked() {
                        open = Some((e.clone(), false));
                    }
                    r.context_menu(|ui| {
                        if ui.button(t!("Apri in un nuovo editor")).clicked() {
                            open = Some((e.clone(), false));
                            ui.close();
                        }
                        if ui.button(t!("Esegui di nuovo")).clicked() {
                            open = Some((e.clone(), true));
                            ui.close();
                        }
                        if ui.button(t!("Copia")).clicked() {
                            ui.ctx().copy_text(e.text.clone());
                            ui.close();
                        }
                        if ui.button(t!("Elimina")).clicked() {
                            delete = Some(e.id);
                            ui.close();
                        }
                    });
                    ui.add_space(4.0);
                }
            });
            self.hist.entries = entries;
            if let Some(id) = delete {
                self.history.delete(id);
                self.hist.entries.retain(|e| e.id != id);
                self.hist.total = self.hist.total.saturating_sub(1);
            }
            if let Some((e, run)) = open {
                self.history_open(&ctx, &e, run);
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn use_statements() {
        assert_eq!(use_target("USE `vendite`;").as_deref(), Some("vendite"));
        assert_eq!(use_target("use shop").as_deref(), Some("shop"));
        assert_eq!(use_target("USE [Contabilità]").as_deref(), Some("Contabilità"));
        assert_eq!(use_target("SELECT 1"), None);
        assert_eq!(use_target("user_list()"), None);
    }
}
