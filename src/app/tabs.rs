use super::*;

pub(super) fn generate_select(kind: DriverKind, path: &[Seg]) -> String {
    let name = path.last().map(|s| s.name.clone()).unwrap_or_default();
    match kind {
        DriverKind::MongoDb => {
            let db = path.first().map(|s| s.name.clone()).unwrap_or_default();
            format!("use {db}\n\ndb.getCollection(\"{name}\").find({{}}).limit(50)\n")
        }
        DriverKind::Sqlite => format!("SELECT *\nFROM {}\nLIMIT 200;\n", db::quote_ident(kind, &name)),
        DriverKind::SqlServer => {
            // database.schema.table works across databases on SQL Server
            let schema = path.iter().rev().find(|s| s.kind == NodeKind::Schema).map(|s| s.name.clone()).unwrap_or_else(|| "dbo".into());
            let prefix = db::split_db(path).map(|(d, _)| format!("{}.", db::quote_ident(kind, d))).unwrap_or_default();
            format!("SELECT TOP 200 *\nFROM {prefix}{}.{};\n", db::quote_ident(kind, &schema), db::quote_ident(kind, &name))
        }
        _ => {
            let schema = path.iter().rev().find(|s| matches!(s.kind, NodeKind::Schema | NodeKind::Database)).map(|s| s.name.clone()).unwrap_or_default();
            format!("SELECT *\nFROM {}.{}\nLIMIT 200;\n", db::quote_ident(kind, &schema), db::quote_ident(kind, &name))
        }
    }
}

impl App {
    pub(super) fn new_tab(&mut self, title: String, conn: Option<u64>, kind: TabKind, text: String) -> usize {
        let id = self.next_tab;
        self.next_tab += 1;
        self.tabs.push(Tab {
            id,
            title,
            conn,
            kind,
            text,
            filter: String::new(),
            results: vec![],
            active_result: 0,
            running: false,
            error: None,
            last_ms: 0,
            grid: GridState::default(),
            file: None,
            cursor: 0,
            selection: None,
            dirty: false,
            edits: Edits::default(),
            sub: DataView::Data,
            meta: None,
            related: HashMap::new(),
            limit: self.store.max_rows,
            show_value: self.store.show_value_panel,
            fetched_at: None,
            saving: false,
            props_section: 0,
            ac: None,
            filter_ac: None,
            undo: Vec::new(),
            redo: Vec::new(),
            follow_col: None,
            came_from: None,
            restored: false,
            restore_cursor: None,
            run_id: 0,
            run_started: None,
            run_limit: 0,
            cancel: None,
            editor: None,
            snip: None,
        });
        self.active_tab = self.tabs.len() - 1;
        self.active_tab
    }

    /// What `session.json` holds now: tabs, their SQL, connection and cursor (no results).
    pub(super) fn session_snapshot(&self) -> crate::session::Saved {
        // table editors aren't kept: they are read again from the database when needed
        let kept: Vec<&Tab> = self.tabs.iter().filter(|t| !matches!(t.kind, TabKind::Structure { .. })).collect();
        let active = self.tabs.get(self.active_tab).and_then(|a| kept.iter().position(|t| t.id == a.id)).unwrap_or(0);
        let tabs = kept
            .iter()
            .map(|t| crate::session::SavedTab {
                title: t.title.clone(),
                conn: t.conn,
                data_path: match &t.kind {
                    TabKind::Data { path } => Some(path.clone()),
                    TabKind::Script | TabKind::Structure { .. } => None,
                },
                text: t.text.clone(),
                cursor: t.cursor,
                file: t.file.clone(),
                dirty: t.dirty,
                filter: t.filter.clone(),
                view: if matches!(t.kind, TabKind::Data { .. }) { t.grid.view.key().to_string() } else { String::new() },
            })
            .collect();
        crate::session::Saved { version: crate::session::VERSION, tabs, active }
    }

    /// Writes the tabs when they changed (checked every 2 seconds, and at exit).
    pub(super) fn save_session(&mut self, force: bool, now: f64) {
        if !self.session_enabled || !self.store.restore_tabs {
            return;
        }
        if !force && now < self.session_next {
            return;
        }
        self.session_next = now + 2.0;
        let snap = self.session_snapshot();
        let Ok(json) = serde_json::to_string(&snap) else { return };
        if json == self.session_last {
            return;
        }
        match crate::session::save(&snap) {
            Ok(()) => self.session_last = json,
            Err(e) => {
                // logged once per failure kind, not every 2 seconds
                let msg = format!("Sessione: schede non salvate ({e})"); // i18n:ok (log)
                if self.session_error.as_deref() != Some(msg.as_str()) {
                    crate::applog::write(&msg);
                    self.session_error = Some(msg);
                }
            }
        }
    }

    /// At start: the tabs of the last session, not connected (they connect when used).
    pub(super) fn restore_session(&mut self) {
        if let Some(saved) = crate::session::load() {
            self.restore_from(saved);
        }
    }

    /// Opens the tabs of a saved session.
    pub(super) fn restore_from(&mut self, saved: crate::session::Saved) {
        let n = saved.tabs.len();
        for st in saved.tabs {
            let conn = st.conn.filter(|c| self.conn(*c).is_some());
            let kind = match st.data_path {
                Some(path) if conn.is_some() && !path.is_empty() => TabKind::Data { path },
                Some(_) => continue,
                None => TabKind::Script,
            };
            let data = matches!(kind, TabKind::Data { .. });
            let i = self.new_tab(st.title, conn, kind, st.text);
            let t = &mut self.tabs[i];
            t.file = st.file;
            t.dirty = st.dirty;
            t.filter = st.filter;
            t.cursor = st.cursor.min(t.text.chars().count());
            t.restore_cursor = (!data).then_some(t.cursor);
            t.restored = true;
            if data {
                if let Some(c) = conn {
                    let mongo = self.conn(c).map(|c| c.kind.is_mongo()).unwrap_or(false);
                    // the view this tab had; files from before 0.7.1 don't say: the default one
                    self.tabs[i].grid.view = match st.view.as_str() {
                        "" if mongo => DocView::from_key(&self.store.mongo_view),
                        "" => DocView::Table,
                        v => DocView::from_key(v),
                    };
                }
            }
        }
        if !self.tabs.is_empty() {
            self.active_tab = saved.active.min(self.tabs.len() - 1);
        }
        self.session_last = serde_json::to_string(&self.session_snapshot()).unwrap_or_default();
        crate::applog::write(&format!("Sessione: {} schede ripristinate su {n}", self.tabs.len()));
    }

    /// A restored table tab: connect and load it now (it was clicked or asked).
    pub(super) fn load_restored(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(t) = self.tabs.get_mut(idx) else { return };
        if !t.restored {
            return;
        }
        t.restored = false;
        match (t.conn, t.kind.clone()) {
            (Some(conn), TabKind::Data { path }) => {
                let id = t.id;
                self.send(ctx, conn, Job::Meta { tab: id, path });
                self.reload_tab(ctx, idx);
            }
            // a script: connect, so it's ready to run
            (Some(conn), TabKind::Script) => {
                self.ensure_worker(ctx, conn);
            }
            _ => {}
        }
    }

    /// File > Chiudi tutte le schede: also forgets the saved session.
    pub(super) fn close_all_tabs(&mut self) {
        self.tabs.clear();
        self.active_tab = 0;
        self.pending_history.clear();
        if self.session_enabled {
            crate::session::clear();
        }
        self.session_last = serde_json::to_string(&self.session_snapshot()).unwrap_or_default();
    }

    pub(super) fn open_script(&mut self, conn: Option<u64>) {
        let conn = conn.or_else(|| self.selected.as_ref().map(|s| s.0)).or_else(|| self.store.connections.first().map(|c| c.id));
        let mongo = conn.and_then(|c| self.conn(c)).map(|c| c.kind.is_mongo()).unwrap_or(false);
        let n = self.tabs.iter().filter(|t| matches!(t.kind, TabKind::Script)).count() + 1;
        let starter = if mongo {
            theme::kbd(t!("// Comandi in stile shell MongoDB. Ctrl+Invio esegue il blocco sotto il cursore.\nshow dbs\n"))
        } else {
            String::new()
        };
        let name = conn.and_then(|c| self.conn(c)).map(|c| c.name.clone()).unwrap_or_default();
        let title = if name.is_empty() { format!("Script-{n}") } else { format!("<{name}> Script-{n}") };
        self.new_tab(title, conn, TabKind::Script, starter);
    }

    /// Editor SQL > Apri editor SQL (F3): the editor already open for the selected
    /// connection; else its last saved script; only when it has none, a new one.
    pub(super) fn open_editor(&mut self, conn: Option<u64>) {
        let Some(c) = conn.or_else(|| self.selected.as_ref().map(|s| s.0)).or_else(|| self.store.connections.first().map(|c| c.id)) else {
            self.open_script(None);
            return;
        };
        let editor_of = |t: &Tab| t.conn == Some(c) && matches!(t.kind, TabKind::Script);
        if self.tabs.get(self.active_tab).is_some_and(editor_of) {
            return;
        }
        if let Some(i) = self.tabs.iter().rposition(editor_of) {
            self.active_tab = i;
            return;
        }
        if let Some(p) = self.store.last_script(c) {
            // already open (with another connection chosen in its editor): that tab
            if let Some(i) = self.tabs.iter().position(|t| t.file.as_ref() == Some(&p)) {
                self.active_tab = i;
            } else {
                self.open_file_for(p, Some(c));
            }
            return;
        }
        self.open_script(Some(c));
    }

    pub(super) fn open_data(&mut self, ctx: &egui::Context, conn: u64, path: Vec<Seg>) {
        let title = path.last().map(|s| s.name.clone()).unwrap_or_default();
        if let Some(i) = self.tabs.iter().position(|t| t.conn == Some(conn) && matches!(&t.kind, TabKind::Data { path: p } if *p == path)) {
            self.active_tab = i;
            return;
        }
        let idx = self.new_tab(title, Some(conn), TabKind::Data { path: path.clone() }, String::new());
        // SQL tables and views always open as a table (the grid); MongoDB in the view last picked
        self.tabs[idx].grid.view = if self.conn(conn).map(|c| c.kind.is_mongo()).unwrap_or(false) { DocView::from_key(&self.store.mongo_view) } else { DocView::Table };
        let id = self.tabs[idx].id;
        self.send(ctx, conn, Job::Meta { tab: id, path });
        self.reload_tab(ctx, idx);
    }

    pub(super) fn reload_tab(&mut self, ctx: &egui::Context, idx: usize) {
        if self.tabs.get(idx).is_some_and(|t| t.restored && matches!(t.kind, TabKind::Data { .. })) {
            // a tab from the last session: its description is asked too
            self.load_restored(ctx, idx);
            return;
        }
        let Some(tab) = self.tabs.get_mut(idx) else { return };
        let (Some(conn), TabKind::Data { path }) = (tab.conn, tab.kind.clone()) else { return };
        tab.running = true;
        tab.error = None;
        tab.edits.clear();
        tab.undo.clear();
        tab.redo.clear();
        tab.grid.editing = None;
        tab.grid.rows.clear();
        let id = tab.id;
        let filter = tab.filter.clone();
        let max_rows = tab.limit.max(1);
        let limit = self.store.time_limit(conn);
        let run = self.start_run(idx, limit);
        self.send(ctx, conn, Job::Open { tab: id, run, path, filter, max_rows, limit });
    }

    pub(super) fn save_tab(&mut self, ctx: &egui::Context, idx: usize, ask: bool) {
        if self.tabs.get(idx).map(|t| matches!(t.kind, TabKind::Data { .. })).unwrap_or(false) {
            self.save_edits(ctx, idx);
            return;
        }
        if self.tabs.get(idx).is_some_and(|t| matches!(t.kind, TabKind::Structure { .. })) {
            if self.tabs[idx].dirty {
                self.editor_save(idx);
            }
            return;
        }
        let mongo =self.tabs.get(idx).and_then(|t| t.conn).and_then(|c| self.conn(c)).map(|c| c.kind.is_mongo()).unwrap_or(false);
        let Some(tab) = self.tabs.get_mut(idx) else { return };
        let conn = tab.conn;
        let ext = if mongo { "js" } else { "sql" };
        let path = if ask || tab.file.is_none() {
            if ask {
                rfd::FileDialog::new().add_filter(t!("Script"), &[ext]).set_file_name(format!("{}.{ext}", tab.title.replace(['<', '>', ' '], ""))).save_file()
            } else {
                let mut n = 1;
                loop {
                    let p = model::scripts_dir().join(format!("Script-{n}.{ext}"));
                    if !p.exists() {
                        break Some(p);
                    }
                    n += 1;
                }
            }
        } else {
            tab.file.clone()
        };
        if let Some(p) = path {
            // screenshot and demo runs don't change the files of the data folder (scripts)
            if model::look_only() && p.starts_with(model::app_dir()) {
                self.toast(ctx, crate::i18n::tr(LOOK_ONLY_FILES), false);
                return;
            }
            let Some(tab) = self.tabs.get_mut(idx) else { return };
            match std::fs::write(&p, &tab.text) {
                Ok(_) => {
                    tab.file = Some(p.clone());
                    tab.dirty = false;
                    if let Some(name) = p.file_name() {
                        tab.title = name.to_string_lossy().to_string();
                    }
                    self.toast(ctx, tf!("Salvato: {file}", file = p.display()), true);
                    // Apri editor SQL (F3) reopens it for this connection
                    if let Some(c) = conn {
                        self.store.link_script(&p, c);
                        self.store.save();
                    }
                    self.refresh_scripts();
                }
                Err(e) => self.toast(ctx, tf!("Salvataggio non riuscito: {errore}", errore = e), false),
            }
        }
    }

    pub(super) fn export_tab(&mut self, ctx: &egui::Context, idx: usize) {
        let Some(tab) = self.tabs.get(idx) else { return };
        let Some(rs) = tab.results.get(tab.active_result) else {
            self.toast(ctx, t!("Nessun risultato da esportare"), false);
            return;
        };
        let csv = grid::to_csv(rs);
        let name = format!("{}.csv", rs.title.replace(|c: char| !c.is_alphanumeric(), "_"));
        if let Some(p) = rfd::FileDialog::new().add_filter("CSV", &["csv"]).set_file_name(name).save_file() {
            match std::fs::write(&p, csv) {
                Ok(_) => self.toast(ctx, tf!("Esportato in {file}", file = p.display()), true),
                Err(e) => self.toast(ctx, e.to_string(), false),
            }
        }
    }

    /// Editor SQL > Formatta (Ctrl+Maiusc+F): the selection, or the whole editor; in a table tab
    /// the document / row open in its editor. Ctrl+Z gives back the text as it was.
    /// The tab in front is an SQL / MongoDB editor (Esegui istruzione, Esegui script, Formatta).
    pub(super) fn editor_in_front(&self) -> bool {
        self.tabs.get(self.active_tab).is_some_and(|t| matches!(t.kind, TabKind::Script))
    }

    /// Formatta: an editor, or the JSON editor of a MongoDB document open in the tab in front.
    pub(super) fn can_format(&self) -> bool {
        self.editor_in_front()
            || self.tabs.get(self.active_tab).is_some_and(|t| t.grid.docs.edit.is_some() && t.conn.and_then(|c| self.conn(c)).is_some_and(|c| c.kind.is_mongo()))
    }

    pub(super) fn format_active(&mut self, ctx: &egui::Context) {
        if !self.can_format() {
            return;
        }
        let Some(tab) = self.tabs.get(self.active_tab) else { return };
        let o = self.store.format_options();
        let kind = tab.conn.and_then(|c| self.conn(c)).map(|c| c.kind);
        let tab = &mut self.tabs[self.active_tab];
        if !matches!(tab.kind, TabKind::Script) {
            let Some(e) = tab.grid.docs.edit.as_mut() else { return };
            match crate::sqlfmt::format_mongo(&e.text, o.indent) {
                Ok(t) => {
                    e.text = t;
                    e.checked = false;
                }
                Err(m) => self.toast(ctx, m, false),
            }
            return;
        }
        let old = tab.text.clone();
        let len = old.chars().count();
        let (a, b) = tab.selection.map(|(x, y)| (x.min(y).min(len), x.max(y).min(len))).unwrap_or((0, 0));
        let (start, end) = if a < b { (a, b) } else { (0, len) };
        let byte = |i: usize| old.char_indices().nth(i).map(|(b, _)| b).unwrap_or(old.len());
        let (bs, be) = (byte(start), byte(end));
        let part = &old[bs..be];
        let formatted = match crate::sqlfmt::format_for(part, kind, &o) {
            Ok(f) => f,
            Err(m) => {
                self.toast(ctx, m, false);
                return;
            }
        };
        if formatted == part {
            self.toast(ctx, t!("Il testo è già formattato"), true);
            return;
        }
        let new = format!("{}{formatted}{}", &old[..bs], &old[be..]);
        let new_end = start + formatted.chars().count();
        // a selection stays selected (formatted); otherwise the cursor stays near the same word
        let range = if a < b {
            egui::text::CCursorRange::two(egui::text::CCursor::new(start), egui::text::CCursor::new(new_end))
        } else {
            egui::text::CCursorRange::one(egui::text::CCursor::new(crate::sqlfmt::map_pos(&old, &new, tab.cursor.min(len))))
        };
        // Ctrl+Z goes back to the text before
        tab.snip = None;
        super::snippets::set_text_undoable(ctx, tab, new, range);
    }

    pub(super) fn undo_tab(&mut self, idx: usize, redo: bool) {
        let Some(t) = self.tabs.get_mut(idx) else { return };
        let (from, to) = if redo { (&mut t.redo, &mut t.undo) } else { (&mut t.undo, &mut t.redo) };
        if let Some(state) = from.pop() {
            let cur = std::mem::replace(&mut t.edits, state);
            to.push(cur);
            t.grid.editing = None;
        }
    }
}
