use super::*;

impl App {
    pub(super) fn conn(&self, id: u64) -> Option<&ConnectionConfig> {
        self.store.connections.iter().find(|c| c.id == id)
    }

    pub(super) fn state(&self, id: u64) -> ConnState {
        self.live.get(&id).map(|l| l.state).unwrap_or(ConnState::Disconnected)
    }

    pub(super) fn toast(&mut self, ctx: &egui::Context, text: impl Into<String>, ok: bool) {
        // a notice shows the plain message only (the details are where the error is shown)
        let text: String = text.into();
        let text = db::split_details(&text).0.to_string();
        self.toasts.push(Toast { text, ok, born: ctx.input(|i| i.time) });
    }

    pub(super) fn refresh_scripts(&mut self) {
        let mut v: Vec<PathBuf> = std::fs::read_dir(model::scripts_dir())
            .map(|rd| rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect())
            .unwrap_or_default();
        v.sort();
        self.scripts = v;
    }

    pub(super) fn ensure_worker(&mut self, ctx: &egui::Context, id: u64) -> bool {
        let st = self.state(id);
        if matches!(st, ConnState::Connected | ConnState::Connecting) {
            return true;
        }
        // the saved password comes from the password store; an unsaved one is asked now
        if !self.fill_password(id) {
            if self.unlock.is_none() {
                self.unlock = Some((Some(id), String::new(), None));
            }
            return false;
        }
        let Some(cfg) = self.conn(id).cloned() else { return false };
        if cfg.needs_password_prompt() {
            if self.pw_prompt.is_none() {
                // the user name too, when it isn't known yet (imported from DBeaver without it)
                let user = (cfg.ask_login && cfg.user.trim().is_empty()).then(String::new);
                self.pw_prompt = Some((id, String::new(), true, user));
            }
            return false;
        }
        if cfg.needs_ssh_prompt() {
            if self.ssh_prompt.is_none() {
                self.ssh_prompt = Some((id, String::new(), cfg.ssh.save_secret));
            }
            return false;
        }
        let mut c = cfg.for_connecting();
        // "Continua questa volta" holds while address and encryption settings stay the same
        c.plain_once = self.plain_once.get(&id).is_some_and(|f| *f == cfg.plain_fingerprint());
        let worker = db::spawn_worker(c, self.tx.clone(), ctx.clone());
        let after_lost = st == ConnState::Lost || (st == ConnState::Failed && self.live.get(&id).is_some_and(|l| l.after_lost));
        if after_lost {
            crate::applog::write(&format!("«{}»: nuovo tentativo di connessione dopo la caduta", cfg.name));
        }
        self.live.insert(id, Live { worker: Some(worker), state: ConnState::Connecting, version: String::new(), error: None, plain: false, after_lost });
        self.last_used.insert(id, Instant::now());
        true
    }

    /// Puts a connection's saved password (from the password store) in memory, once per session.
    /// False when the password file is locked by the master password.
    pub(super) fn fill_password(&mut self, id: u64) -> bool {
        // the SSH tunnel's password or passphrase, kept apart from the database's
        if !self.fill_ssh_secret(id) {
            return false;
        }
        let Some(c) = self.store.connections.iter().find(|c| c.id == id) else { return true };
        if !c.save_password || !c.password.is_empty() || !c.has_login() {
            return true;
        }
        let name = c.name.clone();
        match crate::secrets::get(id) {
            Ok(Some(pw)) => {
                if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                    c.password = pw;
                }
                true
            }
            Ok(None) => true,
            Err(crate::secrets::SecretError::Locked) => false,
            Err(e) => {
                crate::applog::write(&format!("Password di «{name}» non letta da {}: {e}", crate::secrets::backend_label()));
                true
            }
        }
    }

    /// The SSH password or passphrase of a connection, from the password store, once per session.
    /// False when the password file is locked by the master password.
    fn fill_ssh_secret(&mut self, id: u64) -> bool {
        let Some(c) = self.store.connections.iter().find(|c| c.id == id) else { return true };
        if !c.uses_tunnel() || !c.ssh.save_secret || !c.ssh.secret.is_empty() || c.ssh.auth == model::SshAuth::Agent {
            return true;
        }
        let name = c.name.clone();
        match crate::secrets::get_ssh(id) {
            Ok(Some(pw)) => {
                if let Some(c) = self.store.connections.iter_mut().find(|c| c.id == id) {
                    c.ssh.secret = pw;
                }
                true
            }
            Ok(None) => true,
            Err(crate::secrets::SecretError::Locked) => false,
            Err(e) => {
                crate::applog::write(&format!("Password SSH di «{name}» non letta da {}: {e}", crate::secrets::backend_label()));
                true
            }
        }
    }

    /// After the SSH settings changed: the password or passphrase into the password store, or
    /// out of it when it isn't to be saved. Never in connections.json: if the store is locked or
    /// fails it is kept only in memory (see `secret_not_stored`).
    fn store_ssh_secret(&mut self, c: &ConnectionConfig) {
        let keep = c.uses_tunnel() && c.ssh.save_secret && c.ssh.auth != model::SshAuth::Agent;
        if !keep {
            if let Err(e) = crate::secrets::delete_ssh(c.id) {
                crate::applog::write(&format!("Password SSH di «{}» non tolta da {}: {e}", c.name, crate::secrets::backend_label()));
            }
        }
        if let Err(e) = self.store.keep_ssh_secret(c, crate::secrets::set_ssh) {
            self.secret_not_stored(&format!("{} (SSH)", c.name), e);
        }
    }

    /// After a connection's password changed: into the password store (or out of it when the
    /// password isn't to be saved). Never in connections.json: if the store is locked by the
    /// master password it is asked for, and the password waits in memory until then; if the
    /// store fails the password is kept for this session only, and the person is told.
    pub(super) fn store_password(&mut self, c: &ConnectionConfig) {
        if c.kind.is_file() {
            return;
        }
        self.store_ssh_secret(c);
        if !c.save_password {
            if let Err(e) = crate::secrets::delete(c.id) {
                crate::applog::write(&format!("Password di «{}» non tolta da {}: {e}", c.name, crate::secrets::backend_label()));
            }
        }
        if let Err(e) = self.store.keep_password(c, crate::secrets::set) {
            self.secret_not_stored(&c.name, e);
        }
    }

    /// The password store didn't take a password (it stays in memory, in `Store::unsaved_*`).
    /// Locked: the master password is asked, then it is saved. Any other error: the person is
    /// told that it lasts only until Dbnova is closed.
    fn secret_not_stored(&mut self, name: &str, e: crate::secrets::SecretError) {
        match e {
            crate::secrets::SecretError::Locked => {
                crate::applog::write(&format!("Password di «{name}» in attesa della password principale (solo in memoria)"));
                if self.unlock.is_none() {
                    self.unlock = Some((None, String::new(), None));
                }
            }
            crate::secrets::SecretError::Failed(e) => {
                crate::applog::write(&format!("Password di «{name}» non salvata in {} (resta solo per questa sessione): {e}", crate::secrets::backend_label()));
                self.warn_unsaved(vec![format!("{name}: {e}")]);
            }
        }
    }

    /// Opens (or adds to) the notice about passwords kept only for this session.
    pub(super) fn warn_unsaved(&mut self, failed: Vec<String>) {
        if failed.is_empty() {
            return;
        }
        match &mut self.pw_warn {
            Some(v) => v.extend(failed),
            None => self.pw_warn = Some(failed),
        }
    }

    pub(super) fn send(&mut self, ctx: &egui::Context, id: u64, job: Job) {
        if self.ensure_worker(ctx, id) {
            if !matches!(job, Job::Ping) {
                self.last_used.insert(id, Instant::now());
            }
            if let Some(w) = self.live.get(&id).and_then(|l| l.worker.as_ref()) {
                let _ = w.tx.send(job);
            }
        } else {
            // waiting for a password: the tree must not stay on "caricamento…"
            for ((c, _), n) in self.tree.iter_mut() {
                if *c == id && n.loading {
                    n.loading = false;
                    n.expanded = false;
                }
            }
        }
    }

    pub(super) fn disconnect(&mut self, id: u64) {
        self.live.remove(&id);
        self.hist_db.remove(&id);
        self.tree.retain(|(c, _), _| *c != id);
        if let Some((c, _, _)) = &self.details {
            if *c == id {
                self.details = None;
            }
        }
    }

    pub(super) fn reconnect(&mut self, ctx: &egui::Context, id: u64) {
        let was_open = self.tree.get(&(id, String::new())).map(|n| n.expanded).unwrap_or(false);
        self.disconnect(id);
        if was_open {
            self.toggle_expand(ctx, id, vec![], Some(true));
        } else {
            self.ensure_worker(ctx, id);
        }
    }

    pub(super) fn poll(&mut self, ctx: &egui::Context) {
        while let Ok(ev) = self.upd_rx.try_recv() {
            match ev {
                update::Event::Available(r) => {
                    // at every start and after Aiuto > Cerca aggiornamenti, even if closed before
                    self.upd_release = Some(r);
                    self.upd_popup = true;
                }
                update::Event::UpToDate => self.toast(ctx, t!("Dbnova è già aggiornato"), true),
                update::Event::CheckFailed(e) => self.toast(ctx, tf!("Controllo aggiornamenti non riuscito: {errore}", errore = e), false),
                #[cfg(target_os = "windows")]
                update::Event::Downloaded(Ok(path)) => {
                    self.upd_busy = false;
                    self.store.save();
                    crate::applog::write("Aggiornamento: installer scaricato e verificato, avvio");
                    match update::run_installer(&path) {
                        // the installer closes and reopens the program; we just step aside
                        Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => {
                            crate::applog::write(&format!("Aggiornamento: {e}"));
                            self.toast(ctx, e, false)
                        }
                    }
                }
                #[cfg(target_os = "windows")]
                update::Event::Downloaded(Err(e)) => {
                    self.upd_busy = false;
                    crate::applog::write(&format!("Aggiornamento non riuscito: {e}"));
                    self.toast(ctx, tf!("Aggiornamento non riuscito: {errore}", errore = e), false);
                }
            }
        }
        while let Ok(r) = self.rx.try_recv() {
            match r {
                Reply::Connected { conn, version, plain } => {
                    // a new session starts in the connection's own database
                    self.hist_db.remove(&conn);
                    if let Some(l) = self.live.get_mut(&conn) {
                        l.state = ConnState::Connected;
                        l.version = version;
                        l.plain = plain;
                    }
                    if plain {
                        let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                        crate::applog::write(&format!("«{name}»: il server non ha accettato TLS, connessione in chiaro (SSL «Se disponibile»)"));
                        self.toast(ctx, tf!("«{nome}» è connessa senza cifratura: il server non l'ha accettata", nome = name), false);
                    }
                    // learn table / collection names for the suggestions, in the background
                    self.send(ctx, conn, Job::Names);
                }
                Reply::Names { conn, names } => {
                    if self.demo_suggest {
                        self.demo_suggest = false;
                        if let Some(t) = self.tabs.iter_mut().find(|t| t.conn == Some(conn)) {
                            let pos = "SELECT a.title, a.".chars().count();
                            t.cursor = pos;
                            if let Some((start, items)) = crate::complete::suggest(&t.text, pos, false, &names, "", false) {
                                t.ac = Some(Ac { start, cursor: pos, items, sel: 1 });
                            }
                        }
                    }
                    if self.demo_suggest_long && !names.tables.is_empty() {
                        if let Some(t) = self.tabs.iter_mut().find(|t| t.conn == Some(conn) && matches!(t.kind, TabKind::Script)) {
                            self.demo_suggest_long = false;
                            if let Some((start, items)) = crate::complete::suggest(&t.text, t.cursor, false, &names, "", false) {
                                t.ac = Some(Ac { start, cursor: t.cursor, items, sel: 0 });
                            } else {
                                crate::applog::write("Demo: nessun suggerimento");
                            }
                        }
                    }
                    self.names.insert(conn, names);
                }
                Reply::AdminDone { conn, refresh, result } => match result {
                    Ok(m) => {
                        self.toast(ctx, m, true);
                        self.refresh_node(ctx, conn, refresh);
                        self.send(ctx, conn, Job::Names);
                    }
                    Err(e) => self.toast(ctx, tf!("Operazione non riuscita:\n{errore}", errore = e), false),
                },
                r @ (Reply::TableDef { .. } | Reply::ViewSql { .. } | Reply::DdlDone { .. }) => self.structure_reply(ctx, r),
                Reply::Exported { result } => match result {
                    Ok(m) => self.toast(ctx, m, true),
                    Err(e) => self.toast(ctx, tf!("Esportazione non riuscita: {errore}", errore = e), false),
                },
                Reply::ConnectFailed { conn, error, cert, ssh_key, plain_ask } => {
                    if plain_ask {
                        let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                        self.plain_dlg = Some(PlainDlg { target: CertFor::Conn(conn), name, error: error.clone() });
                    }
                    if let Some(info) = ssh_key {
                        let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                        self.ssh_key_dlg = Some(SshKeyDlg { target: CertFor::Conn(conn), name, info });
                    }
                    if let Some(info) = cert {
                        let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                        self.cert_dlg = Some(CertDlg { target: CertFor::Conn(conn), name, info, error: error.clone(), confirm_any: false });
                    }
                    if let Some(d) = self.dash.as_mut().filter(|d| d.conn == conn) {
                        d.error = Some(error.clone());
                        d.paused = true;
                    }
                    if let Some(l) = self.live.get_mut(&conn) {
                        l.state = ConnState::Failed;
                        l.error = Some(error.clone());
                        l.worker = None;
                    }
                    for ((c, _), n) in self.tree.iter_mut() {
                        if *c == conn && n.loading {
                            n.loading = false;
                            n.error = Some(error.clone());
                            n.expanded = false;
                        }
                    }
                    for t in &mut self.tabs {
                        if t.conn == Some(conn) && t.running {
                            t.running = false;
                            t.error = Some(error.clone());
                        }
                    }
                    let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                    let short = db::split_details(&error).0.to_string();
                    if plain_ask {
                        // the window says it
                    } else if self.live.get(&conn).is_some_and(|l| l.after_lost) {
                        self.toast(ctx, tf!("Il server di «{nome}» è ancora irraggiungibile:\n{errore}", nome = name, errore = short), false);
                    } else {
                        self.toast(ctx, tf!("Connessione a {nome} non riuscita:\n{errore}", nome = name, errore = short), false);
                    }
                }
                Reply::Children { conn, path, result } => {
                    let n = self.tree.entry((conn, path_key(&path))).or_default();
                    n.loading = false;
                    n.path = path.clone();
                    match result {
                        Ok(c) => n.children = Some(c),
                        Err(e) => {
                            n.error = Some(e);
                            n.children = Some(vec![]);
                        }
                    }
                }
                Reply::Pong => {}
                // the ping failed without the connection looking lost: written down, nothing else
                Reply::PingFailed { conn, error } => {
                    let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                    crate::applog::write(&format!("«{name}»: controllo della connessione non riuscito: {error}"));
                }
                Reply::Reconnected { conn, version, plain } => {
                    self.hist_db.remove(&conn);
                    if let Some(l) = self.live.get_mut(&conn) {
                        l.state = ConnState::Connected;
                        l.version = version;
                        l.plain = plain;
                        l.error = None;
                    }
                    let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                    self.toast(ctx, tf!("Connessione a «{nome}» ripristinata", nome = name), true);
                }
                Reply::Lost { conn, error } => {
                    let name = self.conn(conn).map(|c| c.name.clone()).unwrap_or_default();
                    crate::applog::write(&format!("«{name}»: connessione persa, server irraggiungibile ({error})"));
                    // the tree is reloaded at the next connection; the tabs stay and work again then
                    self.tree.retain(|(c, _), _| *c != conn);
                    if let Some(l) = self.live.get_mut(&conn) {
                        l.state = ConnState::Lost;
                        l.worker = None;
                        l.error = Some(t!("Connessione persa: il server non risponde").into());
                    }
                    let msg = db::with_details(&tf!("Connessione persa con {nome}: il server non risponde più.", nome = name), &error);
                    self.hist_db.remove(&conn);
                    let stopped: Vec<u64> = self.tabs.iter().filter(|t| t.conn == Some(conn) && t.running).map(|t| t.id).collect();
                    for id in stopped {
                        self.history_end(id, None, crate::history::Outcome::Error, None);
                    }
                    for t in self.tabs.iter_mut().filter(|t| t.conn == Some(conn) && (t.running || t.saving)) {
                        t.running = false;
                        t.saving = false;
                        t.run_started = None;
                        t.cancel = None;
                        t.error = Some(msg.clone());
                    }
                    if let Some(d) = self.dash.as_mut().filter(|d| d.conn == conn) {
                        d.error = Some(t!("Connessione persa: il server non risponde").into());
                        d.paused = true;
                    }
                    self.toast(ctx, tf!("Connessione persa con «{nome}»: il server non risponde più. Alla prossima azione Dbnova riprova.", nome = name), false);
                }
                Reply::CancelResult { tab, run, result } => {
                    if let Err(e) = result {
                        if let Some(i) = self.tabs.iter().position(|t| t.id == tab && t.run_id == run && t.running) {
                            self.abandon_run(ctx, i, &e, &e);
                        }
                    }
                }
                Reply::Results { tab, run, result, elapsed_ms } => {
                    // a run the window stopped waiting for (abandoned, or replaced by a newer one)
                    if !self.tabs.iter().any(|t| t.id == tab && t.run_id == run && t.running) {
                        continue;
                    }
                    // stopped by "Annulla" or by the time limit: say so plainly
                    let why = self.tabs.iter().find(|t| t.id == tab).and_then(|t| {
                        let limit = t.run_limit;
                        t.cancel.map(|c| c.0).or_else(|| {
                            // the server stopped it by itself at the limit (MongoDB maxTimeMS)
                            (limit > 0 && elapsed_ms + 250 >= limit as u128 * 1000).then_some(CancelWhy::Timeout(limit))
                        })
                    });
                    let result = match (result, why) {
                        (Err(e), Some(CancelWhy::Timeout(n))) => Err(format!(
                            "{} {}",
                            over_limit(n),
                            tf!("La connessione resta utilizzabile.\nIl limite si cambia in Preferenze o nelle impostazioni Avanzate della connessione.\n\nDettaglio dal database: {errore}", errore = e)
                        )),
                        (Err(e), Some(CancelWhy::User)) => Err(tf!("Query annullata. La connessione resta utilizzabile.\n\nDettaglio dal database: {errore}", errore = e)),
                        (r, _) => r,
                    };
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.run_started = None;
                        t.cancel = None;
                    }
                    let outcome = match (&result, why) {
                        (Ok(_), _) => crate::history::Outcome::Ok,
                        (Err(_), Some(_)) => crate::history::Outcome::Cancelled,
                        (Err(_), None) => crate::history::Outcome::Error,
                    };
                    self.history_end(tab, result.as_ref().ok().map(|v| v.as_slice()), outcome, Some(elapsed_ms));
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        t.running = false;
                        t.last_ms = elapsed_ms;
                        t.fetched_at = Some(chrono::Local::now());
                        match result {
                            Ok(r) => {
                                t.results = r;
                                t.active_result = 0;
                                t.error = None;
                                t.grid.selected = None;
                                t.grid.docs.reset();
                                // arrived by following a link: select the linked row and column
                                if let Some(col) = t.follow_col.take() {
                                    if let Some(rs) = t.results.first() {
                                        if let Some(ci) = rs.columns.iter().position(|c| *c == col) {
                                            if !rs.rows.is_empty() {
                                                t.grid.click_row(0, ci, Modifiers::NONE);
                                                t.grid.scroll_to = Some(0);
                                            }
                                        }
                                    }
                                }
                                if let (Some(v), TabKind::Data { .. }) = (self.demo_docs.clone(), &t.kind) {
                                    self.demo_docs = None;
                                    for k in ["0/indirizzo", "1/ordini", "1/ordini.0"] {
                                        t.grid.docs.open.insert(k.into());
                                    }
                                    if v == "docs-edit" {
                                        if let Some(text) = t.results.first().and_then(|r| r.documents.as_ref()).and_then(|d| d.first()).cloned() {
                                            let id = serde_json::from_str::<serde_json::Value>(&text).ok().and_then(|x| x.get("_id").map(|i| i.to_string()));
                                            t.grid.docs.edit = Some(docview::DocEdit { row: Some(0), id, text, started: false, error: None, checked: false });
                                        }
                                    }
                                }
                                if self.demo_follow && matches!(t.kind, TabKind::Data { .. }) {
                                    self.demo_follow = false;
                                    if let Some(rs) = t.results.first() {
                                        if let (Some(ci), Some(row)) = (rs.columns.iter().position(|c| c == "artist_id"), rs.rows.first()) {
                                            if let Some(v) = row[ci].clone() {
                                                self.pending_follow = Some((tab, "artist_id".into(), v));
                                            }
                                        }
                                    }
                                    continue;
                                }
                                if self.demo_multi && matches!(t.kind, TabKind::Data { .. }) {
                                    self.demo_multi = false;
                                    if let Some(rs) = t.results.first() {
                                        t.grid.click_row(2, 1, Modifiers::NONE);
                                        t.grid.click_row(5, 1, Modifiers::SHIFT);
                                        t.grid.click_row(8, 1, Modifiers::COMMAND);
                                        let rows: Vec<usize> = t.grid.rows.iter().copied().collect();
                                        t.edits.delete_rows(rs, &rows);
                                    }
                                }
                                if self.demo_edit && matches!(t.kind, TabKind::Data { .. }) {
                                    self.demo_edit = false;
                                    if let Some(rs) = t.results.first() {
                                        if rs.rows.len() > 4 && rs.columns.len() > 1 {
                                            // "data": a title changed, as someone would; "value":
                                            // a long text to scroll in the value panel
                                            let text = if self.demo_long {
                                                (1..=60).map(|i| format!("Riga {i} di un testo molto lungo da scorrere nel pannello valore.\n")).collect() // i18n:ok, demo
                                            } else {
                                                format!("{} (Remastered)", rs.rows[3][1].as_deref().unwrap_or("Winter Harbor"))
                                            };
                                            t.edits.set(rs, 3, 1, Some(text));
                                            t.edits.deleted.insert(6);
                                            t.grid.selected = Some((3, 1));
                                        }
                                    }
                                }
                            }
                            Err(e) => {
                                t.error = Some(e);
                            }
                        }
                    }
                }
                Reply::Meta { tab, table, result } => {
                    let mut want: Vec<(u64, Vec<Seg>)> = Vec::new();
                    if let Some(t) = self.tabs.iter_mut().find(|t| t.id == tab) {
                        let own = t.title == table;
                        if own {
                            if let (Ok(m), Some(conn), TabKind::Data { path }) = (&result, t.conn, &t.kind) {
                                // ask for the linked tables too, for the diagram
                                let mut names: Vec<String> = m.fks.iter().map(|f| f.ref_table.clone()).chain(m.refs.iter().map(|f| f.table.clone())).collect();
                                names.sort();
                                names.dedup();
                                names.retain(|n| *n != table);
                                for n in names {
                                    let mut p = path.clone();
                                    if let Some(last) = p.last_mut() {
                                        *last = Seg::new(NodeKind::Table, n);
                                    }
                                    want.push((conn, p));
                                }
                            }
                            t.meta = Some(result);
                        } else if let Ok(m) = result {
                            t.related.insert(table, m);
                        }
                    }
                    for (conn, p) in want {
                        self.send(ctx, conn, Job::Meta { tab, path: p });
                    }
                }
                Reply::Imported { conn, path, refresh, result } => {
                    match result {
                        Ok(m) => {
                            self.toast(ctx, m, true);
                            // reload the tabs showing that table / collection, and the navigator
                            let open: Vec<usize> = self
                                .tabs
                                .iter()
                                .enumerate()
                                .filter(|(_, t)| t.conn == Some(conn) && matches!(&t.kind, TabKind::Data { path: p } if *p == path))
                                .map(|(i, _)| i)
                                .collect();
                            for i in open {
                                self.reload_tab(ctx, i);
                            }
                            if !refresh.is_empty() {
                                self.refresh_node(ctx, conn, refresh);
                            }
                        }
                        Err(e) => {
                            self.toast(ctx, t!("Importazione non riuscita"), false);
                            self.value_view = Some((t!("Importazione non riuscita").into(), e));
                        }
                    }
                }
                Reply::Stats { conn, result } => {
                    let now = ctx.input(|i| i.time);
                    if let Some(d) = self.dash.as_mut().filter(|d| d.conn == conn) {
                        d.waiting = false;
                        match result {
                            Ok(s) => {
                                d.push(now, s);
                                d.error = None;
                            }
                            Err(e) => {
                                // stop asking until the person presses Riprendi
                                d.error = Some(e);
                                d.paused = true;
                            }
                        }
                    }
                }
                Reply::Applied { tab, result } => {
                    let mut reload = None;
                    let mut msg = None;
                    if let Some((i, t)) = self.tabs.iter_mut().enumerate().find(|(_, t)| t.id == tab) {
                        t.saving = false;
                        match result {
                            Ok(m) => {
                                msg = Some((m, true));
                                reload = Some(i);
                            }
                            Err(e) => {
                                t.error = Some(e.clone());
                                msg = Some((t!("Salvataggio non riuscito: niente è stato scritto nel database").to_string(), false));
                            }
                        }
                    }
                    if let Some((m, ok)) = msg {
                        self.toast(ctx, m, ok);
                    }
                    if let Some(i) = reload {
                        self.reload_tab(ctx, i);
                    }
                }
                Reply::Described { conn, path, result } => {
                    let matches = matches!(&self.details, Some((c, p, _)) if *c == conn && *p == path);
                    if matches {
                        self.details = Some((conn, path, result));
                    }
                }
                Reply::TestResult { ok, message, cert, ssh_key, plain_ask } => {
                    let mut name = String::new();
                    if let Some(w) = &mut self.wizard {
                        w.testing = false;
                        w.test = Some((ok, message.clone()));
                        w.test_new = true;
                        w.tab = 0;
                        name = if w.cfg.name.trim().is_empty() { wizard::default_name(&w.cfg) } else { w.cfg.name.clone() };
                    }
                    if let (Some(info), true) = (ssh_key, self.wizard.is_some()) {
                        self.ssh_key_dlg = Some(SshKeyDlg { target: CertFor::Wizard, name: name.clone(), info });
                    }
                    if plain_ask && self.wizard.is_some() {
                        self.plain_dlg = Some(PlainDlg { target: CertFor::Wizard, name: name.clone(), error: message.clone() });
                    }
                    if let (Some(info), true) = (cert, self.wizard.is_some()) {
                        self.cert_dlg = Some(CertDlg { target: CertFor::Wizard, name, info, error: message, confirm_any: false });
                    }
                }
            }
        }
    }
}
