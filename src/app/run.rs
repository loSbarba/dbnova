use super::*;

impl App {
    /// A new run of a tab: numbered, timed, not cancelled.
    pub(super) fn start_run(&mut self, idx: usize, limit: u64) -> u64 {
        let run = self.next_run;
        self.next_run += 1;
        if let Some(t) = self.tabs.get_mut(idx) {
            t.run_id = run;
            t.run_started = Some(Instant::now());
            t.run_limit = limit;
            t.cancel = None;
        }
        run
    }

    /// "Annulla" (or the time limit): asks the server to stop the tab's query, from a thread so
    /// the window never waits. If it can't be asked, the connection is let go at once.
    pub(super) fn cancel_run(&mut self, ctx: &egui::Context, idx: usize, why: CancelWhy) {
        let Some(t) = self.tabs.get_mut(idx) else { return };
        if !t.running || t.cancel.is_some() {
            return;
        }
        t.cancel = Some((why, Instant::now()));
        let (tab, run) = (t.id, t.run_id);
        let control = t.conn.and_then(|c| self.live.get(&c)).and_then(|l| l.worker.as_ref()).map(|w| w.control.clone());
        let Some(control) = control else {
            self.abandon_run(ctx, idx, t!("la connessione non risponde"), "la connessione non risponde"); // i18n:ok (log)
            return;
        };
        let out = self.tx.clone();
        let c2 = ctx.clone();
        std::thread::spawn(move || {
            let result = control.cancel(run);
            let _ = out.send(Reply::CancelResult { tab, run, result });
            c2.request_repaint();
        });
    }

    /// The server couldn't stop the query (or didn't in time): the window stops waiting, the
    /// blocked connection is closed (it ends by itself once the server is done) and the next
    /// run opens a new one. `reason` is shown, `log` is the same for the log (in Italian).
    pub(super) fn abandon_run(&mut self, ctx: &egui::Context, idx: usize, reason: &str, log: &str) {
        let Some(t) = self.tabs.get(idx) else { return };
        let Some(conn) = t.conn else { return };
        let why = t.cancel.map(|c| c.0).unwrap_or(CancelWhy::User);
        self.disconnect(conn);
        let first = match why {
            CancelWhy::Timeout(n) => over_limit(n),
            CancelWhy::User => t!("Query annullata.").to_string(),
        };
        let then = tf!(
            "Non è stato possibile fermarla sul server ({motivo}): la connessione è stata chiusa e l'interfaccia è di nuovo libera.\nIl server potrebbe completarla comunque. Alla prossima esecuzione Dbnova si ricollega.",
            motivo = reason
        );
        let msg = format!("{first}\n{then}");
        let mut stopped = Vec::new();
        for t in self.tabs.iter_mut().filter(|t| t.conn == Some(conn) && (t.running || t.saving)) {
            t.running = false;
            t.saving = false;
            t.cancel = None;
            t.run_started = None;
            t.error = Some(msg.clone());
            stopped.push(t.id);
        }
        for id in stopped {
            self.history_end(id, None, crate::history::Outcome::Cancelled, None);
        }
        crate::applog::write(&format!("Query: connessione chiusa dopo un annullamento non riuscito ({log})"));
        self.toast(ctx, t!("Query fermata: la connessione è stata chiusa"), false);
    }

    /// Every ~45 seconds, a tiny check on each open connection that isn't busy: a server that
    /// went away is noticed before the next action (nothing is written to the log when it answers).
    pub(super) fn keepalive(&mut self, ctx: &egui::Context) {
        if !self.store.keepalive || self.screenshot.is_some() {
            return;
        }
        let busy: std::collections::HashSet<u64> = self.tabs.iter().filter(|t| t.running || t.saving).filter_map(|t| t.conn).collect();
        let due: Vec<u64> = self
            .live
            .iter()
            .filter(|(id, l)| l.state == ConnState::Connected && l.worker.is_some() && !busy.contains(id))
            .filter(|(id, _)| self.last_used.get(id).is_none_or(|t| t.elapsed() >= KEEPALIVE))
            .map(|(id, _)| *id)
            .collect();
        for id in due {
            self.last_used.insert(id, Instant::now());
            self.send(ctx, id, Job::Ping);
        }
        if self.live.values().any(|l| l.state == ConnState::Connected) {
            ctx.request_repaint_after(std::time::Duration::from_secs(5));
        }
    }

    /// Every frame: the time limit of running queries, and connections that didn't stop when asked.
    pub(super) fn watch_runs(&mut self, ctx: &egui::Context) {
        let mut to_cancel = Vec::new();
        let mut to_abandon = Vec::new();
        for (i, t) in self.tabs.iter().enumerate() {
            if !t.running {
                continue;
            }
            // the elapsed time is shown while it runs
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
            let Some(started) = t.run_started else { continue };
            match t.cancel {
                None if t.run_limit > 0 && started.elapsed().as_secs_f64() >= t.run_limit as f64 => to_cancel.push((i, CancelWhy::Timeout(t.run_limit))),
                Some((_, at)) if at.elapsed().as_secs_f64() > CANCEL_GRACE_SECS => to_abandon.push(i),
                _ => {}
            }
        }
        for (i, why) in to_cancel {
            self.cancel_run(ctx, i, why);
        }
        for i in to_abandon {
            if self.tabs.get(i).is_some_and(|t| t.running) {
                let reason = |l| tf_in!(l, "nessuna risposta entro {n} secondi", n = CANCEL_GRACE_SECS as u64);
                self.abandon_run(ctx, i, &reason(crate::i18n::lang()), &reason(crate::i18n::Lang::It));
            }
        }
    }

    /// Indexes of the columns that identify a row (primary key, `_id`, or all columns).
    fn key_columns(tab: &Tab) -> Vec<usize> {
        let Some(rs) = tab.results.first() else { return vec![] };
        let pk: Vec<String> = match &tab.meta {
            Some(Ok(m)) => m.columns.iter().filter(|c| c.pk).map(|c| c.name.clone()).collect(),
            _ => vec![],
        };
        let idx: Vec<usize> = rs.columns.iter().enumerate().filter(|(_, c)| pk.contains(c)).map(|(i, _)| i).collect();
        if !idx.is_empty() && idx.len() == pk.len() {
            return idx;
        }
        if let Some(i) = rs.columns.iter().position(|c| c == "_id") {
            return vec![i];
        }
        (0..rs.columns.len()).collect()
    }

    fn build_changes(tab: &Tab) -> Changes {
        let mut ch = Changes::default();
        let Some(rs) = tab.results.first() else { return ch };
        let keys = Self::key_columns(tab);
        // MongoDB: the row is found by its original _id (extended JSON from the document), never
        // by the text shown in the cell, which a string _id could make look like another value
        let mongo = rs.documents.is_some();
        let key_of = |r: usize| -> db::Values {
            if mongo {
                let id = rs.documents.as_ref().and_then(|d| d.get(r)).and_then(|d| db::mongo::row_id_text(d));
                return vec![("_id".to_string(), id)];
            }
            keys.iter().map(|&k| (rs.columns[k].clone(), rs.rows[r][k].clone())).collect()
        };
        let mut rows: Vec<usize> = tab.edits.cells.keys().map(|k| k.0).collect();
        rows.sort();
        rows.dedup();
        for r in rows {
            if tab.edits.deleted.contains(&r) || r >= rs.rows.len() {
                continue;
            }
            let mut vals: db::Values = Vec::new();
            for c in 0..rs.columns.len() {
                if let Some(v) = tab.edits.cells.get(&(r, c)) {
                    vals.push((rs.columns[c].clone(), v.clone()));
                }
            }
            ch.updates.push((key_of(r), vals));
        }
        for row in &tab.edits.new_rows {
            let vals: db::Values = row.iter().enumerate().filter(|(_, v)| v.is_some()).map(|(c, v)| (rs.columns[c].clone(), v.clone())).collect();
            ch.inserts.push(vals);
        }
        for &r in &tab.edits.deleted {
            if r < rs.rows.len() {
                ch.deletes.push(key_of(r));
            }
        }
        ch
    }

    /// Ctrl+S on a table: writes the grid edits to the database.
    pub(super) fn save_edits(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else { return };
        let (Some(conn), TabKind::Data { path }) = (tab.conn, tab.kind.clone()) else { return };
        if tab.edits.is_empty() {
            self.toast(ctx, t!("Nessuna modifica da salvare"), true);
            return;
        }
        if self.conn(conn).map(|c| c.read_only).unwrap_or(false) {
            self.toast(ctx, t!("Connessione in sola lettura: modifiche non salvate"), false);
            return;
        }
        if let Some(Ok(m)) = &tab.meta {
            if !m.editable() {
                self.toast(ctx, t!("Le viste non si possono modificare"), false);
                return;
            }
        }
        // production: grid edits are writes too, asked first
        if self.store.confirm_risky {
            let prod = self.conn(conn).filter(|c| c.is_production()).map(|c| (c.name.clone(), c.environment_name(), env_color(c)));
            if let Some((conn_name, env, color)) = prod {
                let what = path.last().map(|s| s.name.clone()).unwrap_or_default();
                let item = crate::guard::Finding {
                    text: tf!("Modifiche dalla griglia su «{nome}»: {n}", nome = what, n = tab.edits.count()),
                    risk: crate::guard::Risk::Write,
                    why: t!("Salvataggio delle celle, righe aggiunte ed eliminate").into(),
                };
                let id = tab.id;
                self.risk_confirm = Some(RiskConfirm { conn_name, env, color, items: vec![item], then: Pending::Save { tab: id } });
                return;
            }
        }
        self.save_edits_now(ctx, idx);
    }

    /// Writes the grid edits (the checks are done).
    pub(super) fn save_edits_now(&mut self, ctx: &egui::Context, idx: usize) {
        let Some((Some(conn), TabKind::Data { path })) = self.tabs.get(idx).map(|t| (t.conn, t.kind.clone())) else { return };
        // commit a cell still being typed
        let tab = &mut self.tabs[idx];
        if let (Some((r, c)), Some(rs)) = (tab.grid.editing, tab.results.first()) {
            let v = tab.grid.edit_buf.clone();
            tab.edits.set(rs, r, c, Some(v));
            tab.grid.editing = None;
        }
        let changes = Self::build_changes(tab);
        tab.saving = true;
        tab.error = None;
        let id = tab.id;
        self.send(ctx, conn, Job::Apply { tab: id, path, changes });
    }

    /// A whole MongoDB document changed in the Elenco / JSON view: written at once.
    pub(super) fn write_doc(&mut self, ctx: &egui::Context, idx: usize, op: db::DocOp) {
        let Some(tab) = self.tabs.get(idx) else { return };
        let (Some(conn), TabKind::Data { path }) = (tab.conn, tab.kind.clone()) else { return };
        if self.conn(conn).map(|c| c.read_only).unwrap_or(false) {
            self.toast(ctx, t!("Connessione in sola lettura: documento non salvato"), false);
            return;
        }
        if self.store.confirm_risky {
            let prod = self.conn(conn).filter(|c| c.is_production()).map(|c| (c.name.clone(), c.environment_name(), env_color(c)));
            if let Some((conn_name, env, color)) = prod {
                let what = path.last().map(|s| s.name.clone()).unwrap_or_default();
                let (text, risk) = match &op {
                    db::DocOp::Replace { .. } => (tf!("Modifica di un documento in «{nome}»", nome = what), crate::guard::Risk::Write),
                    db::DocOp::Insert { .. } => (tf!("Nuovo documento in «{nome}»", nome = what), crate::guard::Risk::Write),
                    db::DocOp::Delete { .. } => (tf!("Eliminazione di un documento da «{nome}»", nome = what), crate::guard::Risk::Write),
                };
                let item = crate::guard::Finding { text, risk, why: t!("Scrittura dalla vista documenti").into() };
                let tab = self.tabs[idx].id;
                self.risk_confirm = Some(RiskConfirm { conn_name, env, color, items: vec![item], then: Pending::Doc { tab, op } });
                return;
            }
        }
        self.write_doc_now(ctx, idx, op);
    }

    pub(super) fn write_doc_now(&mut self, ctx: &egui::Context, idx: usize, op: db::DocOp) {
        let Some((Some(conn), TabKind::Data { path })) = self.tabs.get(idx).map(|t| (t.conn, t.kind.clone())) else { return };
        let tab = &mut self.tabs[idx];
        tab.saving = true;
        tab.error = None;
        let id = tab.id;
        self.send(ctx, conn, Job::Docs { tab: id, path, ops: vec![op] });
    }

    pub(super) fn run_tab(&mut self, ctx: &egui::Context, idx: usize, all: bool) {
        let Some(tab) = self.tabs.get(idx) else { return };
        if matches!(tab.kind, TabKind::Data { .. }) {
            self.reload_tab(ctx, idx);
            return;
        }
        // a table editor runs nothing by itself: its changes go through the preview
        if matches!(tab.kind, TabKind::Structure { .. }) {
            return;
        }
        let Some(conn) = tab.conn else {
            self.toast(ctx, t!("Scegli una connessione per lo script"), false);
            return;
        };
        let mongo = self.conn(conn).map(|c| c.kind.is_mongo()).unwrap_or(false);
        let text: String = if let Some((a, b)) = tab.selection.filter(|(a, b)| a != b) {
            tab.text.chars().skip(a.min(b)).take(a.max(b) - a.min(b)).collect()
        } else if all {
            tab.text.clone()
        } else if mongo {
            db::block_at(&tab.text, tab.cursor)
        } else {
            let block = db::block_at(&tab.text, tab.cursor);
            let parts = db::split_sql(&block);
            if parts.len() <= 1 {
                parts.into_iter().next().unwrap_or_default()
            } else {
                let s = db::statement_at(&tab.text, tab.cursor);
                if s.is_empty() { parts.last().cloned().unwrap_or_default() } else { s }
            }
        };
        if text.trim().is_empty() {
            self.toast(ctx, t!("Niente da eseguire: scrivi una query"), false);
            return;
        }
        self.run_text(ctx, idx, text, false);
    }

    /// Sends a script's text to its connection, after the protections: read-only connections
    /// refuse every write, risky statements (and every write on production) ask first unless
    /// `confirmed`.
    pub(super) fn run_text(&mut self, ctx: &egui::Context, idx: usize, text: String, confirmed: bool) {
        let max_rows = self.store.max_rows;
        let Some(conn) = self.tabs.get(idx).and_then(|t| t.conn) else { return };
        let Some(c) = self.conn(conn).cloned() else { return };
        let findings = if c.kind.is_mongo() { crate::guard::analyze_mongo(&text) } else { crate::guard::analyze_sql(&text) };
        if c.read_only {
            if let Some(f) = findings.iter().find(|f| f.risk.writes()) {
                let stmt: String = f.text.chars().take(300).collect();
                let tab = &mut self.tabs[idx];
                tab.error = Some(tf!(
                    "Connessione in sola lettura: niente è stato eseguito.\nQuesta istruzione modifica i dati o la struttura ed è stata bloccata prima dell'invio:\n\n{istruzione}\n\n{motivo}\n\nPer modificare togli «Sola lettura» nella connessione.",
                    istruzione = stmt,
                    motivo = f.why
                ));
                tab.results.clear();
                self.toast(ctx, t!("Connessione in sola lettura: istruzione bloccata"), false);
                return;
            }
        }
        if !confirmed && self.store.confirm_risky {
            let items = crate::guard::to_confirm(&findings, c.is_production());
            if !items.is_empty() {
                let tab = self.tabs[idx].id;
                self.risk_confirm = Some(RiskConfirm { conn_name: c.name.clone(), env: c.environment_name(), color: env_color(&c), items, then: Pending::Run { tab, text } });
                return;
            }
        }
        let tab = &mut self.tabs[idx];
        tab.running = true;
        tab.error = None;
        let id = tab.id;
        self.history_start(id, &c, &text);
        let limit = self.store.time_limit(conn);
        let run = self.start_run(idx, limit);
        self.send(ctx, conn, Job::Execute { tab: id, run, text, max_rows, limit });
    }
}
